//! A Markdown page with one editable source span.
use super::{
    CompletionEditor, CompletionIntent, ImageState, MarkdownView, PictureAction, PictureBlock,
    PictureToken, TextEditor,
    card::{child_ctx, focus, full},
};
use crate::{
    AccessAction, AccessRole, BlockEdit, Canvas, ClipPolicy, Constraints, CornerRadii, Event,
    EventResponse, FormatEdit, FormatStyle, Insets, Key, LayoutNode, MouseButton, Point, Rect,
    Semantics, Size, SourceBlocks, SourceEdit, SourceKind, UiContext, Widget, WidgetId, WidgetRole,
    overlay::uncovered,
};
use std::{
    collections::{BTreeMap, VecDeque},
    ops::Range,
};

/// Presentation of a [LiveNote].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteMode {
    /// Select, copy and follow links without changing the document.
    Reader,
    /// Render all blocks except the one being edited.
    Live,
    /// Edit the entire original file.
    Raw,
}

struct Row {
    view: MarkdownView,
    picture: Option<usize>,
    rect: Rect,
}

struct Press {
    row: usize,
    origin: Point,
    edit: bool,
}

/// A single scrolling page. Mount at viewport height. The original document
/// stays authoritative even for markup the renderer does not understand.
pub struct LiveNote {
    id: WidgetId,
    doc: SourceBlocks,
    mode: NoteMode,
    field: TextEditor,
    span: Option<Range<usize>>,
    pending: String,
    restore_selection: Option<Range<usize>>,
    edits: VecDeque<SourceEdit>,
    undo: Vec<SourceEdit>,
    redo: Vec<SourceEdit>,
    link: Option<String>,
    bounds: Rect,
    first: usize,
    cut: f32,
    rows: BTreeMap<usize, Row>,
    pictures: BTreeMap<usize, (usize, PictureBlock)>,
    picture_focus: Option<usize>,
    current: usize,
    press: Option<Press>,
    reveal: bool,
    tail: Rect,
    field_visible: bool,
    caret: usize,
    own_stop: bool,
    revision: u64,
}

fn reachable(node: &LayoutNode) -> bool {
    node.interactive || node.children.iter().any(reachable)
}
fn request() -> EventResponse {
    EventResponse {
        request_focus: true,
        ..EventResponse::HANDLED_REPAINT
    }
}

impl LiveNote {
    /// Open in live mode without activating a field.
    pub fn new(doc: SourceBlocks) -> Self {
        Self {
            id: WidgetId::next(),
            doc,
            mode: NoteMode::Live,
            field: TextEditor::new(),
            span: None,
            pending: String::new(),
            restore_selection: None,
            edits: VecDeque::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            link: None,
            bounds: Rect::ZERO,
            first: 0,
            cut: 0.,
            rows: BTreeMap::new(),
            pictures: BTreeMap::new(),
            picture_focus: None,
            current: 0,
            press: None,
            reveal: false,
            tail: Rect::ZERO,
            field_visible: false,
            caret: 0,
            own_stop: false,
            revision: 0,
        }
    }

    /// Exact text to save, excluding any unfinished input method composition.
    pub fn source(&self) -> &str {
        self.doc.source()
    }

    /// Current presentation.
    pub fn mode(&self) -> NoteMode {
        self.mode
    }

    /// Drain accepted source changes in order.
    pub fn take_edit(&mut self) -> Option<SourceEdit> {
        self.edits.pop_front()
    }

    /// Replace the rendered view of a standalone image line with a host
    /// picture. The host decides which addresses to resolve.
    pub fn attach_picture(&mut self, byte: usize, picture: PictureBlock) -> bool {
        let Some(i) = self.doc.at(byte) else {
            return false;
        };
        let block = &self.doc.blocks()[i];
        let raw = self.source()[block.range.clone()].trim();
        if block.range.start != byte
            || !raw.starts_with("![")
            || !raw.contains("](")
            || !raw.ends_with(')')
        {
            return false;
        }
        self.pictures.insert(byte, (block.range.end, picture));
        self.rows.clear();
        true
    }

    /// Deliver pixels or a failure to a still-attached request.
    pub fn set_picture_state(&mut self, token: PictureToken, state: ImageState) -> bool {
        self.pictures
            .values_mut()
            .find(|(_, image)| image.token() == token)
            .is_some_and(|(_, image)| image.set_state(token, state))
    }

    /// Look up the host key for an Open, Copy or fresh Retry ticket.
    pub fn picture_key(&self, token: PictureToken) -> Option<&str> {
        self.pictures
            .values()
            .find(|(_, image)| image.token() == token)
            .map(|(_, image)| image.key())
    }

