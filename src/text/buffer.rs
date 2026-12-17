//! UTF-8 text storage with monotonic revision tracking.

use crate::text::segmentation::clamp_to_char_boundary;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

// Distinguish unrelated buffers and divergent clones with equal local revisions.
fn next_version() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Editable UTF-8 text buffer with a monotonically increasing revision counter.
#[derive(Debug, Clone, Default)]
pub struct TextBuffer {
    text: String,
    revision: u64,
    pub(crate) version: u64,
    pub(crate) change: Option<(u64, Range<usize>)>,
}

impl PartialEq for TextBuffer {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.revision == other.revision
    }
}

impl Eq for TextBuffer {}

impl TextBuffer {
    /// Creates an empty `TextBuffer` at revision `0`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: String::new(),
            revision: 0,
            version: 0,
            change: None,
        }
    }

    /// Creates a `TextBuffer` initialized with `text` at revision `0`.
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            version: next_version(),
            ..Self::new()
        }
    }

    /// Returns the buffer's UTF-8 text as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Returns the buffer's UTF-8 text as a string slice.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the byte length of the buffer.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Returns `true` if the buffer contains zero bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Returns the current revision number, incremented on every mutating change.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the number of logical lines (separated by `\n`), always at least `1`.
    #[must_use]
    pub fn line_count(&self) -> usize {
        1 + self.text.bytes().filter(|&b| b == b'\n').count()
    }

    /// Replaces the entire buffer contents, incrementing [`Self::revision`] if the text changed.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let next = text.into();
        if self.text != next {
            self.change = Some((self.version, 0..self.text.len()));
            self.version = next_version();
            self.text = next;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Replaces `range` with `replacement` after clamping both bounds to valid UTF-8
    /// character boundaries, returning the removed substring.
    pub fn replace_range(&mut self, range: Range<usize>, replacement: &str) -> String {
        let start = clamp_to_char_boundary(&self.text, range.start);
        let end = clamp_to_char_boundary(&self.text, range.end).max(start);
        let removed = self.text[start..end].to_string();
        if removed != replacement {
            self.change = Some((self.version, start..end));
            self.version = next_version();
            self.text.replace_range(start..end, replacement);
            self.revision = self.revision.wrapping_add(1);
        }
        removed
    }

    /// Inserts `s` at `byte_offset` (clamped to a valid UTF-8 character boundary) and returns
    /// the byte offset immediately after the inserted text.
    pub fn insert_str(&mut self, byte_offset: usize, s: &str) -> usize {
        let offset = clamp_to_char_boundary(&self.text, byte_offset);
        self.replace_range(offset..offset, s);
        offset + s.len()
    }

    /// Removes `range` (clamped to valid UTF-8 character boundaries) and returns the removed text.
    pub fn remove_range(&mut self, range: Range<usize>) -> String {
        self.replace_range(range, "")
    }

    /// Returns a UTF-8-safe slice of `range` clamped to character boundaries.
    #[must_use]
    pub fn slice(&self, range: Range<usize>) -> &str {
        let start = clamp_to_char_boundary(&self.text, range.start);
        let end = clamp_to_char_boundary(&self.text, range.end).max(start);
        &self.text[start..end]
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
