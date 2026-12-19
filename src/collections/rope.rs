//! A chunked UTF-8 [`Rope`] on top of [`SumTree`].
//!
//! Text is stored as `Arc<str>` chunks of at most [`DEFAULT_MAX_CHUNK`] bytes,
//! always split on `char` boundaries. Each chunk's [`TextSummary`] carries
//! bytes, chars, UTF-16 code units, `\n` count and the byte length of the last
//! line, so offset ↔ (row, column) ↔ char ↔ UTF-16 conversions are `O(log n)`
//! plus one scan of a single chunk. Cloning is `O(1)` (structural sharing), and
//! `insert` / `remove` / `replace` touch `O(log n)` nodes plus the chunks at the
//! edit edges.
//!
//! Rows are delimited by `\n` only; a `\r` before it is ordinary text that is
//! counted in the line's column length (so CRLF text round-trips unchanged).
//! Columns are **byte** offsets within the line. Any offset that falls inside a
//! multi-byte character is rounded **down** to the character start
//! ([`Rope::clip_offset`]), so no operation can split a `char`.
//!
//! `TextBuffer` (in `crate::text`) stores its text in a `Rope`; undo history
//! could also keep `Rope` snapshots because clones are `O(1)`.
//!
//! Edits merge undersized neighbouring chunks, so the chunk count stays
//! `O(len / chunk)`, and [`Rope::slice`] shares whole chunks with the source.
use super::sum_tree::{Bias, Cursor, Dimension, Item, SumTree, Summary};
use std::{fmt, ops::Range, sync::Arc};

/// Default maximum chunk size in bytes.
pub const DEFAULT_MAX_CHUNK: usize = 512;

/// Aggregate measurements of a run of text.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd)]
pub struct TextSummary {
    /// UTF-8 bytes.
    pub bytes: usize,
    /// Unicode scalar values.
    pub chars: usize,
    /// UTF-16 code units.
    pub utf16: usize,
    /// Number of `\n` characters.
    pub lines: usize,
    /// Bytes after the last `\n` (the whole length when there is none).
    pub last_line_len: usize,
}

impl TextSummary {
    /// Measures a string.
    pub fn of(text: &str) -> Self {
        let (mut chars, mut utf16) = (0, 0);
        for c in text.chars() {
            chars += 1;
            utf16 += c.len_utf16();
        }
        let lines = text.bytes().filter(|&b| b == b'\n').count();
        let last_line_len = text.rfind('\n').map_or(text.len(), |i| text.len() - i - 1);
        Self {
            bytes: text.len(),
            chars,
            utf16,
            lines,
            last_line_len,
        }
    }
}
impl Summary for TextSummary {
    fn add_summary(&mut self, other: &Self) {
        self.last_line_len = if other.lines > 0 {
            other.last_line_len
        } else {
            self.last_line_len + other.last_line_len
        };
        self.bytes += other.bytes;
        self.chars += other.chars;
        self.utf16 += other.utf16;
        self.lines += other.lines;
    }
}

macro_rules! text_dimension {
    ($(#[$doc:meta])* $name:ident, $field:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub usize);
        impl Dimension<TextSummary> for $name {
            fn add_summary(&mut self, summary: &TextSummary) {
                self.0 += summary.$field;
            }
        }
    };
}
text_dimension! {
    /// Position as a UTF-8 byte offset.
    ByteOffset, bytes
}
text_dimension! {
    /// Position as a count of Unicode scalar values.
    CharOffset, chars
}
text_dimension! {
    /// Position as a count of UTF-16 code units.
    Utf16Offset, utf16
}
text_dimension! {
    /// Position as a count of newline characters (zero-based row).
    LineIndex, lines
}

/// A zero-based row and byte column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextPoint {
    /// Zero-based row (count of `\n` before the position).
    pub row: usize,
    /// Byte offset within the row.
    pub col: usize,
}
impl TextPoint {
    /// Creates a point.
    pub const fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }
}

#[derive(Clone)]
struct Chunk(Arc<str>);
impl Item for Chunk {
    type Summary = TextSummary;
    fn summary(&self) -> TextSummary {
        TextSummary::of(&self.0)
    }
}

fn split_text(mut text: &str, max: usize) -> Vec<Chunk> {
    let mut out = Vec::new();
    while !text.is_empty() {
        let mut cut = text.len().min(max);
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        out.push(Chunk(Arc::from(&text[..cut])));
        text = &text[cut..];
    }
    out
}