    /// Consume the next action from an embedded picture.
    pub fn take_picture_action(&mut self) -> Option<PictureAction> {
        self.pictures
            .values_mut()
            .find_map(|(_, image)| image.take_action())
    }

    // Move unaffected anchors by the splice delta. If an image is edited
    // or joins another block, drop its request along with the old source.
    fn shift_pictures(&mut self, edit: &SourceEdit) {
        self.revision += 1;
        let r = edit.range();
        self.picture_focus = None;
        for (mut start, (mut end, image)) in std::mem::take(&mut self.pictures) {
            if start >= r.end {
                start = start - r.len() + edit.text().len();
                end = end - r.len() + edit.text().len();
            } else if end > r.start {
                continue;
            }
            if self
                .doc
                .at(start)
                .is_some_and(|i| self.doc.blocks()[i].range == (start..end))
            {
                self.pictures.insert(start, (end, image));
            }
        }
    }

    fn record(&mut self, edit: SourceEdit) {
        self.shift_pictures(&edit);
        self.redo.clear();
        self.undo.push(edit.clone());
        self.edits.push_back(edit);
    }

    fn restore(&mut self, edit: &SourceEdit) -> bool {
        if self.mode == NoteMode::Reader
            || self.field.composition().is_some()
            || !self.doc.apply(edit)
        {
            return false;
        }
        let selection = edit.selection();
        self.activate_at(selection.start);
        if !selection.is_empty() && self.span.as_ref().is_some_and(|s| selection.end <= s.end) {
            self.restore_selection = Some(selection);
        }
        true
    }

    /// Apply an edit returned by a source command, unless its revision is stale.
    pub fn apply_edit(&mut self, edit: SourceEdit) -> bool {
        if !self.restore(&edit) {
            return false;
        }
        self.record(edit);
        true
    }

    /// Current document for planning source commands.
    pub fn document(&self) -> &SourceBlocks {
        &self.doc
    }

    /// The typed text from a `trigger` at the beginning of a line to the caret, such as `/list`.
    /// Outside of code, and only while nothing is selected. A host puts a [`Completion`] around
    /// the note, offers its commands for this range and puts the chosen block there with
    /// [`Self::insert_block`].
    ///
    /// [`Completion`]: crate::widgets::Completion
    pub fn leading_query(&self, trigger: char) -> Option<Range<usize>> {
        let caret = self.selection().filter(|s| s.is_empty())?.end;
        let before = self.source().get(..caret)?;
        let line = before.rfind('\n').map_or(0, |i| i + 1);
        let typed = before[line..].trim_start_matches(' ');
        let start = caret - typed.len();
        let code = self.doc.at(line).is_some_and(|i| {
            let b = &self.doc.blocks()[i];
            b.kind == SourceKind::Fence && b.range.contains(&line)
        });
        (typed.starts_with(trigger) && start - line < 4 && !code).then_some(start..caret)
    }

    /// Replaces `range`, which begins a line, with the Markdown of a block and selects `select`
    /// inside of that text, in one step to undo. Empty lines keep the block apart from words
    /// directly above it, and below it when `text` ends its line.
    pub fn insert_block(&mut self, range: Range<usize>, text: &str, select: Range<usize>) -> bool {
        let (Some(above), Some(below)) = (
            self.source().get(..range.start),
            self.source().get(range.end..),
        ) else {
            return false;
        };
        if text.get(select.clone()).is_none() {
            return false;
        }
        let line = above.rfind('\n').map_or(0, |i| i + 1);
        let joined = above[..line]
            .lines()
            .last()
            .is_some_and(|l| !l.trim().is_empty());
        let mut block = String::new();
        if joined {
            block.push('\n');
        }
        let start = range.start + block.len();
        block.push_str(text);
        let next = below.strip_prefix('\n').unwrap_or(below);
        if text.ends_with('\n') && next.lines().next().is_some_and(|l| !l.trim().is_empty()) {
            block.push('\n');
        }
        let Some(edit) = self.doc.plan(range.clone(), &block) else {
            return false;
        };
        let was = self.selection().unwrap_or(range.end..range.end);
        self.apply_edit(edit.selections(was, start + select.start..start + select.end))
    }

