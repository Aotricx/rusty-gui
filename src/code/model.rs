//! Multi-cursor text editing with undo.

use super::document::{Document, Edited};
use crate::syntax::Lang;
use crate::text::segmentation::backspace;
use crate::text::{next_grapheme, next_word, prev_grapheme, prev_word, word_range_at};
use std::ops::Range;

/// A selection: `anchor` is where it started, `head` is the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Fixed end.
    pub anchor: usize,
    /// Moving end (the caret).
    pub head: usize,
}

impl Selection {
    /// A collapsed caret.
    #[must_use]
    pub const fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    /// Covered byte range, ordered.
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// `true` when nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// Horizontal caret movements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    /// One grapheme left, wrapping to the previous line.
    Left,
    /// One grapheme right, wrapping to the next line.
    Right,
    /// To the start of the previous word.
    WordLeft,
    /// To the end of the next word.
    WordRight,
    /// To the first non-blank character, or the line start when already there.
    LineStart,
    /// To the end of the line.
    LineEnd,
    /// To the start of the document.
    DocStart,
    /// To the end of the document.
    DocEnd,
}

/// Maps between byte offsets and visual `(row, column)` cells, so vertical
/// movement follows soft wrapping.
pub trait RowMap {
    /// Total visual rows.
    fn rows(&self) -> usize;
    /// Visual row and cell column of `offset`.
    fn row_col(&self, doc: &Document, offset: usize) -> (usize, usize);
    /// Offset nearest cell `col` on visual `row`.
    fn offset_at(&self, doc: &Document, row: usize, col: usize) -> usize;
}

#[derive(Clone, Debug)]
struct Applied {
    offset: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Debug)]
struct Group {
    /// One batch per edit operation. A batch is ascending and disjoint, with
    /// offsets into the text as it was before that batch.
    applied: Vec<Vec<Applied>>,
    before: Vec<Selection>,
    after: Vec<Selection>,
    typing: bool,
}

const HISTORY_LIMIT: usize = 1000;

enum After {
    /// One collapsed caret per edit, this many bytes into the inserted text.
    Carets(Vec<usize>),
    /// Existing selections shifted through the edits.
    Map,
}

/// A document with selections, undo history and language-aware editing.
#[derive(Clone, Debug)]
pub struct CodeModel {
    doc: Document,
    sel: Vec<Selection>,
    primary: usize,
    undo: Vec<Group>,
    redo: Vec<Group>,
    goal: Option<usize>,
    lang: Lang,
    tab: usize,
    spaces: bool,
    pending: Vec<Edited>,
}