/// A persistent chunked text sequence. See the [module docs](self).
#[derive(Clone)]
pub struct Rope {
    tree: SumTree<Chunk>,
    max_chunk: usize,
}

impl Default for Rope {
    fn default() -> Self {
        Self::new()
    }
}
impl fmt::Debug for Rope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rope({:?})", self.to_string())
    }
}
impl fmt::Display for Rope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.chunks().try_for_each(|c| f.write_str(c))
    }
}
impl From<&str> for Rope {
    fn from(text: &str) -> Self {
        Self::with_max_chunk(text, DEFAULT_MAX_CHUNK)
    }
}
impl PartialEq for Rope {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        // Compare chunk-wise without materializing either side.
        let mut theirs = other.chunks();
        let mut pending: &str = "";
        for mine in self.chunks() {
            let mut mine = mine;
            while !mine.is_empty() {
                if pending.is_empty() {
                    pending = theirs.next().unwrap_or("");
                    if pending.is_empty() {
                        return false;
                    }
                }
                let n = mine.len().min(pending.len());
                if mine.as_bytes()[..n] != pending.as_bytes()[..n] {
                    return false;
                }
                mine = &mine[n..];
                pending = &pending[n..];
            }
        }
        true
    }
}

impl Rope {
    /// An empty rope.
    pub fn new() -> Self {
        Self::with_max_chunk("", DEFAULT_MAX_CHUNK)
    }
    /// Builds a rope whose chunks hold at most `max_chunk` bytes (minimum 4 so
    /// any `char` fits). Small values are useful to exercise chunk boundaries.
    pub fn with_max_chunk(text: &str, max_chunk: usize) -> Self {
        let max_chunk = max_chunk.max(4);
        Self {
            tree: SumTree::from_items(split_text(text, max_chunk)),
            max_chunk,
        }
    }
    /// Aggregate measurements of the whole text.
    pub fn summary(&self) -> TextSummary {
        self.tree.summary()
    }
    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.summary().bytes
    }
    /// `true` when there is no text.
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }
    /// Length in Unicode scalar values.
    pub fn len_chars(&self) -> usize {
        self.summary().chars
    }
    /// Length in UTF-16 code units.
    pub fn len_utf16(&self) -> usize {
        self.summary().utf16
    }
    /// Number of lines (`\n` count + 1; an empty rope has one empty line).
    pub fn line_count(&self) -> usize {
        self.summary().lines + 1
    }
    /// Number of chunks (diagnostics / tests).
    pub fn chunk_count(&self) -> usize {
        self.tree.iter().count()
    }
    /// Iterates the underlying chunks in order.
    pub fn chunks(&self) -> impl Iterator<Item = &str> + '_ {
        self.tree.iter().map(|c| &*c.0)
    }
    /// Iterates the pieces of text covering `range` (rounded down to char boundaries).
    pub fn chunks_in_range(&self, range: Range<usize>) -> Chunks<'_> {
        let start = self.clip_offset(range.start);
        let end = self.clip_offset(range.end).max(start);
        let mut cursor = self.tree.cursor();
        let mut skip = 0;
        if cursor.seek(&ByteOffset(start), Bias::Right) {
            skip = start - cursor.start::<ByteOffset>().0;
        }
        Chunks {
            cursor,
            skip,
            remaining: end - start,
        }
    }
    /// Iterates characters.
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.chunks().flat_map(str::chars)
    }
    /// Copies `range` into a `String` (rounded down to char boundaries).
    pub fn text_in_range(&self, range: Range<usize>) -> String {
        self.chunks_in_range(range).collect()
    }
    /// Splits the chunk tree at `offset` (a char boundary within `0..=len`),
    /// cutting the straddling chunk in two. `O(log n)`.
    fn split_tree(&self, offset: usize) -> (SumTree<Chunk>, SumTree<Chunk>) {
        let mut left = self.tree.clone();
        let mut right = left.split_off(&ByteOffset(offset), Bias::Right);
        let consumed = left.summary().bytes;
        if consumed < offset {
            let first_len = right.first().map_or(0, |c| c.0.len());
            let mut rest = right.split_off(&ByteOffset(first_len), Bias::Right);
            if let Some(chunk) = right.first() {
                let cut = offset - consumed;
                left.push(Chunk(Arc::from(&chunk.0[..cut])));
                let mut tail = SumTree::new();
                tail.push(Chunk(Arc::from(&chunk.0[cut..])));
                tail.append(std::mem::take(&mut rest));
                right = tail;
            }
        }
        (left, right)
    }
    /// A new rope holding `range`, sharing every whole chunk with `self`.
    /// `O(log n)` plus two edge-chunk copies.
    pub fn slice(&self, range: Range<usize>) -> Rope {
        let start = self.clip_offset(range.start);
        let end = self.clip_offset(range.end).max(start);
        let (_, tail) = self.split_tree(start);
        let mut mid = Rope {
            tree: tail,
            max_chunk: self.max_chunk,
        };
        let (head, _) = mid.split_tree(end - start);
        mid.tree = head;
        mid
    }
    /// Rounds `offset` down to the nearest char boundary, clamped to the length.
    pub fn clip_offset(&self, offset: usize) -> usize {
        let mut cursor = self.tree.cursor();
        if !cursor.seek(&ByteOffset(offset), Bias::Right) {
            return self.len();
        }
        let start = cursor.start::<ByteOffset>().0;
        let Some(chunk) = cursor.item() else {
            return self.len();
        };
        let mut local = offset - start;
        while !chunk.0.is_char_boundary(local) {
            local -= 1;
        }
        start + local
    }
    /// Converts a byte offset to a row/column (column in bytes).
    pub fn offset_to_point(&self, offset: usize) -> TextPoint {
        let mut cursor = self.tree.cursor();
        let offset = offset.min(self.len());
        if !cursor.seek(&ByteOffset(offset), Bias::Right) {
            let s = self.summary();
            return TextPoint::new(s.lines, s.last_line_len);
        }
        let before: TextSummary = cursor.start();
        let Some(chunk) = cursor.item() else {
            return TextPoint::default();
        };
        let mut local = offset - before.bytes;
        while !chunk.0.is_char_boundary(local) {
            local -= 1;
        }
        let prefix = TextSummary::of(&chunk.0[..local]);
        let mut acc = before;
        Summary::add_summary(&mut acc, &prefix);
        TextPoint::new(acc.lines, acc.last_line_len)
    }
    /// Byte offset where `row` begins; the length if `row` is past the end.
    pub fn line_start(&self, row: usize) -> usize {
        if row == 0 {
            return 0;
        }
        let mut cursor = self.tree.cursor();
        if !cursor.seek(&LineIndex(row), Bias::Left) {
            return self.len();
        }
        let start_lines = cursor.start::<LineIndex>().0;
        let start_bytes = cursor.start::<ByteOffset>().0;
        let Some(chunk) = cursor.item() else {
            return self.len();
        };
        let mut remaining = row - start_lines;
        for (i, b) in chunk.0.bytes().enumerate() {
            if b == b'\n' {
                remaining -= 1;
                if remaining == 0 {
                    return start_bytes + i + 1;
                }
            }
        }
        self.len()
    }
    /// Length in bytes of `row` excluding its `\n` (0 past the end).
    pub fn line_len(&self, row: usize) -> usize {
        let start = self.line_start(row);
        let mut n = 0;
        for chunk in self.chunks_in_range(start..self.len()) {
            match chunk.find('\n') {
                Some(i) => return n + i,
                None => n += chunk.len(),
            }
        }
        n
    }
    /// Text of `row` without its `\n`.
    pub fn line_text(&self, row: usize) -> String {
        let start = self.line_start(row);
        self.text_in_range(start..start + self.line_len(row))
    }
    /// Converts a row/column to a byte offset. The column is clamped to the
    /// line and rounded down to a char boundary; rows past the end clamp to the end.
    pub fn point_to_offset(&self, point: TextPoint) -> usize {
        let start = self.line_start(point.row);
        self.clip_offset(start + point.col.min(self.line_len(point.row)))
    }
    /// Converts a byte offset to a UTF-16 code unit offset.
    pub fn offset_to_utf16(&self, offset: usize) -> usize {
        self.offset_to_unit(
            offset,
            |s| s.utf16,
            |s: &str| s.chars().map(char::len_utf16).sum(),
        )
    }
    /// Converts a byte offset to a char index.
    pub fn offset_to_char(&self, offset: usize) -> usize {
        self.offset_to_unit(offset, |s| s.chars, |s: &str| s.chars().count())
    }
    fn offset_to_unit(
        &self,
        offset: usize,
        field: fn(&TextSummary) -> usize,
        count: fn(&str) -> usize,
    ) -> usize {
        let offset = self.clip_offset(offset);
        let mut cursor = self.tree.cursor();
        if !cursor.seek(&ByteOffset(offset), Bias::Right) {
            return field(&self.summary());
        }
        let before: TextSummary = cursor.start();
        let Some(chunk) = cursor.item() else {
            return field(&self.summary());
        };
        field(&before) + count(&chunk.0[..offset - before.bytes])
    }
    /// Converts a UTF-16 offset to a byte offset; an offset inside a surrogate
    /// pair rounds down to the character start, and overshoot clamps to the length.
    pub fn utf16_to_offset(&self, units: usize) -> usize {
        let mut cursor = self.tree.cursor();
        if !cursor.seek(&Utf16Offset(units), Bias::Right) {
            return self.len();
        }
        let before: TextSummary = cursor.start();
        let Some(chunk) = cursor.item() else {
            return self.len();
        };
        let remaining = units - before.utf16;
        let mut seen = 0;
        for (i, c) in chunk.0.char_indices() {
            let n = c.len_utf16();
            if seen + n > remaining {
                return before.bytes + i;
            }
            seen += n;
        }
        before.bytes + chunk.0.len()
    }
    /// Converts a char index to a byte offset (clamped to the length).
    pub fn char_to_offset(&self, index: usize) -> usize {
        let mut cursor = self.tree.cursor();
        if !cursor.seek(&CharOffset(index), Bias::Right) {
            return self.len();
        }
        let before: TextSummary = cursor.start();
        let Some(chunk) = cursor.item() else {
            return self.len();
        };
        chunk
            .0
            .char_indices()
            .nth(index - before.chars)
            .map_or(before.bytes + chunk.0.len(), |(i, _)| before.bytes + i)
    }
    /// Inserts `text` at `offset` (rounded down to a char boundary).
    pub fn insert(&mut self, offset: usize, text: &str) {
        self.replace(offset..offset, text);
    }
    /// Removes `range` (ends rounded down to char boundaries).
    pub fn remove(&mut self, range: Range<usize>) {
        self.replace(range, "");
    }
    /// Replaces `range` (ends rounded down to char boundaries) with `text`.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let start = self.clip_offset(range.start);
        let end = self.clip_offset(range.end).max(start);
        let small = self.max_chunk / 2;
        let mut fresh = String::new();
        let mut cursor = self.tree.cursor();
        let mut base = self.len();
        if cursor.seek(&ByteOffset(start), Bias::Right) {
            base = cursor.start::<ByteOffset>().0;
            if let Some(chunk) = cursor.item() {
                fresh.push_str(&chunk.0[..start - base]);
            }
        }
        // Absorb an undersized left neighbour so chunk count stays O(len / max).
        if base > 0 && cursor.seek(&ByteOffset(base), Bias::Left) {
            if let Some(chunk) = cursor.item() {
                if chunk.0.len() < small && cursor.end::<ByteOffset>().0 == base {
                    base -= chunk.0.len();
                    fresh.insert_str(0, &chunk.0);
                }
            }
        }
        fresh.push_str(text);
        let mut end_base = end;
        if cursor.seek(&ByteOffset(end), Bias::Right) {
            let chunk_start = cursor.start::<ByteOffset>().0;
            if let Some(chunk) = cursor.item() {
                fresh.push_str(&chunk.0[end - chunk_start..]);
                end_base = chunk_start + chunk.0.len();
            }
        }
        if end_base < self.len() && cursor.seek(&ByteOffset(end_base), Bias::Right) {
            if let Some(chunk) = cursor.item() {
                if chunk.0.len() < small && cursor.start::<ByteOffset>().0 == end_base {
                    fresh.push_str(&chunk.0);
                    end_base += chunk.0.len();
                }
            }
        }
        let mut left = self.tree.clone();
        left.split_off(&ByteOffset(base), Bias::Right);
        let mut right = self.tree.clone();
        right = right.split_off(&ByteOffset(end_base), Bias::Right);
        left.extend(split_text(&fresh, self.max_chunk));
        left.append(right);
        self.tree = left;
    }
    /// Appends `text`.
    pub fn push_str(&mut self, text: &str) {
        self.insert(self.len(), text);
    }
}

/// Iterator returned by [`Rope::chunks_in_range`].
pub struct Chunks<'a> {
    cursor: Cursor<'a, Chunk>,
    skip: usize,
    remaining: usize,
}
impl<'a> Iterator for Chunks<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<&'a str> {
        if self.remaining == 0 {
            return None;
        }
        let text = &self.cursor.item()?.0[self.skip..];
        self.skip = 0;
        let take = text.len().min(self.remaining);
        self.remaining -= take;
        self.cursor.advance();
        Some(&text[..take])
    }
}