    /// Undo one source change, even after switching blocks or presentation.
    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        let reverse = edit.inverse();
        if !self.restore(&reverse) {
            self.undo.push(edit);
            return false;
        }
        self.shift_pictures(&reverse);
        self.edits.push_back(reverse);
        self.redo.push(edit);
        true
    }

    /// Reapply a source change removed by [Self::undo].
    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo.pop() else {
            return false;
        };
        if !self.restore(&edit) {
            self.redo.push(edit);
            return false;
        }
        self.shift_pictures(&edit);
        self.edits.push_back(edit.clone());
        self.undo.push(edit);
        true
    }

    /// Format the selection using the same edit as the keyboard shortcuts.
    pub fn format(&mut self, style: FormatStyle<'_>) -> bool {
        if self.mode == NoteMode::Reader || self.field.composition().is_some() {
            return false;
        }
        let Some(selection) = self.selection() else {
            return false;
        };
        let Some(edit) = FormatEdit::plan(&self.doc, selection.clone(), style) else {
            return false;
        };
        if !self.pending.is_empty() {
            let text = format!("{}{}", self.pending, edit.text());
            let r = edit.selection();
            let shift = self.pending.len();
            let Some(appended) = self.doc.plan(edit.range(), &text) else {
                return false;
            };
            return self.apply_edit(appended.selections(selection, r.start + shift..r.end + shift));
        }
        self.apply_edit(edit)
    }

    fn command(&mut self, key: Key, m: crate::Modifiers) -> bool {
        if self.mode == NoteMode::Reader || self.field.composition().is_some() {
            return false;
        }
        if m.primary() && !m.alt {
            match key {
                Key::Character('b' | 'B') if !m.shift => return self.format(FormatStyle::Bold),
                Key::Character('i' | 'I') if !m.shift => return self.format(FormatStyle::Italic),
                Key::Character('x' | 'X') if m.shift => return self.format(FormatStyle::Strike),
                Key::Character('e' | 'E') if !m.shift => return self.format(FormatStyle::Code),
                Key::Character('z' | 'Z') if !m.shift => return self.undo(),
                Key::Character('z' | 'Z' | 'y' | 'Y') => return self.redo(),
                _ => {}
            }
        }
        if self.mode != NoteMode::Live || m != crate::Modifiers::default() {
            return false;
        }
        let Some(selection) = self.selection() else {
            return false;
        };
        if selection.is_empty() {
            if let Some(to) = BlockEdit::destination(&self.doc, selection.start, key) {
                return self.activate_at(to);
            }
        }
        if !self.pending.is_empty() {
            return false;
        }
        BlockEdit::plan(&self.doc, selection, key).is_some_and(|edit| self.apply_edit(edit))
    }

    /// Take the latest link destination for host handling.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.link.take()
    }

    // The parent can issue a command outside event dispatch. Deliver its
    // selection through the field's UTF-8 editing channel at the next context.
    fn restore_field(&mut self, ctx: &UiContext<'_>) {
        if let (Some(r), Some(span)) = (self.restore_selection.take(), self.span.as_ref()) {
            let id = self.field.id();
            let action = AccessAction::SetTextSelection(r.start - span.start..r.end - span.start);
            self.field
                .handle_accessibility_action(id, &action, &child_ctx(ctx, self.id, id));
        }
    }

    /// Selection in the active field, in absolute UTF-8 bytes.
    pub fn selection(&self) -> Option<Range<usize>> {
        let start = self.span.as_ref()?.start;
        if let Some(s) = &self.restore_selection {
            return Some(s.clone());
        }
        let (a, b) = self.field.selection().unwrap_or_else(|| {
            let end = self
                .field
                .value()
                .char_indices()
                .nth(self.field.caret())
                .map_or(self.field.value().len(), |(i, _)| i);
            (end, end)
        });
        Some(start + a.min(b)..start + a.max(b))
    }

    /// Text selected for copying in the current block.
    pub fn selected_text(&self) -> Option<&str> {
        if self.span.is_some() {
            if let Some(r) = self.restore_selection.clone() {
                return self.source().get(r);
            }
            return Some(self.field.selected_text()).filter(|s| !s.is_empty());
        }
        self.rows.get(&self.current)?.view.selected_text()
    }

    /// Switch presentation while preserving the source and caret.
    /// Finish or cancel input method composition before switching.
    pub fn set_mode(&mut self, mode: NoteMode) {
        if mode == self.mode || self.field.composition().is_some() {
            return;
        }
        self.caret = self.selection().map_or(self.caret, |s| s.end);
        self.span = None;
        self.press = None;
        self.picture_focus = None;
        self.mode = mode;
        self.rows.clear();
        if mode != NoteMode::Reader {
            self.activate_at(self.caret);
        }
    }

    /// Activate the block containing this source byte. Returns false for
    /// invalid boundaries, unfinished composition and read-only pages.
    pub fn activate_at(&mut self, byte: usize) -> bool {
        if self.mode == NoteMode::Reader
            || !self.source().is_char_boundary(byte)
            || self.field.composition().is_some()
        {
            return false;
        }
        let range = if self.mode == NoteMode::Raw {
            0..self.source().len()
        } else if let Some(i) = self.doc.at(byte) {
            let r = self.doc.blocks()[i].range.clone();
            if r.start <= byte && byte <= r.end {
                r
            } else {
                byte..byte
            }
        } else {
            byte..byte
        };
        self.open(range, byte);
        true
    }

    /// Shows a place found by a search and marks it, as far as it lies in one block. Nothing takes
    /// the keyboard, so a person goes on typing in the search field. A page to read only scrolls
    /// there. Returns false for invalid boundaries and unfinished composition.
    pub fn select_bytes(&mut self, range: Range<usize>) -> bool {
        if self.source().get(range.clone()).is_none() || self.field.composition().is_some() {
            return false;
        }
        if self.mode == NoteMode::Reader {
            let Some(i) = self.doc.at(range.start) else {
                return false;
            };
            self.current = i;
            self.reveal = true;
            return true;
        }
        if !self.activate_at(range.start) {
            return false;
        }
        let end = self.span.as_ref().map_or(range.end, |s| s.end);
        self.restore_selection = Some(range.start..range.end.min(end));
        true
    }

    fn open(&mut self, range: Range<usize>, byte: usize) {
        self.restore_selection = None;
        self.picture_focus = None;
        self.pending.clear();
        self.caret = byte;
        self.rows.clear();
        self.current = self
            .doc
            .blocks()
            .partition_point(|b| b.range.start < range.start);
        self.field = TextEditor::new()
            .with_label(if self.mode == NoteMode::Raw {
                "Markdown source"
            } else {
                "Edit block"
            })
            .with_frameless(self.mode == NoteMode::Live)
            .with_value(&self.source()[range.clone()]);
        self.field
            .set_caret(self.source()[range.start..byte].chars().count());
        self.span = Some(range);
        self.reveal = true;
        self.press = None;
    }

    fn append(&mut self) {
        if self.mode != NoteMode::Live || self.field.composition().is_some() {
            return;
        }
        let len = self.source().len();
        self.open(len..len, len);
        if !self.doc.blocks().is_empty() {
            let s = self.source();
            let nl = if s.contains("\r\n") { "\r\n" } else { "\n" };
            let breaks = s
                .bytes()
                .rev()
                .filter(|&b| b != b'\r')
                .take_while(|&b| b == b'\n')
                .take(2)
                .count();
            self.pending = nl.repeat(2 - breaks);
        }
    }

    // TextEditor owns typing, IME and clipboard. Only the changed middle
    // crosses into the source, including in whole-document mode.
    fn flush(&mut self, before: Option<Range<usize>>) {
        let Some(span) = self.span.clone() else {
            return;
        };
        if self.field.composition().is_some() {
            return;
        }
        let old = &self.doc.source()[span.clone()];
        let new = self.field.value();
        if old == new {
            return;
        }
        let left = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let right = old[left..]
            .chars()
            .rev()
            .zip(new[left..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let mut text = std::mem::take(&mut self.pending);
        let start = span.start + text.len();
        text.push_str(&new[left..new.len() - right]);
        if let Some(edit) = self.doc.replace(span.start + left..span.end - right, &text) {
            let end = start + new.len();
            self.span = Some(start..end);
            // Repeated text can move the minimal splice away from the caret.
            let edit = match (before, self.selection()) {
                (Some(old), Some(new)) => edit.selections(old, new),
                _ => edit,
            };
            self.record(edit);
            self.rows.clear();
            // Removing a marker can join this line to its neighbours.
            // Keep the expanded source in the field exactly once.
            if self.mode == NoteMode::Live {
                let here = self.doc.at(start).map(|i| &self.doc.blocks()[i].range);
                let last = self.doc.at(end).map(|i| &self.doc.blocks()[i].range);
                let from = here
                    .filter(|r| r.start < start && r.end > start)
                    .map_or(start, |r| r.start);
                let to = last
                    .filter(|r| r.start < end && r.end > end)
                    .map_or(end, |r| r.end);
                if from != start || to != end {
                    let caret = self.selection().map_or(end, |s| s.end);
                    self.open(from..to, caret);
                }
            }
        }
    }

    fn edited_rows(&self) -> Range<usize> {
        let Some(r) = &self.span else {
            return usize::MAX..usize::MAX;
        };
        let blocks = self.doc.blocks();
        blocks.partition_point(|b| b.range.start < r.start)
            ..blocks.partition_point(|b| b.range.start < r.end)
    }

    fn row_height(&mut self, i: usize, width: f32, ctx: &UiContext<'_>) -> f32 {
        let pad = ctx.theme.spacing.s2;
        if self.span.is_some() && i == self.current {
            return self
                .field
                .measure(
                    Constraints::loose(Size::new(width - 2. * pad, f32::INFINITY)),
                    ctx,
                )
                .height
                + 2. * pad;
        }
        let source_index = self.source_index(i);
        let row = self.rows.entry(i).or_insert_with(|| {
            let b = &self.doc.blocks()[source_index];
            let mut view = MarkdownView::new(&self.doc.source()[b.range.clone()]);
            view.fixed_tasks = self.mode == NoteMode::Reader || b.kind != SourceKind::Task;
            Row {
                picture: self
                    .pictures
                    .contains_key(&b.range.start)
                    .then_some(b.range.start),
                view,
                rect: Rect::ZERO,
            }
        });
        if let Some((_, image)) = row.picture.and_then(|key| self.pictures.get(&key)) {
            return image
                .measure(
                    Constraints::loose(Size::new(width - 2. * pad, f32::INFINITY)),
                    ctx,
                )
                .height
                + 2. * pad;
        }
        row.view
            .content_height(width, ctx)
            .max(ctx.control_height())
    }

    fn source_index(&self, i: usize) -> usize {
        let range = self.edited_rows();
        if i > range.start {
            range.end + (i - range.start - 1)
        } else {
            i
        }
    }

    fn page(&mut self, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let r = self.bounds;
        let t = ctx.theme;
        let pad = t.spacing.s2;
        let count =
            self.doc.blocks().len() + usize::from(self.span.is_some()) - self.edited_rows().len();
        let gap = if ctx.compact { t.spacing.touch_gap } else { 0. };
        self.first = self.first.min(count);
        if self.reveal && self.current < self.first {
            self.first = self.current;
            self.cut = 0.;
        }
        while self.cut < 0. && self.first > 0 {
            self.first -= 1;
            self.cut += self.row_height(self.first, r.width, ctx) + gap;
        }
        self.cut = self.cut.max(0.);
        // Anchor scrolling to the top block and its local displacement. A
        // jump to the end never has to typeset the intervening paragraphs.
        self.field_visible = false;
        let mut y = r.y - self.cut;
        let mut nodes = Vec::new();
        let mut i = self.first;
        while i < count && y < r.bottom() {
            let h = self.row_height(i, r.width, ctx);
            if y + h + gap <= r.y {
                self.first = i + 1;
                self.cut -= h + gap;
            } else {
                let rect = Rect::new(r.x, y, r.width, h);
                if self.span.is_some() && i == self.current {
                    self.field_visible = true;
                    let node = self.field.layout(
                        rect.inset(Insets::all(pad)),
                        &child_ctx(ctx, self.id, self.field.id()),
                    );
                    nodes.push(node);
                } else if let Some(row) = self.rows.get_mut(&i) {
                    row.rect = rect;
                    if let Some((_, image)) =
                        row.picture.and_then(|key| self.pictures.get_mut(&key))
                    {
                        let sub = UiContext {
                            focused: (self.picture_focus == Some(i) && ctx.is_focused(self.id))
                                .then_some(image.id()),
                            ..*ctx
                        };
                        nodes.push(image.layout(rect.inset(Insets::all(pad)), &sub));
                    } else {
                        let mut node = row.view.layout(rect, ctx);
                        let role = if self.mode == NoteMode::Live {
                            AccessRole::Button
                        } else {
                            AccessRole::StaticText
                        };
                        let text = row.view.rendered().trim();
                        let label = if text.is_empty() { "Divider" } else { text };
                        node.semantics =
                            Some(Semantics::new(role).named(label).with_place(i + 1, count));
                        nodes.push(node);
                    }
                }
            }
            i += 1;
            y += h + gap;
        }
        self.rows
            .retain(|&k, _| k >= self.first && k < i && (self.span.is_none() || k != self.current));
        self.tail = Rect::new(r.x, y, r.width, (r.bottom() - y).max(0.));
        if self.reveal {
            if self.current >= i && self.current < count {
                self.first = self.current;
                self.cut = 0.;
                return self.page(ctx);
            }
            self.reveal = false;
            if self.span.is_some() {
                let area = uncovered(r).inset(Insets::all(pad));
                let focused = UiContext {
                    focused: Some(self.field.id()),
                    ..*ctx
                };
                if let Some(caret) = self.field.ime_cursor_rect(&focused) {
                    let delta =
                        (caret.y - area.y).min(0.) + (caret.bottom() - area.bottom()).max(0.);
                    if delta.abs() > 0.5 {
                        self.cut += delta;
                        return self.page(ctx);
                    }
                }
            }
        }
        let tail = if self.mode == NoteMode::Live {
            t.control_heights.md * 5.
        } else {
            0.
        };
        if i == count && (self.first > 0 || self.cut > 0.) && y + tail < r.bottom() - 0.5 {
            self.cut -= r.bottom() - y - tail;
            return self.page(ctx);
        }
        if self.mode == NoteMode::Live && self.tail.height >= ctx.control_height() {
            nodes.push(
                LayoutNode::new(
                    self.id.derived(0),
                    "Append paragraph",
                    WidgetRole::Control,
                    self.tail,
                )
                .with_semantics(Semantics::new(AccessRole::Button).named("Append paragraph")),
            );
        }
        nodes
    }

    fn outcome(&mut self, i: usize) {
        let Some(row) = self.rows.get_mut(&i) else {
            return;
        };
        if let Some(url) = row.view.take_activated_link() {
            self.link = Some(url);
        }
        if let Some((_, checked)) = row.view.take_toggled_task() {
            let source_index = self.source_index(i);
            let b = &self.doc.blocks()[source_index];
            if self.mode == NoteMode::Reader || b.kind != SourceKind::Task {
                return;
            }
            if let Some(start) = self.source()[b.range.clone()].find('[') {
                let at = b.range.start + start + 1;
                if let Some(edit) = self
                    .doc
                    .replace(at..at + 1, if checked { "x" } else { " " })
                {
                    self.record(edit);
                }
            }
        }
    }

    fn forward(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let editing = matches!(
            e,
            Event::KeyDown { .. } | Event::Ime(_) | Event::TextInput(_)
        );
        let before = if editing && self.field.composition().is_none() {
            self.selection()
        } else {
            None
        };
        let resp = self
            .field
            .handle_event(e, &child_ctx(ctx, self.id, self.field.id()));
        if resp.handled || matches!(e, Event::FocusLost) {
            self.flush(before);
            self.reveal |= editing;
        }
        resp
    }

    // A rendered selection or picture action owns keyboard input. Retain
    // that row when the editor gives way to its rendered blocks.
    fn focus_rendered(&mut self, row: usize) {
        if self.field.composition().is_some() {
            return;
        }
        self.caret = self.selection().map_or(self.caret, |s| s.end);
        self.current = self.source_index(row);
        self.reveal = false;
        if self.span.take().is_some() {
            if let Some(chosen) = self.rows.remove(&row) {
                self.rows.clear();
                self.rows.insert(self.current, chosen);
            }
        }
        self.picture_focus = self
            .rows
            .get(&self.current)
            .and_then(|r| r.picture)
            .map(|_| self.current);
    }

    fn point(&mut self, e: &Event, p: Point, ctx: &UiContext<'_>) -> EventResponse {
        let inside = self.bounds.contains_half_open(p);
        if let Event::Scroll { delta_y, .. } = *e {
            if !inside {
                return EventResponse::IGNORED;
            }
            self.press = None;
            self.cut += delta_y;
            return EventResponse::HANDLED_REPAINT;
        }
        let down = matches!(
            e,
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            }
        );
        let up = matches!(
            e,
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            }
        );
        if down {
            self.picture_focus = None;
            self.press = None;
        }
        if self.span.is_some()
            && self.field_visible
            && self.picture_focus.is_none()
            && self.press.is_none()
            && (self.field.is_pressed() || (inside && self.field.bounds().contains_half_open(p)))
        {
            return self.forward(e, ctx);
        }
        let under = self
            .rows
            .iter()
            .find(|(_, row)| inside && row.rect.contains_half_open(p))
            .map(|(&i, _)| i);
        for (&i, row) in &self.rows {
            if down && !inside {
                break;
            }
            if let Some((_, image)) = row.picture.and_then(|key| self.pictures.get_mut(&key)) {
                let resp = image.handle_event(e, &child_ctx(ctx, self.id, image.id()));
                if resp.handled {
                    if down {
                        self.picture_focus = Some(i);
                    } else if up {
                        self.focus_rendered(i);
                    }
                    return resp;
                }
            }
        }
        let tail = inside && self.tail.contains_half_open(p) && self.mode == NoteMode::Live;
        if down {
            if let Some(i) = under.or(tail.then_some(usize::MAX)) {
                let edit = self
                    .rows
                    .get(&i)
                    .is_none_or(|row| row.view.hit(p).is_none());
                self.press = Some(Press {
                    row: i,
                    origin: p,
                    edit,
                });
                if self.span.is_none() && !tail {
                    if let Some(old) = self.rows.get_mut(&self.current) {
                        old.view.handle_event(&Event::FocusLost, ctx);
                    }
                    self.current = i;
                }
            }
        }
        if let Some(press) = &mut self.press {
            if (p.x - press.origin.x).hypot(p.y - press.origin.y) > 4.
                || matches!(e, Event::MultiClick { .. })
            {
                press.edit = false;
            }
        }
        let target = self.press.as_ref().map(|press| press.row).or(under);
        let mut resp = EventResponse::IGNORED;
        for (&i, row) in &mut self.rows {
            if target == Some(i) || matches!(e, Event::PointerMove(_)) {
                resp = resp.merge(
                    row.view
                        .handle_event(e, &child_ctx(ctx, self.id, row.view.id())),
                );
            }
        }
        if up {
            if let Some(press) = self.press.take() {
                if press.edit && self.mode == NoteMode::Live {
                    if tail && press.row == usize::MAX {
                        self.append();
                        return request();
                    }
                    if under == Some(press.row) {
                        let i = self.source_index(press.row);
                        let range = self.doc.blocks()[i].range.clone();
                        if self.activate_at(range.start) {
                            self.layout(self.bounds, ctx);
                            let point = Point::new(
                                p.x,
                                p.y.clamp(self.field.bounds().y, self.field.bounds().bottom()),
                            );
                            let modifiers = Default::default();
                            let button = MouseButton::Left;
                            self.forward(
                                &Event::PointerDown {
                                    pos: point,
                                    button,
                                    modifiers,
                                },
                                ctx,
                            );
                            self.forward(
                                &Event::PointerUp {
                                    pos: point,
                                    button,
                                    modifiers,
                                },
                                ctx,
                            );
                        }
                        return request();
                    }
                }
                self.outcome(press.row);
                if self
                    .rows
                    .get(&press.row)
                    .is_some_and(|r| r.view.selected_text().is_some())
                {
                    self.focus_rendered(press.row);
                }
            }
        }
        if down && tail { request() } else { resp }
    }
}

