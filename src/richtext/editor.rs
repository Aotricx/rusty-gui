//! Editing commands, selection and undo history over a [`Doc`].
use std::ops::Range;
use std::sync::Arc;

use super::doc::{Block, BlockKind, Doc, MAX_INDENT, Mark, Marks, Pos, Run};
use crate::text::segmentation::backspace;
use crate::text::{next_grapheme, next_word, prev_grapheme, prev_word, word_range_at};

/// Formatting to remove in a single undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearScope {
    /// Inline styles and links only.
    Inline,
    /// Also reset selected text blocks to unindented paragraphs.
    All,
}

/// A formatting toggle over the selected text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatState {
    /// None of the text uses this format.
    Off,
    /// Some text uses this format.
    Mixed,
    /// All of the text uses this format.
    On,
}

impl From<bool> for FormatState {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

/// An anchor and a head position; the head is the end that moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// The fixed end.
    pub anchor: Pos,
    /// The moving end (the caret).
    pub head: Pos,
}

impl Selection {
    /// A collapsed caret.
    pub const fn caret(pos: Pos) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }
    /// Whether nothing is selected.
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.head
    }
    /// The earlier end.
    pub fn start(&self) -> Pos {
        self.anchor.min(self.head)
    }
    /// The later end.
    pub fn end(&self) -> Pos {
        self.anchor.max(self.head)
    }
}

/// A point in history. Blocks that did not change are shared with its neighbour, so history
/// costs the edits made rather than a copy of the document per step.
#[derive(Clone)]
struct Snapshot {
    blocks: Vec<Arc<Block>>,
    sel: Selection,
    pending: Option<Marks>,
}

impl Snapshot {
    fn of(doc: &Doc, sel: Selection, pending: Option<Marks>, like: Option<&Snapshot>) -> Self {
        let like = like.map_or(&[][..], |s| &s.blocks);
        let blocks = &doc.blocks;
        let head = blocks
            .iter()
            .zip(like)
            .take_while(|&(a, b)| *a == **b)
            .count();
        let tail = blocks[head..]
            .iter()
            .rev()
            .zip(like[head..].iter().rev())
            .take_while(|&(a, b)| *a == **b)
            .count();
        let changed = blocks[head..blocks.len() - tail]
            .iter()
            .map(|b| Arc::new(b.clone()));
        Self {
            blocks: like[..head]
                .iter()
                .cloned()
                .chain(changed)
                .chain(like[like.len() - tail..].iter().cloned())
                .collect(),
            sel,
            pending,
        }
    }
    fn doc(&self) -> Doc {
        Doc {
            blocks: self.blocks.iter().map(|b| Block::clone(b)).collect(),
        }
    }
}

const HISTORY: usize = 200;

/// A document with a selection, pending marks and undo/redo.
#[derive(Clone)]
pub struct Editor {
    doc: Doc,
    sel: Selection,
    pending: Option<Marks>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where typing goes on without a new undo step, or deleting when the first is true.
    run: Option<(bool, Pos)>,
    revision: u64,
}

