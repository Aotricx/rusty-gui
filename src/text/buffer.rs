//! Rope-backed UTF-8 text storage with monotonic revision tracking.
//!
//! The text lives in a [`Rope`], so edits, line lookups and range reads cost
//! `O(log n)` (plus the size of the touched range) regardless of document
//! size, and cloning a buffer is `O(1)`.
//!
//! Prefer the range accessors ([`TextBuffer::slice`], [`TextBuffer::line`],
//! [`TextBuffer::chunks_in_range`], [`TextBuffer::rope`]). [`TextBuffer::as_str`]
//! / [`TextBuffer::text`] return one contiguous `&str`; that view is
//! materialized lazily and cached until the next edit, so it costs `O(n)` once
//! per revision. Keep it out of per-keystroke paths on large documents.

use crate::collections::Rope;
use crate::collections::rope::TextPoint;
use crate::text::bidi::has_rtl;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

// Distinguish unrelated buffers and divergent clones with equal local revisions.
fn next_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Editable UTF-8 text buffer with a monotonically increasing revision counter.
#[derive(Debug, Clone, Default)]
pub struct TextBuffer {
    rope: Rope,
    flat: OnceLock<String>,
    revision: u64,
    pub(crate) version: u64,
    pub(crate) change: Option<(u64, Range<usize>)>,
    /// Whether letters from right to left were ever in it.
    mixed: bool,
}

impl PartialEq for TextBuffer {
    fn eq(&self, other: &Self) -> bool {
        self.rope == other.rope && self.revision == other.revision
    }
}

impl Eq for TextBuffer {}

impl TextBuffer {
    /// Creates an empty `TextBuffer` at revision `0`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a `TextBuffer` initialized with `text` at revision `0`.
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            mixed: has_rtl(&text),
            rope: Rope::from(text.as_str()),
            flat: OnceLock::from(text),
            version: next_version(),
            ..Self::default()
        }
    }

    /// Whether a line of it may have letters from right to left. Most texts never do, and need
    /// not look at their lines.
    pub(crate) fn may_run_left(&self) -> bool {
        self.mixed
    }

    /// The underlying [`Rope`] (cheap to clone for snapshots).
    #[must_use]
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// Returns the whole text as one contiguous slice.
    ///
    /// The view is built on first use after an edit and cached, so the first
    /// call per revision is `O(n)`; later calls are free.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.flat.get_or_init(|| self.rope.to_string())
    }

    /// Returns the whole text as one contiguous slice; see [`Self::as_str`].
    #[must_use]
    pub fn text(&self) -> &str {
        self.as_str()
    }

    /// Iterates the text in `range` (clamped to character boundaries) as chunks.
    pub fn chunks_in_range(&self, range: Range<usize>) -> impl Iterator<Item = &str> + '_ {
        self.rope.chunks_in_range(range)
    }

    /// Returns the byte length of the buffer. `O(1)`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rope.len()
    }

    /// Returns `true` if the buffer contains zero bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rope.is_empty()
    }

    /// Returns the current revision number, incremented on every mutating change.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the number of logical lines (separated by `\n`), always at least `1`. `O(1)`.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.rope.line_count()
    }

    /// Byte offset where logical line `row` starts (the length past the last line). `O(log n)`.
    #[must_use]
    pub fn line_start(&self, row: usize) -> usize {
        self.rope.line_start(row)
    }

    /// Byte offset where logical line `row` ends, excluding its `\n`. `O(log n)` plus the line length.
    #[must_use]
    pub fn line_end(&self, row: usize) -> usize {
        let start = self.rope.line_start(row);
        start + self.rope.line_len(row)
    }

    /// Zero-based logical line containing byte `offset`. `O(log n)`.
    #[must_use]
    pub fn row_of(&self, offset: usize) -> usize {
        self.rope.offset_to_point(offset).row
    }

    /// Row and byte column of `offset`. `O(log n)`.
    #[must_use]
    pub fn point_of(&self, offset: usize) -> TextPoint {
        self.rope.offset_to_point(offset)
    }

    /// Text of logical line `row` without its `\n` (borrowed when it lies in one chunk).
    #[must_use]
    pub fn line(&self, row: usize) -> Cow<'_, str> {
        let start = self.line_start(row);
        self.slice(start..self.line_end(row))
    }

    /// Rounds `offset` down to a UTF-8 character boundary within the buffer. `O(log n)`.
    #[must_use]
    pub fn clamp_offset(&self, offset: usize) -> usize {
        self.rope.clip_offset(offset)
    }

    /// Replaces the entire buffer contents, incrementing [`Self::revision`] if the text changed.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let next = text.into();
        if self.len() != next.len() || self.slice(0..self.len()) != next.as_str() {
            self.change = Some((self.version, 0..self.len()));
            self.version = next_version();
            self.mixed = has_rtl(&next);
            self.rope = Rope::from(next.as_str());
            self.flat = OnceLock::from(next);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Replaces `range` with `replacement` after clamping both bounds to valid UTF-8
    /// character boundaries, returning the removed substring.
    ///
    /// `O(log n)` plus the lengths of the removed and inserted text.
    pub fn replace_range(&mut self, range: Range<usize>, replacement: &str) -> String {
        let start = self.rope.clip_offset(range.start);
        let end = self.rope.clip_offset(range.end).max(start);
        let removed = self.rope.text_in_range(start..end);
        if removed != replacement {
            self.change = Some((self.version, start..end));
            self.version = next_version();
            self.mixed |= has_rtl(replacement);
            self.rope.replace(start..end, replacement);
            self.flat = OnceLock::new();
            self.revision = self.revision.wrapping_add(1);
        }
        removed
    }

    /// Inserts `s` at `byte_offset` (clamped to a valid UTF-8 character boundary) and returns
    /// the byte offset immediately after the inserted text.
    pub fn insert_str(&mut self, byte_offset: usize, s: &str) -> usize {
        let offset = self.rope.clip_offset(byte_offset);
        self.replace_range(offset..offset, s);
        offset + s.len()
    }

    /// Removes `range` (clamped to valid UTF-8 character boundaries) and returns the removed text.
    pub fn remove_range(&mut self, range: Range<usize>) -> String {
        self.replace_range(range, "")
    }

    /// Returns `range` clamped to character boundaries, borrowed when it lies
    /// within one rope chunk (or the contiguous cache is warm) and copied otherwise.
    #[must_use]
    pub fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        let start = self.rope.clip_offset(range.start);
        let end = self.rope.clip_offset(range.end).max(start);
        if let Some(flat) = self.flat.get() {
            return Cow::Borrowed(&flat[start..end]);
        }
        let mut chunks = self.rope.chunks_in_range(start..end);
        let Some(first) = chunks.next() else {
            return Cow::Borrowed("");
        };
        match chunks.next() {
            None => Cow::Borrowed(first),
            Some(second) => {
                let mut out = String::with_capacity(end - start);
                out.push_str(first);
                out.push_str(second);
                out.extend(chunks);
                Cow::Owned(out)
            }
        }
    }
}

impl From<String> for TextBuffer {
    fn from(value: String) -> Self {
        Self::from_text(value)
    }
}

impl From<&str> for TextBuffer {
    fn from(value: &str) -> Self {
        Self::from_text(value)
    }
}