fn pair_of(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' => '"',
        '\'' => '\'',
        '`' => '`',
        _ => return None,
    })
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl CodeModel {
    /// Creates a model over `text` with the caret at the start. Indents with
    /// four spaces.
    #[must_use]
    pub fn new(text: impl Into<String>, lang: Lang) -> Self {
        Self {
            doc: Document::new(text),
            sel: vec![Selection::caret(0)],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            goal: None,
            lang,
            tab: 4,
            spaces: true,
            pending: Vec::new(),
        }
    }

    /// The document.
    #[must_use]
    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        self.doc.text()
    }

    /// The language, which decides comment syntax and auto-closing quotes.
    #[must_use]
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Changes the language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    /// Tab stop width in cells.
    #[must_use]
    pub fn tab_width(&self) -> usize {
        self.tab
    }

    /// Sets the tab width and whether indentation uses spaces.
    pub fn set_indent(&mut self, width: usize, spaces: bool) {
        self.tab = width.clamp(1, 16);
        self.spaces = spaces;
    }

    /// Replaces the whole text, clearing selections and history.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let old = self.doc.line_count();
        self.doc = Document::new(text);
        self.sel = vec![Selection::caret(0)];
        self.primary = 0;
        self.undo.clear();
        self.redo.clear();
        self.goal = None;
        self.pending.push(Edited {
            first_line: 0,
            old_lines: old,
            new_lines: self.doc.line_count(),
        });
    }

    /// Line-structure changes since the last call, oldest first.
    pub fn take_edits(&mut self) -> Vec<Edited> {
        std::mem::take(&mut self.pending)
    }

    /// All selections in document order.
    #[must_use]
    pub fn selections(&self) -> &[Selection] {
        &self.sel
    }

    /// The selection that scrolling and status follow.
    #[must_use]
    pub fn primary(&self) -> Selection {
        self.sel[self.primary]
    }

    /// Replaces the selections (clamped, sorted, merged). The last given is primary.
    pub fn set_selections(&mut self, sels: Vec<Selection>) {
        let n = self.doc.len();
        let mut sels: Vec<Selection> = sels
            .into_iter()
            .map(|s| Selection {
                anchor: self.clamp(s.anchor.min(n)),
                head: self.clamp(s.head.min(n)),
            })
            .collect();
        if sels.is_empty() {
            sels.push(Selection::caret(0));
        }
        let last = sels.len() - 1;
        self.sel = sels;
        self.normalize(last);
        self.goal = None;
    }

    /// Selects `range` alone, caret at its end.
    pub fn select(&mut self, range: Range<usize>) {
        self.set_selections(vec![Selection {
            anchor: range.start,
            head: range.end,
        }]);
    }

    /// Selects the whole document.
    pub fn select_all(&mut self) {
        self.select(0..self.doc.len());
    }

    fn clamp(&self, offset: usize) -> usize {
        let mut o = offset.min(self.doc.len());
        while !self.doc.text().is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    /// Sorts and merges overlapping selections; `primary` indexes the current list.
    fn normalize(&mut self, primary: usize) {
        let mut items: Vec<(Selection, bool)> = self
            .sel
            .iter()
            .enumerate()
            .map(|(i, s)| (*s, i == primary))
            .collect();
        items.sort_by_key(|(s, _)| (s.range().start, s.range().end));
        let mut out: Vec<(Selection, bool)> = Vec::with_capacity(items.len());
        for (s, p) in items {
            if let Some((l, lp)) = out.last_mut() {
                let (a, b) = (l.range(), s.range());
                if b.start < a.end || (b.start == a.end && (a.is_empty() || b.is_empty())) {
                    let (lo, hi) = (a.start, a.end.max(b.end));
                    *l = if l.head >= l.anchor || s.head >= s.anchor {
                        Selection {
                            anchor: lo,
                            head: hi,
                        }
                    } else {
                        Selection {
                            anchor: hi,
                            head: lo,
                        }
                    };
                    *lp |= p;
                    continue;
                }
            }
            out.push((s, p));
        }
        self.primary = out
            .iter()
            .position(|(_, p)| *p)
            .unwrap_or(out.len().saturating_sub(1));
        self.sel = out.into_iter().map(|(s, _)| s).collect();
    }

    /// One-based `(line, column)` of `offset`, counting columns in characters.
    #[must_use]
    pub fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.doc.line_of(offset);
        let start = self.doc.line_start(line);
        let col = self.doc.slice(start..offset.max(start)).chars().count();
        (line + 1, col + 1)
    }

    // ---- movement -------------------------------------------------------

    fn step(&self, head: usize, m: Movement) -> usize {
        let doc = &self.doc;
        let line = doc.line_of(head);
        let r = doc.line_range(line);
        let text = doc.line(line);
        let col = head.saturating_sub(r.start).min(text.len());
        match m {
            Movement::Left => {
                if col == 0 {
                    if line == 0 {
                        0
                    } else {
                        doc.line_range(line - 1).end
                    }
                } else {
                    r.start + prev_grapheme(text, col)
                }
            }
            Movement::Right => {
                if col >= text.len() {
                    if line + 1 < doc.line_count() {
                        doc.line_start(line + 1)
                    } else {
                        r.end
                    }
                } else {
                    r.start + next_grapheme(text, col)
                }
            }
            Movement::WordLeft => {
                if col == 0 {
                    if line == 0 {
                        0
                    } else {
                        doc.line_range(line - 1).end
                    }
                } else {
                    r.start + prev_word(text, col)
                }
            }
            Movement::WordRight => {
                if col >= text.len() {
                    if line + 1 < doc.line_count() {
                        doc.line_start(line + 1)
                    } else {
                        r.end
                    }
                } else {
                    r.start + next_word(text, col)
                }
            }
            Movement::LineStart => {
                let first = text.len() - text.trim_start().len();
                if col == first {
                    r.start
                } else {
                    r.start + first
                }
            }
            Movement::LineEnd => r.end,
            Movement::DocStart => 0,
            Movement::DocEnd => doc.len(),
        }
    }

    /// Moves every caret; with `extend` the anchors stay and selections grow.
    pub fn move_by(&mut self, m: Movement, extend: bool) {
        let collapse = !extend && matches!(m, Movement::Left | Movement::Right);
        let sels: Vec<Selection> = self
            .sel
            .iter()
            .map(|s| {
                let head = if collapse && !s.is_empty() {
                    if m == Movement::Left {
                        s.range().start
                    } else {
                        s.range().end
                    }
                } else {
                    self.step(s.head, m)
                };
                Selection {
                    anchor: if extend { s.anchor } else { head },
                    head,
                }
            })
            .collect();
        let p = self.primary;
        self.sel = sels;
        self.normalize(p);
        self.goal = None;
    }

    /// Moves every caret `rows` visual rows (negative is up), keeping the
    /// column the primary caret started from.
    pub fn move_vertical(&mut self, rows: isize, extend: bool, map: &dyn RowMap) {
        let total = map.rows();
        let (_, pcol) = map.row_col(&self.doc, self.primary().head);
        let goal = *self.goal.get_or_insert(pcol);
        let prim = self.primary;
        let sels: Vec<Selection> = self
            .sel
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (row, col) = map.row_col(&self.doc, s.head);
                let col = if i == prim { goal } else { col };
                let target = row as isize + rows;
                let head = if target < 0 {
                    0
                } else if target as usize >= total {
                    self.doc.len()
                } else {
                    map.offset_at(&self.doc, target as usize, col)
                };
                Selection {
                    anchor: if extend { s.anchor } else { head },
                    head,
                }
            })
            .collect();
        self.sel = sels;
        self.normalize(prim);
        self.goal = Some(goal);
    }

    /// Replaces only the primary selection.
    pub fn set_primary(&mut self, s: Selection) {
        let s = Selection {
            anchor: self.clamp(s.anchor),
            head: self.clamp(s.head),
        };
        self.sel[self.primary] = s;
        self.normalize(self.primary);
        self.goal = None;
    }

    /// Moves the primary head to `offset`, keeping its anchor when `extend`;
    /// other cursors stay.
    pub fn place(&mut self, offset: usize, extend: bool) {
        let o = self.clamp(offset);
        let p = self.sel[self.primary];
        let s = Selection {
            anchor: if extend { p.anchor } else { o },
            head: o,
        };
        self.sel[self.primary] = s;
        self.normalize(self.primary);
        self.goal = None;
    }

    /// Adds a caret at `offset` as a new primary (Alt+click).
    pub fn add_caret(&mut self, offset: usize) {
        let s = Selection::caret(self.clamp(offset));
        self.sel.push(s);
        self.normalize(self.sel.len() - 1);
        self.goal = None;
    }

    /// Selects the word at `offset` (double click), replacing other selections
    /// unless `add`.
    pub fn select_word_at(&mut self, offset: usize, add: bool) {
        let line = self.doc.line_of(offset);
        let start = self.doc.line_start(line);
        let text = self.doc.line(line);
        let r = word_range_at(text, offset.saturating_sub(start).min(text.len()));
        let s = Selection {
            anchor: start + r.start,
            head: start + r.end,
        };
        if add {
            self.sel.push(s);
            self.normalize(self.sel.len() - 1);
        } else {
            self.set_selections(vec![s]);
        }
    }

    /// Selects the whole line at `offset`, including its break (triple click).
    pub fn select_line_at(&mut self, offset: usize) {
        let line = self.doc.line_of(offset);
        let a = self.doc.line_start(line);
        let b = self.doc.line_start(line + 1);
        self.set_selections(vec![Selection { anchor: a, head: b }]);
    }

    /// Adds a caret on the row above or below each existing caret.
    pub fn add_cursors_vertical(&mut self, rows: isize, map: &dyn RowMap) {
        let total = map.rows();
        let mut add = Vec::new();
        for s in &self.sel {
            let (row, col) = map.row_col(&self.doc, s.head);
            let t = row as isize + rows;
            if t >= 0 && (t as usize) < total {
                add.push(Selection::caret(map.offset_at(&self.doc, t as usize, col)));
            }
        }
        if !add.is_empty() {
            self.sel.extend(add);
            self.normalize(self.sel.len() - 1);
        }
    }

    fn needle(&self) -> Option<String> {
        let p = self.primary();
        if p.is_empty() {
            let line = self.doc.line_of(p.head);
            let start = self.doc.line_start(line);
            let text = self.doc.line(line);
            let r = word_range_at(text, p.head.saturating_sub(start).min(text.len()));
            let w = &text[r];
            (!w.is_empty() && w.chars().all(is_word_char)).then(|| w.to_owned())
        } else {
            Some(self.doc.slice(p.range()).to_owned())
        }
    }

    /// Selects the word under an empty caret, or adds the next occurrence of
    /// the selected text as a new selection (Cmd/Ctrl+D). Returns the range
    /// newly selected.
    pub fn select_next_occurrence(&mut self) -> Option<Range<usize>> {
        let p = self.primary();
        if p.is_empty() {
            let line = self.doc.line_of(p.head);
            let start = self.doc.line_start(line);
            let text = self.doc.line(line);
            let r = word_range_at(text, p.head.saturating_sub(start).min(text.len()));
            if r.is_empty() {
                return None;
            }
            let s = Selection {
                anchor: start + r.start,
                head: start + r.end,
            };
            self.sel[self.primary] = s;
            self.normalize(self.primary);
            return Some(s.range());
        }
        let needle = self.needle()?;
        let text = self.doc.text();
        let from = p.range().end;
        let taken = |r: &Range<usize>| self.sel.iter().any(|s| s.range() == *r);
        let found = text[from..]
            .match_indices(&needle)
            .map(|(i, _)| from + i)
            .chain(text[..from].match_indices(&needle).map(|(i, _)| i))
            .map(|i| i..i + needle.len())
            .find(|r| !taken(r))?;
        let s = Selection {
            anchor: found.start,
            head: found.end,
        };
        self.sel.push(s);
        self.normalize(self.sel.len() - 1);
        Some(found)
    }

    /// Selects every occurrence of the selected text or the word under the caret.
    pub fn select_all_occurrences(&mut self) -> usize {
        let Some(needle) = self.needle() else {
            return 0;
        };
        let sels: Vec<Selection> = self
            .doc
            .text()
            .match_indices(&needle)
            .take(10_000)
            .map(|(i, m)| Selection {
                anchor: i,
                head: i + m.len(),
            })
            .collect();
        let n = sels.len();
        if n > 0 {
            self.set_selections(sels);
        }
        n
    }

    // ---- editing --------------------------------------------------------

    /// Applies ascending, disjoint replacements with one rebuild of the text, so
    /// many carets cost one pass instead of one per caret.
    fn replace_batch<'a>(&mut self, edits: impl Iterator<Item = (Range<usize>, &'a str)>) {
        let mut edits = edits.peekable();
        let Some(&(Range { start, .. }, _)) = edits.peek() else {
            return;
        };
        let (mut end, mut text) = (start, String::new());
        for (r, with) in edits {
            text.push_str(self.doc.slice(end..r.start));
            text.push_str(with);
            end = r.end;
        }
        let e = self.doc.replace(start..end, &text);
        self.pending.push(e);
    }

    fn apply(
        &mut self,
        mut edits: Vec<(Range<usize>, String)>,
        after: After,
        // One key at a time, typing or deleting, which joins the undo step before.
        typing: bool,
    ) -> bool {
        if edits.iter().all(|(r, t)| r.is_empty() && t.is_empty()) {
            return false;
        }
        // Offsets of the new selections, computed against the original order.
        let before = self.sel.clone();
        let mut primary_index = self.primary;
        // Carets close together delete overlapping ranges: merge them, keeping
        // one caret for each merged range.
        let mut carets = match after {
            After::Carets(c) => Some(c),
            After::Map => None,
        };
        let mut merged: Vec<(Range<usize>, String)> = Vec::with_capacity(edits.len());
        let mut kept = Vec::new();
        let mut order: Vec<usize> = (0..edits.len()).collect();
        order.sort_by_key(|&i| (edits[i].0.start, edits[i].0.end));
        for i in order {
            let (r, t) = std::mem::take(&mut edits[i]);
            match merged.last_mut() {
                Some((last, text)) if r.start < last.end || r == *last => {
                    last.end = last.end.max(r.end);
                    text.push_str(&t);
                }
                _ => {
                    merged.push((r, t));
                    if let Some(c) = &carets {
                        kept.push(c.get(i).copied().unwrap_or(0));
                    }
                }
            }
            if i == self.primary {
                primary_index = merged.len() - 1;
            }
        }
        let edits = merged;
        if let Some(c) = carets.as_mut() {
            *c = kept;
        }
        let mut shifts = Vec::with_capacity(edits.len());
        let mut acc = 0isize;
        for (r, t) in &edits {
            shifts.push(acc);
            acc += t.len() as isize - r.len() as isize;
        }
        let applied: Vec<Applied> = edits
            .iter()
            .map(|(r, t)| Applied {
                offset: r.start,
                removed: self.doc.slice(r.clone()).to_owned(),
                inserted: t.clone(),
            })
            .collect();
        self.replace_batch(edits.iter().map(|(r, t)| (r.clone(), t.as_str())));
        let new_sel: Vec<Selection> = match carets {
            Some(c) => edits
                .iter()
                .zip(&shifts)
                .zip(&c)
                .map(|(((r, _), sh), k)| Selection::caret((r.start as isize + sh) as usize + k))
                .collect(),
            None => {
                let map = |off: usize, after: bool| -> usize {
                    // Only the edits starting at or before `off` can move it.
                    let mut k = edits.partition_point(|(r, _)| r.start <= off);
                    while k > 0 {
                        k -= 1;
                        let (r, t) = &edits[k];
                        if off > r.start && off < r.end {
                            return (r.start as isize + shifts[k]) as usize + t.len();
                        }
                        if off > r.end || (off == r.end && (after || !r.is_empty())) {
                            let shift = shifts[k] + t.len() as isize - r.len() as isize;
                            return (off as isize + shift) as usize;
                        }
                    }
                    off
                };
                before
                    .iter()
                    .map(|s| {
                        let (lo, hi) = (map(s.range().start, false), map(s.range().end, true));
                        if s.head >= s.anchor {
                            Selection {
                                anchor: lo,
                                head: hi,
                            }
                        } else {
                            Selection {
                                anchor: hi,
                                head: lo,
                            }
                        }
                    })
                    .collect()
            }
        };
        let p = primary_index.min(new_sel.len() - 1);
        self.sel = new_sel;
        self.normalize(p);
        self.goal = None;
        self.redo.clear();
        let merge = typing
            && self.undo.last().is_some_and(|g| {
                let deletes = |edits: &[Applied]| edits.iter().all(|a| a.inserted.is_empty());
                g.typing
                    && g.after == before
                    && g.applied.last().is_some_and(|b| deletes(b)) == deletes(&applied)
                    && !(g.applied.last().and_then(|b| b.first()).is_some_and(|a| {
                        a.inserted
                            .chars()
                            .last()
                            .is_some_and(|c| !c.is_whitespace())
                    }) && applied
                        .iter()
                        .any(|a| a.inserted.chars().any(char::is_whitespace)))
            });
        if merge {
            if let Some(g) = self.undo.last_mut() {
                g.applied.push(applied);
                g.after = self.sel.clone();
            }
        } else {
            self.undo.push(Group {
                applied: vec![applied],
                before,
                after: self.sel.clone(),
                typing,
            });
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.remove(0);
            }
        }
        true
    }

    fn indent_unit(&self) -> String {
        if self.spaces {
            " ".repeat(self.tab)
        } else {
            "\t".into()
        }
    }

    fn line_indent(&self, line: usize) -> &str {
        let t = self.doc.line(line);
        &t[..t.len() - t.trim_start_matches([' ', '\t']).len()]
    }

    /// Types `text` in place of each selection. With as many
    /// lines as carets, line *n* goes to caret *n*. Typing an opening bracket
    /// or quote closes it, surrounds a selection, and typing the closer steps
    /// over it. Returns `false` if nothing changed.
    pub fn insert(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let single = text.chars().nth(1).is_none();
        if let (true, Some(c)) = (single, text.chars().next()) {
            if let Some(done) = self.type_char(c) {
                return done;
            }
        }
        self.insert_literal(text, single && text != "\n")
    }

    /// Paste and composition commits are literal and have their own undo step.
    pub(crate) fn insert_literal(&mut self, text: &str, typing: bool) -> bool {
        let mut lines = text.split('\n');
        let spread =
            self.sel.len() > 1 && lines.clone().take(self.sel.len() + 1).count() == self.sel.len();
        let edits: Vec<_> = self
            .sel
            .iter()
            .map(|s| {
                let t = if spread {
                    lines.next().unwrap_or_default().trim_end_matches('\r')
                } else {
                    text
                };
                (s.range(), t.to_owned())
            })
            .collect();
        let carets = edits.iter().map(|(_, t)| t.len()).collect();
        self.apply(edits, After::Carets(carets), typing)
    }

    /// Bracket/quote handling for one typed character. `None` means ordinary insertion.
    fn type_char(&mut self, c: char) -> Option<bool> {
        let closers = [')', ']', '}', '"', '\'', '`'];
        let doc = &self.doc;
        // Step over a closer already present at every caret.
        if closers.contains(&c)
            && self
                .sel
                .iter()
                .all(|s| s.is_empty() && doc.slice(s.head..doc.len()).starts_with(c))
        {
            let sels = self
                .sel
                .iter()
                .map(|s| Selection::caret(s.head + c.len_utf8()))
                .collect();
            self.set_selections(sels);
            return Some(true);
        }
        let close = pair_of(c)?;
        if self.lang == Lang::Plain
            || self.lang == Lang::Markdown && c != '`' && c != '(' && c != '['
        {
            return None;
        }
        let quote = close == c;
        let ok = self.sel.iter().all(|s| {
            if !s.is_empty() {
                return true;
            }
            let before = doc.slice(0..s.head).chars().next_back();
            let after = doc.slice(s.head..doc.len()).chars().next();
            let next_ok = after.is_none_or(|a| a.is_whitespace() || ")]}>,;:.".contains(a));
            let word_before = before.is_some_and(|b| is_word_char(b) || (quote && b == c));
            next_ok && !(quote && word_before)
        });
        if !ok {
            return None;
        }
        let edits: Vec<_> = self
            .sel
            .iter()
            .map(|s| {
                let inner = self.doc.slice(s.range());
                (s.range(), format!("{c}{inner}{close}"))
            })
            .collect();
        let carets: Vec<usize> = self
            .sel
            .iter()
            .map(|s| {
                if s.is_empty() {
                    c.len_utf8()
                } else {
                    s.range().len() + 2 * c.len_utf8()
                }
            })
            .collect();
        Some(self.apply(edits, After::Carets(carets), false))
    }

    /// Inserts a line break, keeping the indentation and indenting one level after
    /// an opening bracket. A break between `{` and `}` opens an indented line between.
    pub fn newline(&mut self) -> bool {
        let eol = self.doc.eol();
        let unit = self.indent_unit();
        let mut carets = Vec::new();
        let edits: Vec<_> = self
            .sel
            .iter()
            .map(|s| {
                let line = self.doc.line_of(s.range().start);
                let start = self.doc.line_start(line);
                let upto = self.doc.slice(start..s.range().start);
                let indent = self.line_indent(line)[..self.line_indent(line).len().min(upto.len())]
                    .to_owned();
                let prev = upto.trim_end().chars().next_back();
                let next = self.doc.slice(s.range().end..self.doc.len()).chars().next();
                let opens = matches!(prev, Some('{' | '(' | '['))
                    || (prev == Some(':') && matches!(self.lang, Lang::Python | Lang::Yaml));
                let closes = matches!(
                    (prev, next),
                    (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
                );
                if closes {
                    let t = format!("{eol}{indent}{unit}{eol}{indent}");
                    carets.push(eol.len() + indent.len() + unit.len());
                    (s.range(), t)
                } else {
                    let t = format!("{eol}{indent}{}", if opens { unit.as_str() } else { "" });
                    carets.push(t.len());
                    (s.range(), t)
                }
            })
            .collect();
        self.apply(edits, After::Carets(carets), false)
    }

    fn delete_with(&mut self, back: bool, word: bool, to_line_edge: bool) -> bool {
        let spaces = self.spaces;
        let tab = self.tab;
        let edits: Vec<(Range<usize>, String)> = self
            .sel
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    return (s.range(), String::new());
                }
                let h = s.head;
                let doc = &self.doc;
                let line = doc.line_of(h);
                let start = doc.line_start(line);
                let r = if to_line_edge {
                    if back {
                        if h == start {
                            self.step(h, Movement::Left)..h
                        } else {
                            start..h
                        }
                    } else if h == doc.line_range(line).end {
                        h..self.step(h, Movement::Right)
                    } else {
                        h..doc.line_range(line).end
                    }
                } else if back {
                    let before = doc.slice(start..h);
                    let pair = doc
                        .slice(h..doc.len())
                        .chars()
                        .next()
                        .zip(before.chars().next_back());
                    if word {
                        self.step(h, Movement::WordLeft)..h
                    } else if spaces
                        && !before.is_empty()
                        && before.bytes().all(|b| b == b' ')
                        && before.len() % tab == 0
                    {
                        h - tab..h
                    } else if pair.is_some_and(|(n, p)| pair_of(p) == Some(n)) {
                        h - 1..h + 1
                    } else if before.is_empty() {
                        self.step(h, Movement::Left)..h
                    } else {
                        start + backspace(before, before.len())..h
                    }
                } else if word {
                    h..self.step(h, Movement::WordRight)
                } else {
                    h..self.step(h, Movement::Right)
                };
                let r = if r.end > doc.len() {
                    r.start..doc.len()
                } else {
                    r
                };
                (r, String::new())
            })
            .collect();
        let n = edits.len();
        let letter = !word && !to_line_edge && self.sel.iter().all(Selection::is_empty);
        self.apply(edits, After::Carets(vec![0; n]), letter)
    }

    /// Deletes the selection, or the character before each caret.
    pub fn backspace(&mut self) -> bool {
        self.delete_with(true, false, false)
    }
    /// Deletes the selection, or the character after each caret.
    pub fn delete_forward(&mut self) -> bool {
        self.delete_with(false, false, false)
    }
    /// Deletes the selection, or back to the previous word start.
    pub fn delete_word_backward(&mut self) -> bool {
        self.delete_with(true, true, false)
    }
    /// Deletes the selection, or forward to the next word end.
    pub fn delete_word_forward(&mut self) -> bool {
        self.delete_with(false, true, false)
    }
    /// Deletes the selection, or back to the start of the line.
    pub fn delete_to_line_start(&mut self) -> bool {
        self.delete_with(true, false, true)
    }
    /// Deletes the selection, or forward to the end of the line.
    pub fn delete_to_line_end(&mut self) -> bool {
        self.delete_with(false, false, true)
    }

    fn touched_lines(&self) -> Vec<usize> {
        let mut lines = Vec::new();
        for s in &self.sel {
            let r = s.range();
            let a = self.doc.line_of(r.start);
            let mut b = self.doc.line_of(r.end);
            if b > a && r.end == self.doc.line_start(b) {
                b -= 1;
            }
            for l in a..=b {
                if lines.last() != Some(&l) {
                    lines.push(l);
                }
            }
        }
        lines
    }

    /// Tab key: indents every selected line, or inserts one indent unit at each caret.
    pub fn indent(&mut self) -> bool {
        let multi = self.sel.iter().any(|s| {
            !s.is_empty()
                && self.doc.line_of(s.range().start)
                    != self
                        .doc
                        .line_of(s.range().end.saturating_sub(1).max(s.range().start))
        });
        if !multi {
            let spaces = self.spaces;
            let tab = self.tab;
            let edits: Vec<_> = self
                .sel
                .iter()
                .map(|s| {
                    let line = self.doc.line_of(s.range().start);
                    let col = self
                        .doc
                        .slice(self.doc.line_start(line)..s.range().start)
                        .chars()
                        .count();
                    let t = if spaces {
                        " ".repeat(tab - col % tab)
                    } else {
                        "\t".into()
                    };
                    (s.range(), t)
                })
                .collect();
            let carets = edits.iter().map(|(_, t)| t.len()).collect();
            return self.apply(edits, After::Carets(carets), false);
        }
        let unit = self.indent_unit();
        let edits = self
            .touched_lines()
            .into_iter()
            .filter(|&l| !self.doc.line(l).is_empty())
            .map(|l| {
                let s = self.doc.line_start(l);
                (s..s, unit.clone())
            })
            .collect();
        self.apply(edits, After::Map, false)
    }

    /// Shift+Tab: removes one indent level from every selected line.
    pub fn outdent(&mut self) -> bool {
        let tab = self.tab;
        let edits: Vec<_> = self
            .touched_lines()
            .into_iter()
            .filter_map(|l| {
                let s = self.doc.line_start(l);
                let t = self.doc.line(l);
                let n = if t.starts_with('\t') {
                    1
                } else {
                    t.bytes().take(tab).take_while(|&b| b == b' ').count()
                };
                (n > 0).then(|| (s..s + n, String::new()))
            })
            .collect();
        self.apply(edits, After::Map, false)
    }

    /// Comments or uncomments the selected lines with the language's line comment.
    /// Returns `false` for languages without one.
    pub fn toggle_comment(&mut self) -> bool {
        let Some(prefix) = self.lang.line_comment() else {
            return false;
        };
        let lines: Vec<usize> = self
            .touched_lines()
            .into_iter()
            .filter(|&l| !self.doc.line(l).trim().is_empty())
            .collect();
        if lines.is_empty() {
            return false;
        }
        // Recognising a comment skips any whitespace; new comments line up on
        // the common run of spaces and tabs, which every line has.
        let blank = |line: &str| line.len() - line.trim_start().len();
        let all = lines
            .iter()
            .all(|&l| self.doc.line(l).trim_start().starts_with(prefix));
        let col = lines
            .iter()
            .map(|&l| self.line_indent(l).len())
            .min()
            .unwrap_or(0);
        let edits = lines
            .into_iter()
            .map(|l| {
                let s = self.doc.line_start(l);
                if all {
                    let indent = blank(self.doc.line(l));
                    let after = &self.doc.line(l)[indent + prefix.len()..];
                    let n = prefix.len() + usize::from(after.starts_with(' '));
                    (s + indent..s + indent + n, String::new())
                } else {
                    (s + col..s + col, format!("{prefix} "))
                }
            })
            .collect();
        self.apply(edits, After::Map, false)
    }

    // ---- clipboard ------------------------------------------------------

    /// Text to copy: the selections in order joined by line breaks, or the
    /// whole current line when nothing is selected.
    #[must_use]
    pub fn copy_text(&self) -> Option<String> {
        if self.sel.iter().all(Selection::is_empty) {
            let l = self.doc.line_of(self.primary().head);
            let r = self.doc.line_start(l)..self.doc.line_start(l + 1);
            let mut t = self.doc.slice(r).to_owned();
            if !t.ends_with('\n') {
                t.push('\n');
            }
            return Some(t);
        }
        let parts: Vec<&str> = self
            .sel
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| self.doc.slice(s.range()))
            .collect();
        Some(parts.join("\n"))
    }

    /// Removes what [`Self::copy_text`] returns (the line when nothing is selected).
    pub fn cut_text(&mut self) -> Option<String> {
        let text = self.copy_text()?;
        self.remove_copied_text();
        Some(text)
    }

    /// The widget calls this only after the clipboard accepts the copy.
    pub(crate) fn remove_copied_text(&mut self) {
        if self.sel.iter().all(Selection::is_empty) {
            let l = self.doc.line_of(self.primary().head);
            let a = self.doc.line_start(l);
            let mut b = self.doc.line_start(l + 1);
            let mut a2 = a;
            if b == a && l > 0 {
                a2 = self.doc.line_range(l - 1).end;
                b = self.doc.len();
            }
            self.apply(vec![(a2..b, String::new())], After::Carets(vec![0]), false);
        } else {
            // Empty carets contributed nothing to the clipboard.
            self.insert_literal("", false);
        }
    }

    // ---- history --------------------------------------------------------

    /// `true` when there is something to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// `true` when there is something to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undoes the last edit group, restoring the selections it started from.
    pub fn undo(&mut self) -> bool {
        let Some(g) = self.undo.pop() else {
            return false;
        };
        for batch in g.applied.iter().rev() {
            // Offsets are from before the batch; shift them past earlier edits.
            let mut shift = 0isize;
            self.replace_batch(batch.iter().map(|a| {
                let at = (a.offset as isize + shift) as usize;
                shift += a.inserted.len() as isize - a.removed.len() as isize;
                (at..at + a.inserted.len(), a.removed.as_str())
            }));
        }
        self.sel = g.before.clone();
        self.primary = self.sel.len() - 1;
        self.goal = None;
        self.redo.push(g);
        true
    }

    /// Redoes the last undone edit group.
    pub fn redo(&mut self) -> bool {
        let Some(g) = self.redo.pop() else {
            return false;
        };
        for batch in &g.applied {
            self.replace_batch(
                batch
                    .iter()
                    .map(|a| (a.offset..a.offset + a.removed.len(), a.inserted.as_str())),
            );
        }
        self.sel = g.after.clone();
        self.primary = self.sel.len() - 1;
        self.goal = None;
        self.undo.push(g);
        true
    }

    /// Replaces each range with `with`, as one undoable edit. Ranges must be ordered and disjoint.
    pub fn replace_ranges(&mut self, ranges: &[Range<usize>], with: &str) -> bool {
        let edits: Vec<_> = ranges
            .iter()
            .map(|r| (r.clone(), with.to_owned()))
            .collect();
        let carets = edits.iter().map(|(_, t)| t.len()).collect();
        self.apply(edits, After::Carets(carets), false)
    }
}