impl Editor {
    /// Starts editing `doc` with the caret at its start.
    pub fn new(doc: Doc) -> Self {
        Self {
            doc,
            sel: Selection::default(),
            pending: None,
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            revision: 0,
        }
    }
    /// Counts every change to the document, so a host can tell when to save.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The document.
    pub fn doc(&self) -> &Doc {
        &self.doc
    }
    /// The selection.
    pub fn selection(&self) -> Selection {
        self.sel
    }
    /// Replaces the document, clearing history; the caret goes to the end.
    pub fn set_doc(&mut self, doc: Doc) {
        self.doc = doc;
        self.sel = Selection::caret(self.doc.end());
        self.pending = None;
        self.undo.clear();
        self.redo.clear();
        self.run = None;
        self.revision += 1;
    }
    /// Sets the selection, clamped to the document.
    pub fn set_selection(&mut self, sel: Selection) {
        self.sel = Selection {
            anchor: self.clamp(sel.anchor),
            head: self.clamp(sel.head),
        };
        self.pending = None;
        self.run = None;
    }
    /// Whether [`Self::undo`] has something to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// Whether [`Self::redo`] has something to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    fn clamp(&self, p: Pos) -> Pos {
        let block = p.block.min(self.doc.blocks.len() - 1);
        let b = &self.doc.blocks[block];
        let mut offset = p.offset.min(b.len());
        let text = b.text();
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        Pos::new(block, offset)
    }

    fn record(&mut self, typing: bool) {
        self.record_run(typing.then_some(false));
    }
    /// `run` is what a held key may go on with: false for typing, true for deleting.
    fn record_run(&mut self, run: Option<bool>) {
        self.revision += 1;
        let coalesce = run.is_some_and(|deletes| self.run == Some((deletes, self.sel.head)))
            && self.sel.is_collapsed()
            && !self.undo.is_empty();
        if !coalesce {
            let snap = Snapshot::of(&self.doc, self.sel, self.pending.clone(), self.undo.last());
            self.undo.push(snap);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.run = None;
    }
    fn finish(&mut self, typing: bool) {
        self.run = typing.then_some((false, self.sel.head));
    }
    /// Undoes the last change; returns whether anything changed.
    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Snapshot::of(
            &self.doc,
            self.sel,
            self.pending.clone(),
            Some(&snap),
        ));
        self.doc = snap.doc();
        self.sel = snap.sel;
        self.pending = snap.pending;
        self.run = None;
        self.revision += 1;
        true
    }
    /// Redoes the last undone change; returns whether anything changed.
    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Snapshot::of(
            &self.doc,
            self.sel,
            self.pending.clone(),
            Some(&snap),
        ));
        self.doc = snap.doc();
        self.sel = snap.sel;
        self.pending = snap.pending;
        self.run = None;
        self.revision += 1;
        true
    }

    // ---- reading ----

    /// The selected content as a document fragment.
    pub fn selected_doc(&self) -> Doc {
        let (a, b) = (self.sel.start(), self.sel.end());
        if a == b {
            return Doc::from_blocks(Vec::new());
        }
        let mut blocks = Vec::new();
        for (i, src) in self
            .doc
            .blocks
            .iter()
            .enumerate()
            .take(b.block + 1)
            .skip(a.block)
        {
            let from = if i == a.block { a.offset } else { 0 };
            let to = if i == b.block { b.offset } else { src.len() };
            let mut block = Block {
                kind: src.kind.clone(),
                indent: src.indent,
                runs: Vec::new(),
            };
            if src.kind.has_text() {
                block.runs = src.slice(from..to);
            }
            blocks.push(block);
        }
        Doc { blocks }
    }
    /// The selected text, blocks separated by newlines.
    pub fn selected_text(&self) -> String {
        self.selected_doc().plain_text()
    }
    /// The destination of the link under the caret or covering the selection.
    pub fn link_at_caret(&self) -> Option<String> {
        let p = self.sel.start();
        let b = &self.doc.blocks[p.block];
        let mut at = 0;
        for run in &b.runs {
            let end = at + run.text.len();
            let inside = if self.sel.is_collapsed() {
                p.offset > at && p.offset <= end
            } else {
                p.offset >= at && p.offset < end
            };
            if inside {
                return run.marks.link.clone();
            }
            at = end;
        }
        None
    }
    /// Whether `mark` is on for the selection (or for text typed at a caret).
    pub fn is_active(&self, mark: Mark) -> bool {
        if let (true, Some(p)) = (self.sel.is_collapsed(), &self.pending) {
            return p.has(mark);
        }
        let (a, b) = (self.sel.start(), self.sel.end());
        if a == b {
            return self.doc.blocks[a.block].marks_at(a.offset).has(mark);
        }
        self.each_range(a, b)
            .into_iter()
            .all(|(i, r)| r.is_empty() || self.doc.blocks[i].all_marks(r, |m| m.has(mark)))
    }
    /// State of an inline toggle across the selection, or for the next character.
    pub fn formatting_state(&self, mark: Mark) -> FormatState {
        self.mark_state(|m| m.has(mark))
    }

    /// Whether the caret or selection lies in a link, several links or plain text.
    pub fn link_state(&self) -> FormatState {
        if self.sel.is_collapsed() {
            return FormatState::from(self.link_at_caret().is_some());
        }
        self.mark_state(|m| m.link.is_some())
    }

    fn mark_state(&self, test: impl Fn(&Marks) -> bool) -> FormatState {
        if self.sel.is_collapsed() {
            return FormatState::from(test(&self.typing_marks()));
        }
        let mut on = false;
        let mut off = false;
        for (i, r) in self.each_range(self.sel.start(), self.sel.end()) {
            if r.is_empty() {
                continue;
            }
            let b = &self.doc.blocks[i];
            on |= !b.all_marks(r.clone(), |m| !test(m));
            off |= !b.all_marks(r, &test);
            if on && off {
                return FormatState::Mixed;
            }
        }
        FormatState::from(on)
    }

    /// State of a block toggle. Task completion and code language do not affect the toggle.
    pub fn block_state(&self, kind: &BlockKind) -> FormatState {
        let mut state = None;
        for b in &self.doc.blocks[self.sel.start().block..=self.sel.end().block] {
            if !b.kind.has_text() {
                continue;
            }
            let next = FormatState::from(same_family(&b.kind, kind));
            if state.is_some_and(|s| s != next) {
                return FormatState::Mixed;
            }
            state = Some(next);
        }
        state.unwrap_or(FormatState::Off)
    }

    /// Removes inline styles and links as one undoable command, preserving mention
    /// identities and pictures. At a caret only typing marks and optionally the block
    /// change. Returns false without touching history if nothing would change.
    pub fn clear_formatting(&mut self, scope: ClearScope) -> bool {
        let ranges = self.each_range(self.sel.start(), self.sel.end());
        let reset = |b: &Block| {
            scope == ClearScope::All
                && b.kind.has_text()
                && (b.kind != BlockKind::Paragraph || b.indent != 0)
        };
        let plain = |m: &Marks| {
            !m.bold && !m.italic && !m.underline && !m.strike && !m.code && m.link.is_none()
        };
        let typing = self.sel.is_collapsed() && !plain(&self.typing_marks());
        if !typing
            && ranges.iter().all(|(i, r)| {
                let b = &self.doc.blocks[*i];
                !reset(b) && (r.is_empty() || b.all_marks(r.clone(), plain))
            })
        {
            return false;
        }
        self.record(false);
        if typing {
            self.pending = Some(Marks::default());
        }
        for (i, r) in ranges {
            let b = &mut self.doc.blocks[i];
            if reset(b) {
                b.kind = BlockKind::Paragraph;
                b.indent = 0;
            }
            if !r.is_empty() {
                b.map_marks(r, |m| {
                    *m = Marks {
                        mention: m.mention.take(),
                        ..Marks::default()
                    }
                });
            }
        }
        true
    }

    /// Block kind at the head.
    pub fn block_kind(&self) -> &BlockKind {
        &self.doc.blocks[self.sel.head.block].kind
    }

    fn each_range(&self, a: Pos, b: Pos) -> Vec<(usize, Range<usize>)> {
        (a.block..=b.block)
            .map(|i| {
                let blk = &self.doc.blocks[i];
                let from = if i == a.block { a.offset } else { 0 };
                let to = if i == b.block { b.offset } else { blk.len() };
                (i, from..to)
            })
            .collect()
    }

    // ---- selection ----

    /// Moves the head to `pos`, keeping the anchor when `extend`.
    pub fn move_to(&mut self, pos: Pos, extend: bool) {
        let head = self.clamp(pos);
        let sel = Selection {
            anchor: if extend { self.sel.anchor } else { head },
            head,
        };
        // An arrow at the end of the text goes nowhere, and what was chosen for the next letters
        // stays chosen.
        if sel != self.sel {
            self.sel = sel;
            self.pending = None;
        }
        self.run = None;
    }
    /// Selects everything.
    pub fn select_all(&mut self) {
        self.sel = Selection {
            anchor: Pos::default(),
            head: self.doc.end(),
        };
        self.pending = None;
    }
    /// Selects the word at `pos`.
    pub fn select_word(&mut self, pos: Pos) {
        let pos = self.clamp(pos);
        let text = self.doc.blocks[pos.block].text();
        let r = word_range_at(&text, pos.offset);
        self.sel = Selection {
            anchor: Pos::new(pos.block, r.start),
            head: Pos::new(pos.block, r.end),
        };
    }
    /// Selects the whole block at `pos`.
    pub fn select_block(&mut self, pos: Pos) {
        let pos = self.clamp(pos);
        self.sel = Selection {
            anchor: Pos::new(pos.block, 0),
            head: Pos::new(pos.block, self.doc.blocks[pos.block].len()),
        };
    }
    /// Moves one grapheme left or right, crossing blocks.
    pub fn step(&mut self, forward: bool, extend: bool) {
        if !extend && !self.sel.is_collapsed() {
            let p = if forward {
                self.sel.end()
            } else {
                self.sel.start()
            };
            self.move_to(p, false);
            return;
        }
        let h = self.sel.head;
        let text = self.doc.blocks[h.block].text();
        let p = if forward {
            if h.offset < text.len() {
                Pos::new(h.block, next_grapheme(&text, h.offset))
            } else if h.block + 1 < self.doc.blocks.len() {
                Pos::new(h.block + 1, 0)
            } else {
                h
            }
        } else if h.offset > 0 {
            Pos::new(h.block, prev_grapheme(&text, h.offset))
        } else if h.block > 0 {
            Pos::new(h.block - 1, self.doc.blocks[h.block - 1].len())
        } else {
            h
        };
        self.move_to(p, extend);
    }
    /// Moves one word left or right, crossing blocks at their edges.
    pub fn step_word(&mut self, forward: bool, extend: bool) {
        let h = self.sel.head;
        let text = self.doc.blocks[h.block].text();
        let at_edge = if forward {
            h.offset == text.len()
        } else {
            h.offset == 0
        };
        if at_edge {
            self.step(forward, extend);
            return;
        }
        let o = if forward {
            next_word(&text, h.offset)
        } else {
            prev_word(&text, h.offset)
        };
        self.move_to(Pos::new(h.block, o), extend);
    }

    // ---- editing ----

    /// Deletes the selection; returns whether there was one.
    fn remove_selection(&mut self) -> bool {
        if self.sel.is_collapsed() {
            return false;
        }
        let (a, b) = (self.sel.start(), self.sel.end());
        self.delete_range(a, b);
        self.sel = Selection::caret(a);
        true
    }
    fn delete_range(&mut self, a: Pos, b: Pos) {
        if a.block == b.block {
            self.doc.blocks[a.block].delete(a.offset..b.offset);
            if !self.doc.blocks[a.block].kind.has_text() && a.offset == 0 && b.offset == 0 {
                return;
            }
            return;
        }
        let last = &self.doc.blocks[b.block];
        let tail = if last.kind.has_text() {
            last.slice(b.offset..last.len())
        } else {
            Vec::new()
        };
        let last_kind = (last.kind.clone(), last.indent);
        self.doc.blocks.drain(a.block + 1..=b.block);
        let first = &mut self.doc.blocks[a.block];
        if !first.kind.has_text() || (a.offset == 0 && !last_kind.0.has_text()) {
            *first = Block {
                kind: if last_kind.0.has_text() {
                    last_kind.0
                } else {
                    BlockKind::Paragraph
                },
                indent: last_kind.1,
                runs: Vec::new(),
            };
        } else {
            first.delete(a.offset..first.len());
        }
        let at = first.len();
        first.insert_runs(at, tail);
    }
    fn marks_for_typing(&self, pos: Pos) -> Marks {
        self.pending
            .clone()
            .unwrap_or_else(|| self.doc.blocks[pos.block].marks_at(pos.offset))
    }
    /// Types `text` at the caret, replacing the selection. Newlines start new blocks.
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let typing = !text.contains('\n') && self.sel.is_collapsed();
        self.record(typing);
        self.insert_recorded(text, typing);
    }

    /// The document behind marked text, without touching history or the committed selection.
    pub(crate) fn preview(&self, target: Selection) -> Self {
        let mut view = Self::new(self.doc.clone());
        view.revision = self.revision;
        view.sel = target;
        view.remove_selection();
        view
    }

    /// Keep the selection before the input method supplied a replacement range for Undo.
    pub(crate) fn commit_preedit(&mut self, target: Selection, text: &str) {
        if text.is_empty() && target.is_collapsed() {
            return;
        }
        self.record(false);
        self.sel = target;
        self.insert_recorded(text, false);
    }

    fn insert_recorded(&mut self, text: &str, typing: bool) {
        self.remove_selection();
        let mut first = true;
        for line in text.split('\n') {
            if !first {
                self.split_block(false);
            }
            first = false;
            self.put(line);
        }
        self.pending = None;
        if text.ends_with(' ') {
            self.autoformat();
        }
        self.finish(typing);
    }
    fn put(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let h = self.sel.head;
        if !self.doc.blocks[h.block].kind.has_text() {
            self.doc
                .blocks
                .insert(h.block + 1, Block::new(BlockKind::Paragraph));
            self.sel = Selection::caret(Pos::new(h.block + 1, 0));
        }
        let h = self.sel.head;
        let marks = self.marks_for_typing(h);
        let blk = &mut self.doc.blocks[h.block];
        blk.insert(h.offset, text, &marks);
        self.sel = Selection::caret(Pos::new(h.block, h.offset + text.len()));
    }
    /// `# `, `- `, `1. `, `[] `, `> ` at the start of a paragraph become that block kind.
    fn autoformat(&mut self) {
        let h = self.sel.head;
        let blk = &self.doc.blocks[h.block];
        if blk.kind != BlockKind::Paragraph || h.offset != blk.len() {
            return;
        }
        let text = blk.text();
        let kind = match text.trim_end() {
            "#" => BlockKind::Heading(1),
            "##" => BlockKind::Heading(2),
            "###" => BlockKind::Heading(3),
            "-" | "*" | "+" => BlockKind::Bullet,
            "[]" | "[ ]" => BlockKind::Task { checked: false },
            "[x]" => BlockKind::Task { checked: true },
            ">" => BlockKind::Quote,
            t if t.len() >= 2
                && t.ends_with('.')
                && t[..t.len() - 1].chars().all(|c| c.is_ascii_digit()) =>
            {
                BlockKind::Numbered
            }
            _ => return,
        };
        let blk = &mut self.doc.blocks[h.block];
        blk.runs.clear();
        blk.kind = kind;
        self.sel = Selection::caret(Pos::new(h.block, 0));
    }
    /// Inserts a hard line break inside the block.
    pub fn line_break(&mut self) {
        self.record(false);
        self.remove_selection();
        self.put("\n");
        self.finish(false);
    }
    /// Enter: splits the block, or leaves a list, quote or code block when it is empty.
    pub fn enter(&mut self) {
        self.record(false);
        self.remove_selection();
        let h = self.sel.head;
        let blk = &self.doc.blocks[h.block];
        if let BlockKind::Code { .. } = blk.kind {
            let text = blk.text();
            if h.offset == text.len() && text.ends_with('\n') {
                let blk = &mut self.doc.blocks[h.block];
                blk.delete(text.len() - 1..text.len());
                self.doc
                    .blocks
                    .insert(h.block + 1, Block::new(BlockKind::Paragraph));
                self.sel = Selection::caret(Pos::new(h.block + 1, 0));
            } else if text == "```" {
                self.doc.blocks[h.block].runs.clear();
            } else {
                self.put("\n");
            }
            self.finish(false);
            return;
        }
        if blk.kind == BlockKind::Paragraph
            && blk.text().starts_with("```")
            && h.offset == blk.len()
        {
            let lang = blk.text()[3..].trim().to_owned();
            let blk = &mut self.doc.blocks[h.block];
            blk.runs.clear();
            blk.kind = BlockKind::Code { lang };
            self.sel = Selection::caret(Pos::new(h.block, 0));
            self.finish(false);
            return;
        }
        if blk.is_empty() && (blk.kind.is_list() || blk.kind == BlockKind::Quote) {
            let blk = &mut self.doc.blocks[h.block];
            if blk.indent > 0 {
                blk.indent -= 1;
            } else {
                blk.kind = BlockKind::Paragraph;
            }
            self.finish(false);
            return;
        }
        self.split_block(true);
        self.finish(false);
    }
    fn split_block(&mut self, continue_kind: bool) {
        let h = self.sel.head;
        let blk = &mut self.doc.blocks[h.block];
        if !blk.kind.has_text() {
            self.doc
                .blocks
                .insert(h.block + 1, Block::new(BlockKind::Paragraph));
            self.sel = Selection::caret(Pos::new(h.block + 1, 0));
            return;
        }
        let tail = blk.split_off(h.offset);
        let kind = match &blk.kind {
            BlockKind::Heading(_) if continue_kind => BlockKind::Paragraph,
            BlockKind::Task { .. } => BlockKind::Task { checked: false },
            k => k.clone(),
        };
        let indent = blk.indent;
        self.doc.blocks.insert(
            h.block + 1,
            Block {
                kind,
                indent,
                runs: tail,
            },
        );
        self.sel = Selection::caret(Pos::new(h.block + 1, 0));
    }
    /// Backspace.
    pub fn backspace(&mut self) {
        self.delete_back(false);
    }
    /// Alt/Ctrl+Backspace.
    pub fn backspace_word(&mut self) {
        self.delete_back(true);
    }
    fn delete_back(&mut self, word: bool) {
        if !self.sel.is_collapsed() {
            self.record(false);
            self.remove_selection();
            self.finish(false);
            return;
        }
        let h = self.sel.head;
        let blk = &self.doc.blocks[h.block];
        if h.offset > 0 && blk.kind.has_text() {
            let text = blk.text();
            let mut from = if word {
                prev_word(&text, h.offset)
            } else {
                backspace(&text, h.offset)
            };
            // A mention goes as a whole.
            let mut at = 0;
            for run in &blk.runs {
                let end = at + run.text.len();
                if run.marks.mention.is_some() && h.offset > at && h.offset <= end {
                    from = from.min(at);
                }
                at = end;
            }
            self.record_run((!word).then_some(true));
            self.doc.blocks[h.block].delete(from..h.offset);
            self.sel = Selection::caret(Pos::new(h.block, from));
            self.run = (!word).then_some((true, self.sel.head));
            return;
        }
        let (has_text, plain) = (blk.kind.has_text(), blk.kind == BlockKind::Paragraph);
        self.record(false);
        if !has_text {
            self.remove_block(h.block);
        } else if !plain {
            let blk = &mut self.doc.blocks[h.block];
            if blk.indent > 0 {
                blk.indent -= 1;
            } else {
                blk.kind = BlockKind::Paragraph;
            }
        } else if h.block > 0 {
            if self.doc.blocks[h.block - 1].kind.has_text() {
                let cur = self.doc.blocks.remove(h.block);
                let prev = &mut self.doc.blocks[h.block - 1];
                let at = prev.len();
                prev.insert_runs(at, cur.runs);
                self.sel = Selection::caret(Pos::new(h.block - 1, at));
            } else {
                self.doc.blocks.remove(h.block - 1);
                self.sel = Selection::caret(Pos::new(h.block - 1, 0));
            }
        }
        self.finish(false);
    }
    fn remove_block(&mut self, i: usize) {
        self.doc.blocks.remove(i);
        if self.doc.blocks.is_empty() {
            self.doc.blocks.push(Block::new(BlockKind::Paragraph));
        }
        let j = i.saturating_sub(1).min(self.doc.blocks.len() - 1);
        let off = if i > 0 { self.doc.blocks[j].len() } else { 0 };
        self.sel = Selection::caret(Pos::new(if i > 0 { j } else { 0 }, off));
    }
    /// Delete.
    pub fn delete_forward(&mut self) {
        self.delete_fwd(false);
    }
    /// Alt/Ctrl+Delete.
    pub fn delete_word_forward(&mut self) {
        self.delete_fwd(true);
    }
    fn delete_fwd(&mut self, word: bool) {
        if !self.sel.is_collapsed() {
            self.record(false);
            self.remove_selection();
            self.finish(false);
            return;
        }
        let h = self.sel.head;
        let blk = &self.doc.blocks[h.block];
        if h.offset < blk.len() {
            let text = blk.text();
            let to = if word {
                next_word(&text, h.offset)
            } else {
                next_grapheme(&text, h.offset)
            };
            self.record_run((!word).then_some(true));
            self.doc.blocks[h.block].delete(h.offset..to);
            self.run = (!word).then_some((true, h));
            return;
        } else if h.block + 1 < self.doc.blocks.len() {
            let cur_text = blk.kind.has_text();
            self.record(false);
            if !self.doc.blocks[h.block + 1].kind.has_text() {
                self.doc.blocks.remove(h.block + 1);
            } else if cur_text {
                let next = self.doc.blocks.remove(h.block + 1);
                self.doc.blocks[h.block].insert_runs(h.offset, next.runs);
            } else {
                self.doc.blocks.remove(h.block);
                self.sel = Selection::caret(Pos::new(h.block, 0));
            }
        }
        self.finish(false);
    }
    /// Cmd+Backspace / Cmd+Delete style removal of `a..b` inside the caret's block.
    pub fn delete_in_block(&mut self, range: Range<usize>) {
        if !self.sel.is_collapsed() {
            return self.delete_back(false);
        }
        let b = self.sel.head.block;
        self.record(false);
        self.doc.blocks[b].delete(range.clone());
        self.sel = Selection::caret(Pos::new(b, range.start.min(self.doc.blocks[b].len())));
        self.finish(false);
    }
    /// Replaces a range of [`Doc::plain_text`] (the input method's coordinates) with `text`.
    pub fn replace_flat(&mut self, range: Range<usize>, text: &str) {
        self.sel = self.flat_selection(range);
        self.insert_text(text);
    }

    pub(crate) fn flat_selection(&self, range: Range<usize>) -> Selection {
        Selection {
            anchor: self.clamp(self.doc.pos_at(range.start)),
            head: self.clamp(self.doc.pos_at(range.end)),
        }
    }

    /// Toggles a mark on the selection, or for the text typed next at a caret.
    pub fn toggle_mark(&mut self, mark: Mark) {
        if self.sel.is_collapsed() {
            let h = self.sel.head;
            let mut m = self
                .pending
                .clone()
                .unwrap_or_else(|| self.doc.blocks[h.block].marks_at(h.offset));
            m.set(mark, !m.has(mark));
            self.pending = Some(m);
            return;
        }
        let on = !self.is_active(mark);
        self.record(false);
        for (i, r) in self.each_range(self.sel.start(), self.sel.end()) {
            if self.doc.blocks[i].kind.has_text() {
                self.doc.blocks[i].map_marks(r, |m| m.set(mark, on));
            }
        }
        self.finish(false);
    }
    /// Links the selection to `url`, or removes the link when `None`. At a caret it edits the link there.
    pub fn set_link(&mut self, url: Option<String>) {
        let (a, b) = if self.sel.is_collapsed() {
            let h = self.sel.head;
            let mut at = 0;
            let mut found = None;
            // Inline formatting can split a single link into several runs.
            for label in self.doc.blocks[h.block]
                .runs
                .chunk_by(|a, b| a.marks.link == b.marks.link)
            {
                let end = at + label.iter().map(|run| run.text.len()).sum::<usize>();
                if label[0].marks.link.is_some() && h.offset > at && h.offset <= end {
                    found = Some((Pos::new(h.block, at), Pos::new(h.block, end)));
                    break;
                }
                at = end;
            }
            match found {
                Some(r) => r,
                None => return,
            }
        } else {
            (self.sel.start(), self.sel.end())
        };
        self.record(false);
        for (i, r) in self.each_range(a, b) {
            if self.doc.blocks[i].kind.has_text() {
                let url = url.clone();
                self.doc.blocks[i].map_marks(r, move |m| m.link = url.clone());
            }
        }
        self.finish(false);
    }
    /// Replaces the text between `range` of the caret's block by a mention of `id`.
    pub fn insert_mention(&mut self, range: Range<usize>, id: &str, label: &str) {
        self.record(false);
        let b = self.sel.head.block;
        self.doc.blocks[b].delete(range.clone());
        let marks = Marks {
            mention: Some(id.to_owned()),
            ..Marks::default()
        };
        self.doc.blocks[b].insert(range.start, label, &marks);
        let after = range.start + label.len();
        self.doc.blocks[b].insert(after, " ", &Marks::default());
        self.sel = Selection::caret(Pos::new(b, after + 1));
        self.finish(false);
    }
    /// Sets the kind of every selected block, or returns them to paragraphs when they all have it already.
    pub fn toggle_block(&mut self, kind: BlockKind) {
        self.record(false);
        let range = self.sel.start().block..=self.sel.end().block;
        let all = self.doc.blocks[range.clone()]
            .iter()
            .all(|b| same_family(&b.kind, &kind));
        for b in &mut self.doc.blocks[range] {
            if !b.kind.has_text() {
                continue;
            }
            b.kind = if all {
                BlockKind::Paragraph
            } else {
                kind.clone()
            };
            if !b.kind.is_list() {
                b.indent = 0;
            }
        }
        self.finish(false);
    }
    /// Indents (`1`) or outdents (`-1`) the selected list items; returns whether any moved.
    pub fn indent(&mut self, delta: i8) -> bool {
        let range = self.sel.start().block..=self.sel.end().block;
        let can = self.doc.blocks[range.clone()].iter().any(|b| {
            b.kind.is_list()
                && if delta > 0 {
                    b.indent < MAX_INDENT
                } else {
                    b.indent > 0
                }
        });
        if !can {
            return false;
        }
        self.record(false);
        for b in &mut self.doc.blocks[range] {
            if b.kind.is_list() {
                b.indent = if delta > 0 {
                    (b.indent + 1).min(MAX_INDENT)
                } else {
                    b.indent.saturating_sub(1)
                };
            }
        }
        self.finish(false);
        true
    }
    /// Ticks or unticks the task at `block`.
    pub fn toggle_task(&mut self, block: usize) {
        if let Some(BlockKind::Task { checked }) =
            self.doc.blocks.get(block).map(|b| b.kind.clone())
        {
            self.record(false);
            self.doc.blocks[block].kind = BlockKind::Task { checked: !checked };
            self.finish(false);
        }
    }
    /// Inserts a picture on its own line at the caret.
    pub fn insert_image(&mut self, src: &str, alt: &str) {
        self.record(false);
        self.remove_selection();
        let h = self.sel.head;
        let blk = &self.doc.blocks[h.block];
        let image = Block::new(BlockKind::Image {
            src: src.to_owned(),
            alt: alt.to_owned(),
        });
        if blk.kind.has_text() && blk.is_empty() && blk.kind == BlockKind::Paragraph {
            self.doc.blocks[h.block] = image;
            self.doc
                .blocks
                .insert(h.block + 1, Block::new(BlockKind::Paragraph));
            self.sel = Selection::caret(Pos::new(h.block + 1, 0));
        } else {
            if !blk.kind.has_text() || h.offset == blk.len() {
                self.doc.blocks.insert(h.block + 1, image);
                if h.block + 2 >= self.doc.blocks.len() {
                    self.doc.blocks.push(Block::new(BlockKind::Paragraph));
                }
                self.sel = Selection::caret(Pos::new(h.block + 2, 0));
            } else {
                self.split_block(false);
                self.doc.blocks.insert(h.block + 1, image);
                self.sel = Selection::caret(Pos::new(h.block + 2, 0));
            }
        }
        self.finish(false);
    }
    /// Pastes a document fragment at the caret.
    pub fn insert_doc(&mut self, fragment: &Doc) {
        if fragment.blocks.is_empty() || fragment.is_blank() {
            return;
        }
        self.record(false);
        self.remove_selection();
        let h = self.sel.head;
        if !self.doc.blocks[h.block].kind.has_text() {
            self.doc
                .blocks
                .insert(h.block + 1, Block::new(BlockKind::Paragraph));
            self.sel = Selection::caret(Pos::new(h.block + 1, 0));
        }
        let h = self.sel.head;
        let tail = self.doc.blocks[h.block].split_off(h.offset);
        let mut frag = fragment.blocks.clone();
        let head_empty = self.doc.blocks[h.block].is_empty()
            && self.doc.blocks[h.block].kind == BlockKind::Paragraph;
        let first = frag.remove(0);
        let mut at = h.block;
        if first.kind.has_text() {
            let blk = &mut self.doc.blocks[at];
            if head_empty {
                blk.kind = first.kind.clone();
                blk.indent = first.indent;
            }
            let len = blk.len();
            blk.insert_runs(len, first.runs);
        } else {
            at += 1;
            self.doc.blocks.insert(at, first);
        }
        // Splicing moves the blocks after the caret once, however much is pasted.
        let added = frag.len();
        self.doc.blocks.splice(at + 1..at + 1, frag);
        at += added;
        if self.doc.blocks[at].kind.has_text() {
            let blk = &mut self.doc.blocks[at];
            let end = blk.len();
            blk.insert_runs(end, tail);
            self.sel = Selection::caret(Pos::new(at, end));
        } else {
            let kind = self.doc.blocks[h.block].kind.clone();
            self.doc.blocks.insert(
                at + 1,
                Block {
                    kind: if kind.has_text() {
                        kind
                    } else {
                        BlockKind::Paragraph
                    },
                    indent: 0,
                    runs: tail,
                },
            );
            self.sel = Selection::caret(Pos::new(at + 1, 0));
        }
        self.finish(false);
    }
    /// Cuts the selection and returns it as a fragment.
    pub fn cut(&mut self) -> Doc {
        let fragment = self.selected_doc();
        if !self.sel.is_collapsed() {
            self.record(false);
            self.remove_selection();
            self.finish(false);
        }
        fragment
    }
    /// A run of text with the marks it would be typed with, for the host's own use.
    pub fn typing_marks(&self) -> Marks {
        self.marks_for_typing(self.sel.head)
    }
    /// Runs of the caret's block.
    pub fn runs(&self, block: usize) -> &[Run] {
        &self.doc.blocks[block].runs
    }
}

fn same_family(a: &BlockKind, b: &BlockKind) -> bool {
    match (a, b) {
        (BlockKind::Task { .. }, BlockKind::Task { .. })
        | (BlockKind::Code { .. }, BlockKind::Code { .. }) => true,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_shares_the_blocks_that_did_not_change() {
        let mut e = Editor::new(Doc::from_plain("one\ntwo\nthree"));
        e.insert_text("a");
        e.backspace();
        let (first, second) = (&e.undo[0].blocks, &e.undo[1].blocks);
        assert!(!Arc::ptr_eq(&first[0], &second[0]));
        assert!(Arc::ptr_eq(&first[1], &second[1]));
        assert!(Arc::ptr_eq(&first[2], &second[2]));
        assert!(e.undo() && e.undo());
        assert_eq!(e.doc().plain_text(), "one\ntwo\nthree");
        assert!(e.redo() && e.redo());
        assert_eq!(e.doc().plain_text(), "one\ntwo\nthree");
    }
}
