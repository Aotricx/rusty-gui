//! Monospace cell geometry: column widths, tab stops and soft wrapping.

use super::document::{Document, Edited};
use super::model::RowMap;
use crate::terminal::width::char_width;
use crate::text::{prev_grapheme, segmentation::grapheme_cluster_end};
use std::ops::Range;

/// Terminal-style cell width of a character: 0 for combining marks and
/// joiners, 2 for East Asian wide and emoji, else 1. The same table as the terminal's.
#[must_use]
pub fn char_cols(c: char) -> usize {
    char_width(c)
}

/// The cell after `c` when it starts at cell `col`.
pub(crate) fn advance(col: usize, c: char, tab: usize) -> usize {
    if c == '\t' {
        col + tab - col % tab
    } else {
        col + char_cols(c)
    }
}

/// The cell reached after laying out `text` from cell `start`.
pub(crate) fn cols_after(text: &str, start: usize, tab: usize) -> usize {
    text.chars().fold(start, |col, c| advance(col, c, tab))
}

/// Width of `line` in cells.
#[must_use]
pub fn line_cols(line: &str, tab: usize) -> usize {
    if line.is_ascii() && !line.contains('\t') {
        return line.len();
    }
    cols_after(line, 0, tab)
}

/// Cell column of byte offset `byte` within `line`.
#[must_use]
pub fn col_of_byte(line: &str, byte: usize, tab: usize) -> usize {
    cols_after(&line[..byte.min(line.len())], 0, tab)
}

/// Byte range and ending cell of each whole grapheme, in one forward pass.
fn cells(
    line: &str,
    mut col: usize,
    tab: usize,
) -> impl Iterator<Item = (std::ops::Range<usize>, usize)> + '_ {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start == line.len() {
            return None;
        }
        let end = grapheme_cluster_end(line, start);
        let range = start..end;
        col = cols_after(&line[range.clone()], col, tab);
        start = end;
        Some((range, col))
    })
}

/// Byte offset of the character edge nearest cell position `col` (fractional).
#[must_use]
pub fn byte_at_col(line: &str, col: f32, tab: usize) -> usize {
    byte_at_col_from(line, 0, col, tab)
}

/// [`byte_at_col`] for text that starts at cell `start`; `col` counts from the
/// line's first cell, as `start` does.
pub(crate) fn byte_at_col_from(line: &str, start: usize, col: f32, tab: usize) -> usize {
    let mut at = start;
    for (range, next) in cells(line, start, tab) {
        if col < next as f32 {
            let half = at as f32 + (next - at) as f32 * 0.5;
            return if col < half { range.start } else { range.end };
        }
        at = next;
    }
    line.len()
}

/// `text` with tabs replaced by spaces, given that it starts at cell `start`.
#[must_use]
pub fn expand_tabs(text: &str, start: usize, tab: usize) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut col = start;
    for c in text.chars() {
        if c == '\t' {
            let n = tab - col % tab;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += char_cols(c);
        }
    }
    out
}

/// Byte offsets within `line` where each continuation row starts when wrapped to
/// `cols` cells. Breaks fall after the last space or `-` that fits, else mid-word.
#[must_use]
pub fn wrap_breaks(line: &str, cols: usize, tab: usize) -> Vec<usize> {
    row_starts(line, cols, tab)
        .into_iter()
        .map(|(byte, _)| byte)
        .collect()
}

/// [`wrap_breaks`] with the cell each continuation row starts at, so painting a
/// row never has to walk the line before it.
pub(crate) fn row_starts(line: &str, cols: usize, tab: usize) -> Vec<(usize, usize)> {
    let mut breaks = Vec::new();
    let (mut col, mut row_start_col, mut row_start) = (0usize, 0usize, 0usize);
    let mut soft: Option<(usize, usize)> = None;
    // A break inside the indent would leave a row with nothing on it.
    let indent = line.len() - line.trim_start().len();
    for (range, next) in cells(line, 0, tab) {
        let i = range.start;
        if next - row_start_col > cols && i > row_start {
            let (at, at_col) = soft.filter(|&(b, _)| b > row_start).unwrap_or((i, col));
            breaks.push((at, at_col));
            row_start = at;
            row_start_col = at_col;
            soft = None;
        }
        col = next;
        if i >= indent && matches!(line.as_bytes()[i], b' ' | b'-') {
            soft = Some((range.end, col));
        }
    }
    breaks
}