impl CompletionEditor for LiveNote {
    fn completion_anchor(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let mut caret = self.ime_cursor_rect(ctx)?;
        // Below the last line the frame of the field begins right away.
        let end = self.field.bounds().bottom() + ctx.theme.spacing.s1;
        if self.mode == NoteMode::Live && end - caret.bottom() < caret.height {
            caret.height = end - caret.y;
        }
        Some(caret)
    }
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        let selected = self.selection()?;
        let ready = self.mode != NoteMode::Reader
            && self.picture_focus.is_none()
            && self.field.composition().is_none()
            && selected.is_empty()
            && selected.end == range.end
            && self.source().get(range).is_some();
        ready.then_some(self.revision)
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, _mention: bool) -> bool {
        if self.completion_revision(intent.range.clone()) != Some(intent.revision) {
            return false;
        }
        let end = intent.range.start + text.len();
        let was = intent.range.end..intent.range.end;
        self.doc
            .plan(intent.range.clone(), text)
            .is_some_and(|edit| self.apply_edit(edit.selections(was, end..end)))
    }
}

impl Widget for LiveNote {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        full(
            c,
            if c.max_height.is_finite() {
                c.max_height
            } else {
                ctx.control_height() * 10.
            },
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.restore_field(ctx);
        self.bounds = r;
        let children = if self.mode == NoteMode::Raw {
            let s = ctx.theme.spacing;
            let gutter = Insets::symmetric(s.s5 + s.s0_5, s.s4 + s.s0_5);
            vec![
                self.field
                    .layout(r.inset(gutter), &child_ctx(ctx, self.id, self.field.id())),
            ]
        } else if !r.is_empty() {
            self.page(ctx)
        } else {
            Vec::new()
        };
        // Plain words offer nothing to press. Then the page itself is where Tab stops, to scroll
        // it or to begin writing.
        self.own_stop = !children.iter().any(reachable);
        LayoutNode::new(self.id, "Note", WidgetRole::Container, r)
            .with_interactive(self.own_stop)
            .with_semantics(Semantics::new(AccessRole::ScrollArea).named("Note"))
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        c.push_clip(self.bounds);
        if self.rows.is_empty() && self.span.is_none() && ctx.is_focus_visible(self.id) {
            let line = Rect {
                height: ctx.control_height().min(self.bounds.height),
                ..self.bounds
            };
            let inside = line.inset(Insets::all(t.focus_width + t.focus_offset));
            focus(c, inside, CornerRadii::all(t.radii.sm), t);
        }
        for (&i, row) in &self.rows {
            let selected = self.span.is_none() && self.current == i;
            let sub = UiContext {
                focused: (selected && ctx.is_focused(self.id)).then_some(row.view.id()),
                ..*ctx
            };
            if self.press.as_ref().is_some_and(|p| p.row == i && p.edit) {
                c.fill_rounded_rect(row.rect, CornerRadii::all(t.radii.md), t.palette.press);
            }
            if let Some((_, image)) = row.picture.and_then(|key| self.pictures.get(&key)) {
                let sub = UiContext {
                    focused: (self.picture_focus == Some(i) && ctx.is_focused(self.id))
                        .then_some(image.id()),
                    ..*ctx
                };
                image.paint(c, &sub);
            } else {
                row.view.paint(c, &sub);
            }
        }
        if self.span.is_some() && (self.mode == NoteMode::Raw || self.field_visible) {
            let ctx = &UiContext {
                focused: ctx.focused.filter(|_| self.picture_focus.is_none()),
                ..*ctx
            };
            let r = self.field.bounds();
            if self.mode == NoteMode::Live {
                let border = r.inflate(t.spacing.s1);
                let radii = CornerRadii::all(t.radii.sm);
                c.fill_rounded_rect(border, radii, t.palette.surface_sunken);
                if ctx.is_focused(self.id) {
                    c.stroke_rounded_rect(border, radii, t.input_border_width(), t.palette.focus);
                    if ctx.is_focus_visible(self.id) {
                        focus(c, border, radii, t);
                    }
                }
            }
            self.field
                .paint(c, &child_ctx(ctx, self.id, self.field.id()));
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.span.as_ref()?;
        if self.picture_focus.is_some() {
            return None;
        }
        if self.mode == NoteMode::Live && !self.field_visible {
            return None;
        }
        self.field
            .ime_cursor_rect(&child_ctx(ctx, self.id, self.field.id()))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.restore_field(ctx);
        if e.pointer_position().is_none() {
            let i = self.picture_focus.unwrap_or(self.current);
            let picture = self.rows.get(&i).and_then(|row| row.picture);
            if let Some((_, image)) = picture.and_then(|k| self.pictures.get_mut(&k)) {
                let resp = image.handle_event(e, &child_ctx(ctx, self.id, image.id()));
                if resp.handled {
                    self.picture_focus = Some(i);
                    return resp;
                }
                if resp.release_focus || matches!(e, Event::FocusLost) {
                    self.picture_focus = None;
                }
            }
        }
        if let Event::KeyDown { key, modifiers, .. } = *e {
            if ctx.is_focused(self.id) && self.command(key, modifiers) {
                return request();
            }
        }
        if self.mode == NoteMode::Raw {
            return self.forward(e, ctx);
        }
        if let Some(p) = e.pointer_position() {
            return self.point(e, p, ctx);
        }
        if matches!(e, Event::FocusLost) {
            self.press = None;
        }
        if self.span.is_some() {
            return self.forward(e, ctx);
        }
        if let Event::KeyDown { key, .. } = *e {
            if ctx.is_focused(self.id) {
                let n = self.doc.blocks().len();
                match key {
                    Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End if n > 0 => {
                        self.picture_focus = None;
                        self.current = match key {
                            Key::ArrowUp => self.current.saturating_sub(1),
                            Key::ArrowDown => (self.current + 1).min(n - 1),
                            Key::Home => 0,
                            _ => n - 1,
                        };
                        self.reveal = true;
                        return request();
                    }
                    Key::PageDown | Key::PageUp => {
                        self.cut += if key == Key::PageDown {
                            self.bounds.height
                        } else {
                            -self.bounds.height
                        };
                        return request();
                    }
                    _ => {}
                }
            }
        }
        let mut resp = EventResponse::IGNORED;
        if let Some(row) = self.rows.get_mut(&self.current) {
            resp = row
                .view
                .handle_event(e, &child_ctx(ctx, self.id, row.view.id()));
            self.outcome(self.current);
        }
        if !resp.handled
            && ctx.is_focused(self.id)
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::Enter,
                    ..
                }
            )
            && self.mode == NoteMode::Live
        {
            if let Some(block) = self.doc.blocks().get(self.current) {
                self.activate_at(block.range.start);
            } else {
                self.append();
            }
            return request();
        }
        resp
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.restore_field(ctx);
        if target == self.id.derived(0)
            && self.mode == NoteMode::Live
            && matches!(action, AccessAction::Press)
        {
            self.append();
            return request();
        }
        if target == self.field.id() && self.span.is_some() {
            let before = self
                .selection()
                .filter(|_| self.field.composition().is_none());
            let resp = self.field.handle_accessibility_action(
                target,
                action,
                &child_ctx(ctx, self.id, target),
            );
            self.flush(before);
            self.reveal = true;
            return resp;
        }
        for (&i, row) in &mut self.rows {
            if let Some((_, image)) = row.picture.and_then(|key| self.pictures.get_mut(&key)) {
                let resp = image.handle_accessibility_action(
                    target,
                    action,
                    &child_ctx(ctx, self.id, image.id()),
                );
                if resp.handled {
                    self.focus_rendered(i);
                    return resp;
                }
            }
            if target == row.view.id() && matches!(action, AccessAction::Press) {
                let byte = self.doc.blocks()[self.source_index(i)].range.start;
                return if self.activate_at(byte) {
                    request()
                } else {
                    EventResponse::IGNORED
                };
            }
            let resp = row.view.handle_accessibility_action(
                target,
                action,
                &child_ctx(ctx, self.id, row.view.id()),
            );
            if resp.handled {
                self.outcome(i);
                return resp;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}
