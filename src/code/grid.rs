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

fn advance(col: usize, c: char, tab: usize) -> usize {
    if c == '\t' {
        col + tab - col % tab
    } else {
        col + char_cols(c)
    }
}

/// Width of `line` in cells.
#[must_use]
pub fn line_cols(line: &str, tab: usize) -> usize {
    if line.is_ascii() && !line.contains('\t') {
        return line.len();
    }
    line.chars().fold(0, |col, c| advance(col, c, tab))
}

/// Cell column of byte offset `byte` within `line`.
#[must_use]
pub fn col_of_byte(line: &str, byte: usize, tab: usize) -> usize {
    line[..byte.min(line.len())]
        .chars()
        .fold(0, |col, c| advance(col, c, tab))
}

/// Byte offset of the character edge nearest cell position `col` (fractional).
#[must_use]
pub fn byte_at_col(line: &str, col: f32, tab: usize) -> usize {
    let mut at = 0usize;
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
    let mut breaks = Vec::new();
    let (mut col, mut row_start_col, mut row_start) = (0usize, 0usize, 0usize);
    let mut soft: Option<(usize, usize)> = None;
    for (i, c) in line.char_indices() {
        let next = advance(col, c, tab);
        if next - row_start_col > cols && i > row_start {
            let (at, at_col) = soft.filter(|&(b, _)| b > row_start).unwrap_or((i, col));
            breaks.push(at);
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
    counts: Vec<u32>,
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
            counts: Vec::new(),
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

    fn count(&self, doc: &Document, line: usize) -> u32 {
        let Some(cols) = self.cols else { return 1 };
        let s = doc.line(line);
        if s.len() <= cols && s.is_ascii() && !s.contains('\t') {
            return 1;
        }
        wrap_breaks(s, cols, self.tab).len() as u32 + 1
    }

    fn reprefix(&mut self, from: usize) {
        self.prefix.resize(self.counts.len() + 1, 0);
        for i in from..self.counts.len() {
            self.prefix[i + 1] = self.prefix[i] + self.counts[i] as usize;
        }
    }

    /// Recomputes everything for a new width (`None` disables wrapping).
    pub fn rebuild(&mut self, doc: &Document, cols: Option<usize>) {
        self.cols = cols.map(|c| c.max(2));
        self.lines = doc.line_count();
        if self.cols.is_none() {
            self.counts.clear();
            self.prefix.clear();
            return;
        }
        self.counts = (0..self.lines).map(|l| self.count(doc, l)).collect();
        self.prefix = vec![0];
        self.reprefix(0);
    }

    /// Updates after `doc` changed as described by `edit`.
    pub fn apply_edit(&mut self, doc: &Document, edit: Edited) {
        self.lines = doc.line_count();
        if self.cols.is_none() {
            return;
        }
        let new: Vec<u32> = (edit.first_line..edit.first_line + edit.new_lines)
            .map(|l| self.count(doc, l))
            .collect();
        let end = (edit.first_line + edit.old_lines).min(self.counts.len());
        self.counts.splice(edit.first_line..end, new);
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
            self.counts.get(line).map_or(1, |&c| c as usize)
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
        let Some(cols) = self.cols else {
            return 0..s.len();
        };
        if self.rows_in(line) == 1 {
            return 0..s.len();
        }
        let b = wrap_breaks(s, cols, self.tab);
        let start = if sub == 0 {
            0
        } else {
            b.get(sub - 1).copied().unwrap_or(s.len())
        };
        let end = b.get(sub).copied().unwrap_or(s.len());
        start..end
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
        let mut sub = 0;
        let mut row_start = 0;
        if let Some(cols) = self.cols {
            for (n, b) in wrap_breaks(s, cols, self.tab).into_iter().enumerate() {
                if b <= at {
                    sub = n + 1;
                    row_start = b;
                }
            }
        }
        let base = col_of_byte(s, row_start, self.tab);
        (
            self.first_row(line) + sub,
            col_of_byte(s, at, self.tab) - base,
        )
    }

    fn offset_at(&self, doc: &Document, row: usize, col: usize) -> usize {
        let (line, sub) = self.line_at_row(row);
        let s = doc.line(line);
        let span = self.row_span(doc, line, sub);
        let base = col_of_byte(s, span.start, self.tab);
        let mut at = byte_at_col(s, (base + col) as f32, self.tab).clamp(span.start, span.end);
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