/// Visual-row index of a document: how many rows each line wraps to at a given
/// width. Without a width every line is one row and no tables are kept.
#[derive(Clone, Debug)]
pub struct WrapMap {
    cols: Option<usize>,
    tab: usize,
    /// Per line, the byte and cell each continuation row starts at.
    breaks: Vec<Vec<(usize, usize)>>,
    prefix: Vec<usize>,
    lines: usize,
    /// Lines a fold hides, in order and apart from each other.
    hidden: Vec<Range<usize>>,
}

impl WrapMap {
    /// Creates an unwrapped map with `tab`-cell tab stops.
    #[must_use]
    pub fn new(tab: usize) -> Self {
        Self {
            cols: None,
            tab: tab.max(1),
            breaks: Vec::new(),
            prefix: Vec::new(),
            lines: 1,
            hidden: Vec::new(),
        }
    }

    /// Whether rows are looked up. Without wrapping and folds, every line is its own row.
    fn counted(&self) -> bool {
        self.cols.is_some() || !self.hidden.is_empty()
    }

    /// Hides these lines, given in order and apart from each other, until the next call.
    pub fn hide(&mut self, lines: Vec<Range<usize>>) {
        if self.hidden != lines {
            self.hidden = lines;
            self.reprefix(0);
        }
    }

    /// The lines that hide `line`, if any do.
    #[must_use]
    pub fn hidden_at(&self, line: usize) -> Option<Range<usize>> {
        let next = self.hidden.partition_point(|r| r.end <= line);
        self.hidden.get(next).filter(|r| r.contains(&line)).cloned()
    }

    /// `offset`, or the end of the line shown above the fold that hides it.
    pub(crate) fn shown(&self, doc: &Document, offset: usize) -> usize {
        match self.hidden_at(doc.line_of(offset)) {
            Some(lines) => doc.line_range(lines.start.saturating_sub(1)).end,
            None => offset,
        }
    }

    /// Tab stop width in cells.
    #[must_use]
    pub fn tab(&self) -> usize {
        self.tab
    }

    /// Wrap width in cells, or `None` for no wrapping.
    #[must_use]
    pub fn cols(&self) -> Option<usize> {
        self.cols
    }

    fn starts_of(&self, doc: &Document, line: usize) -> Vec<(usize, usize)> {
        let Some(cols) = self.cols else {
            return Vec::new();
        };
        let s = doc.line(line);
        if s.len() <= cols && s.is_ascii() && !s.contains('\t') {
            return Vec::new();
        }
        row_starts(s, cols, self.tab)
    }

    fn reprefix(&mut self, from: usize) {
        if !self.counted() {
            self.prefix.clear();
            return;
        }
        // Rows counted before there were folds or a width are not there to go on from.
        let from = if self.prefix.len() > from { from } else { 0 };
        self.prefix.resize(self.lines + 1, 0);
        for i in from..self.lines {
            self.prefix[i + 1] = self.prefix[i] + self.rows_in(i);
        }
    }

    /// Recomputes everything for a new width (`None` disables wrapping).
    pub fn rebuild(&mut self, doc: &Document, cols: Option<usize>) {
        self.cols = cols.map(|c| c.max(2));
        self.lines = doc.line_count();
        self.breaks = match self.cols {
            Some(_) => (0..self.lines).map(|l| self.starts_of(doc, l)).collect(),
            None => Vec::new(),
        };
        self.prefix.clear();
        self.reprefix(0);
    }

    /// Updates after `doc` changed as described by `edit`.
    pub fn apply_edit(&mut self, doc: &Document, edit: Edited) {
        self.lines = doc.line_count();
        if self.cols.is_none() {
            return self.reprefix(edit.first_line);
        }
        let new: Vec<_> = (edit.first_line..edit.first_line + edit.new_lines)
            .map(|l| self.starts_of(doc, l))
            .collect();
        let end = (edit.first_line + edit.old_lines).min(self.breaks.len());
        self.breaks.splice(edit.first_line..end, new);
        self.reprefix(edit.first_line);
    }

