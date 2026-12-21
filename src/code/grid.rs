//! Monospace cell geometry: column widths, tab stops and soft wrapping.

use super::document::{Document, Edited};
use super::model::RowMap;

/// Terminal-style cell width of a character: 0 for combining marks and
/// joiners, 2 for East Asian wide and emoji, else 1.
#[must_use]
pub fn char_cols(c: char) -> usize {
    let u = c as u32;
    match u {
        0x0300..=0x036F | 0x200B..=0x200F | 0xFE00..=0xFE0F | 0x20D0..=0x20FF => 0,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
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

/// Byte offset of the character edge nearest cell position `col` (fractional).
#[must_use]
pub fn byte_at_col(line: &str, col: f32, tab: usize) -> usize {
    byte_at_col_from(line, 0, col, tab)
}

/// [`byte_at_col`] for text that starts at cell `start`; `col` counts from the
/// line's first cell, as `start` does.
pub(crate) fn byte_at_col_from(line: &str, start: usize, col: f32, tab: usize) -> usize {
    let mut at = start;
    for (i, c) in line.char_indices() {
        let next = advance(at, c, tab);
        if col < next as f32 {
            let half = at as f32 + (next - at) as f32 * 0.5;
            return if col < half { i } else { i + c.len_utf8() };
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
    for (i, c) in line.char_indices() {
        let next = advance(col, c, tab);
        if next - row_start_col > cols && i > row_start {
            let (at, at_col) = soft.filter(|&(b, _)| b > row_start).unwrap_or((i, col));
            breaks.push((at, at_col));
            row_start = at;
            row_start_col = at_col;
            soft = None;
        }
        col = next;
        if c == ' ' || c == '-' {
            soft = Some((i + c.len_utf8(), col));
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
        self.prefix.resize(self.breaks.len() + 1, 0);
        for i in from..self.breaks.len() {
            self.prefix[i + 1] = self.prefix[i] + self.breaks[i].len() + 1;
        }
    }

    /// Recomputes everything for a new width (`None` disables wrapping).
    pub fn rebuild(&mut self, doc: &Document, cols: Option<usize>) {
        self.cols = cols.map(|c| c.max(2));
        self.lines = doc.line_count();
        if self.cols.is_none() {
            self.breaks.clear();
            self.prefix.clear();
            return;
        }
        self.breaks = (0..self.lines).map(|l| self.starts_of(doc, l)).collect();
        self.prefix = vec![0];
        self.reprefix(0);
    }

    /// Updates after `doc` changed as described by `edit`.
    pub fn apply_edit(&mut self, doc: &Document, edit: Edited) {
        self.lines = doc.line_count();
        if self.cols.is_none() {
            return;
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
        if self.cols.is_some() {
            self.prefix.last().copied().unwrap_or(0)
        } else {
            self.lines
        }
    }

    /// First visual row of `line`.
    #[must_use]
    pub fn first_row(&self, line: usize) -> usize {
        if self.cols.is_some() {
            self.prefix
                .get(line)
                .copied()
                .unwrap_or_else(|| self.total_rows())
        } else {
            line
        }
    }

    /// Visual rows `line` occupies.
    #[must_use]
    pub fn rows_in(&self, line: usize) -> usize {
        if self.cols.is_some() {
            self.breaks.get(line).map_or(1, |b| b.len() + 1)
        } else {
            1
        }
    }

    /// `(line, sub-row)` shown at visual `row`.
    #[must_use]
    pub fn line_at_row(&self, row: usize) -> (usize, usize) {
        if self.cols.is_some() {
            let line = (self.prefix.partition_point(|&p| p <= row).max(1) - 1)
                .min(self.lines.saturating_sub(1));
            (line, row - self.prefix[line])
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
        let s = doc.line(line);
        let span = self.row_span(doc, line, sub);
        let base = self.row_start_col(line, sub);
        let row_text = &s[span.clone()];
        let mut at = span.start + byte_at_col_from(row_text, base, (base + col) as f32, self.tab);
        // A wrapped row's end is the next row's start; stay on this row.
        if sub + 1 < self.rows_in(line) && at == span.end {
            at = s[..at]
                .char_indices()
                .next_back()
                .map_or(span.start, |(i, _)| i)
                .max(span.start);
        }
        doc.line_start(line) + at
    }
}
