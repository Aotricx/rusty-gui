//! Line-indexed UTF-8 text.

use std::ops::Range;

fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// How an edit changed the line structure, for incremental caches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edited {
    /// First line touched.
    pub first_line: usize,
    /// Lines that existed over the replaced range (at least one).
    pub old_lines: usize,
    /// Lines that now cover the inserted text (at least one).
    pub new_lines: usize,
}

/// A text with an index of line starts, updated incrementally per edit.
/// Any length is supported; memory is the text plus eight bytes per line.
#[derive(Clone, Debug)]
pub struct Document {
    text: String,
    starts: Vec<usize>,
    revision: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new("")
    }
}

impl Document {
    /// Indexes `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let mut starts = vec![0];
        starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'\n')
                .map(|(i, _)| i + 1),
        );
        Self {
            text,
            starts,
            revision: next_revision(),
        }
    }

    /// The whole text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Byte length.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// `true` when there is no text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Changes on every edit and differs between documents.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of lines (an empty document and a trailing newline each have a final empty line).
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Byte offset where `line` starts.
    #[must_use]
    pub fn line_start(&self, line: usize) -> usize {
        self.starts
            .get(line)
            .copied()
            .unwrap_or_else(|| self.text.len())
    }

    /// Byte range of `line` excluding its terminator (`\n` or `\r\n`).
    #[must_use]
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_start(line);
        let mut end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |&n| n - 1);
        if end > start && self.text.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        start..end.max(start)
    }

    /// Text of `line` without its terminator.
    #[must_use]
    pub fn line(&self, line: usize) -> &str {
        &self.text[self.line_range(line)]
    }

    /// Line containing byte `offset`.
    #[must_use]
    pub fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&s| s <= offset).max(1) - 1
    }

    /// The terminator used when inserting a line break: the file's first one, else `\n`.
    #[must_use]
    pub fn eol(&self) -> &'static str {
        match self.text.find('\n') {
            Some(i) if i > 0 && self.text.as_bytes()[i - 1] == b'\r' => "\r\n",
            _ => "\n",
        }
    }

    /// Text of a byte range, clamped to the document.
    #[must_use]
    pub fn slice(&self, range: Range<usize>) -> &str {
        let end = range.end.min(self.text.len());
        &self.text[range.start.min(end)..end]
    }

    /// Replaces `range` with `with` and reports the line-structure change.
    /// `range` must lie on character boundaries.
    pub fn replace(&mut self, range: Range<usize>, with: &str) -> Edited {
        let first = self.line_of(range.start);
        let last = self.line_of(range.end);
        self.text.replace_range(range.clone(), with);
        let added: Vec<usize> = with
            .bytes()
            .enumerate()
            .filter(|&(_, b)| b == b'\n')
            .map(|(i, _)| range.start + i + 1)
            .collect();
        let new_lines = added.len() + 1;
        let delta = with.len() as isize - range.len() as isize;
        for s in &mut self.starts[last + 1..] {
            *s = (*s as isize + delta) as usize;
        }
        self.starts.splice(first + 1..=last, added);
        self.revision = next_revision();
        Edited {
            first_line: first,
            old_lines: last - first + 1,
            new_lines,
        }
    }
}