    /// Total visual rows.
    #[must_use]
    pub fn total_rows(&self) -> usize {
        if self.counted() {
            self.prefix.last().copied().unwrap_or(0)
        } else {
            self.lines
        }
    }

    /// First visual row of `line`.
    #[must_use]
    pub fn first_row(&self, line: usize) -> usize {
        if self.counted() {
            self.prefix
                .get(line)
                .copied()
                .unwrap_or_else(|| self.total_rows())
        } else {
            line
        }
    }

    /// Visual rows `line` occupies, none where a fold hides it.
    #[must_use]
    pub fn rows_in(&self, line: usize) -> usize {
        if self.hidden_at(line).is_some() {
            0
        } else if self.cols.is_some() {
            self.breaks.get(line).map_or(1, |b| b.len() + 1)
        } else {
            1
        }
    }

    /// `(line, sub-row)` shown at visual `row`.
    #[must_use]
    pub fn line_at_row(&self, row: usize) -> (usize, usize) {
        if self.counted() {
            let line = (self.prefix.partition_point(|&p| p <= row).max(1) - 1)
                .min(self.lines.saturating_sub(1));
            (line, row.saturating_sub(self.prefix[line]))
        } else {
            (row.min(self.lines.saturating_sub(1)), 0)
        }
    }

    /// Byte range within `line` shown on its `sub`-th visual row.
    #[must_use]
    pub fn row_span(&self, doc: &Document, line: usize, sub: usize) -> std::ops::Range<usize> {
        let s = doc.line(line);
        let breaks = match self.cols.and(self.breaks.get(line)) {
            Some(b) if !b.is_empty() => b,
            _ => return 0..s.len(),
        };
        // A map that has not seen the latest edit still returns whole characters.
        let snap = |at: usize| {
            let mut at = at.min(s.len());
            while !s.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let edge = |n: usize| breaks.get(n).map_or(s.len(), |&(byte, _)| snap(byte));
        let start = if sub == 0 { 0 } else { edge(sub - 1) };
        start..edge(sub).max(start)
    }

    /// The cell, counted from the line's first, where its `sub`-th row starts.
    pub(crate) fn row_start_col(&self, line: usize, sub: usize) -> usize {
        sub.checked_sub(1)
            .and_then(|n| self.breaks.get(line)?.get(n))
            .map_or(0, |&(_, col)| col)
    }
}

impl RowMap for WrapMap {
    fn rows(&self) -> usize {
        self.total_rows()
    }

    fn row_col(&self, doc: &Document, offset: usize) -> (usize, usize) {
        let offset = self.shown(doc, offset);
        let line = doc.line_of(offset);
        let start = doc.line_start(line);
        let s = doc.line(line);
        let at = (offset - start).min(s.len());
        let sub = self
            .cols
            .and(self.breaks.get(line))
            .map_or(0, |b| b.partition_point(|&(byte, _)| byte <= at));
        let from = self.row_span(doc, line, sub).start.min(at);
        let base = self.row_start_col(line, sub);
        (
            self.first_row(line) + sub,
            cols_after(&s[from..at], base, self.tab) - base,
        )
    }

    fn offset_at(&self, doc: &Document, row: usize, col: usize) -> usize {
        let (line, sub) = self.line_at_row(row);
        self.hit(doc, line, sub, col as f32)
    }
}

impl WrapMap {
    /// Shared by pointer hits and vertical caret movement.
    pub(crate) fn hit(&self, doc: &Document, line: usize, sub: usize, col: f32) -> usize {
        let span = self.row_span(doc, line, sub);
        let base = self.row_start_col(line, sub);
        let text = &doc.line(line)[span.clone()];
        let mut at = byte_at_col_from(text, base, base as f32 + col, self.tab);
        // A wrapped row's end is the next row's start. Stay on this row.
        if sub + 1 < self.rows_in(line) && at == text.len() {
            at = prev_grapheme(text, at);
        }
        doc.line_start(line) + span.start + at
    }
}
