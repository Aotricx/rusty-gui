//! Editable source spans. Separators live in the original string between the spans.
use super::parser::{fence, marker, rule, table, task};
use std::{ops::Range, sync::Arc};

/// How a source span behaves when edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// Soft-wrapped prose.
    Paragraph,
    /// ATX heading.
    Heading,
    /// A single list item.
    List,
    /// A list item with a checkbox.
    Task,
    /// Consecutive quoted lines.
    Quote,
    /// Fenced code, possibly unfinished.
    Fence,
    /// Header, delimiter and body.
    Table,
    /// Thematic break.
    Rule,
    /// Uninterpreted directive, metadata or markup.
    Opaque,
}

/// An independently editable span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceBlock {
    /// Structural role in the document.
    pub kind: SourceKind,
    /// UTF-8 bytes, including indentation but excluding the final line ending.
    pub range: Range<usize>,
}

/// One reversible splice tied to the exact revision from which it was planned.
#[derive(Clone)]
pub struct SourceEdit {
    start: usize,
    old: String,
    new: String,
    before: Arc<()>,
    after: Arc<()>,
    original: Range<usize>,
    result: Range<usize>,
}

impl SourceEdit {
    /// Bytes to remove, in the old source.
    pub fn range(&self) -> Range<usize> {
        self.start..self.start + self.old.len()
    }

    /// Bytes to insert in their place.
    pub fn text(&self) -> &str {
        &self.new
    }

    /// Selection in the resulting source, or a collapsed caret.
    pub fn selection(&self) -> Range<usize> {
        self.result.clone()
    }

    pub(crate) fn selections(mut self, original: Range<usize>, result: Range<usize>) -> Self {
        self.original = original;
        self.result = result;
        self
    }

    /// Reverse this edit, including its selection. Applicable only to its result.
    pub fn inverse(&self) -> Self {
        Self {
            start: self.start,
            old: self.new.clone(),
            new: self.old.clone(),
            before: self.after.clone(),
            after: self.before.clone(),
            original: self.result.clone(),
            result: self.original.clone(),
        }
    }
}

/// Lossless UTF-8 document with line-oriented Markdown block boundaries.
/// Use the original bytes returned by [Self::source] for persistence.
#[derive(Clone, Default)]
pub struct SourceBlocks {
    source: String,
    blocks: Vec<SourceBlock>,
    revision: Arc<()>,
}

impl SourceBlocks {
    /// Index a document without normalizing its bytes.
    pub fn parse(source: impl Into<String>) -> Self {
        let source = source.into();
        Self {
            blocks: index(&source),
            source,
            revision: Arc::new(()),
        }
    }

    /// Current unmodified source plus any accepted splices.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Blocks in reading order. Blank separators do not create empty blocks.
    pub fn blocks(&self) -> &[SourceBlock] {
        &self.blocks
    }

    /// Resolve a UTF-8 caret. Separators and the tail belong to the previous
    /// block, leading whitespace to the first. Empty documents have no block.
    pub fn at(&self, byte: usize) -> Option<usize> {
        if !self.source.is_char_boundary(byte) || self.blocks.is_empty() {
            return None;
        }
        Some(
            self.blocks
                .partition_point(|b| b.range.start <= byte)
                .saturating_sub(1),
        )
    }

    /// Prepare a replacement, rejecting reversed, partial or missing characters.
    pub fn plan(&self, range: Range<usize>, text: &str) -> Option<SourceEdit> {
        let old = self.source.get(range.clone())?;
        let end = range.start + text.len();
        Some(SourceEdit {
            start: range.start,
            old: old.to_owned(),
            new: text.to_owned(),
            before: self.revision.clone(),
            after: Arc::new(()),
            original: range,
            result: end..end,
        })
    }

    /// Apply a prepared edit atomically. A different document or revision rejects it.
    pub fn apply(&mut self, edit: &SourceEdit) -> bool {
        if !Arc::ptr_eq(&self.revision, &edit.before) {
            return false;
        }
        if edit.old != edit.new {
            self.source.replace_range(edit.range(), edit.text());
            self.blocks = index(&self.source);
        }
        self.revision = edit.after.clone();
        true
    }

    /// Prepare and apply a single replacement, returning its undo information.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Option<SourceEdit> {
        let edit = self.plan(range, text)?;
        self.apply(&edit).then_some(edit)
    }
}

pub(super) fn kind(line: &str) -> SourceKind {
    use SourceKind::*;
    let s = line.trim_start_matches([' ', '\t']);
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
        && (s.len() == hashes || s[hashes..].starts_with(char::is_whitespace))
    {
        Heading
    } else if s.starts_with('>') {
        Quote
    } else if fence(s).is_some() {
        Fence
    } else if rule(s) {
        Rule
    } else if let Some((_, width, _)) = marker(s) {
        if task(s[width..].trim_start()).is_some() {
            Task
        } else {
            List
        }
    } else if s.starts_with(['<', '{', '\u{feff}'])
        || s.starts_with(":::")
        || s.starts_with("[[")
        || s.starts_with("![")
        || s.starts_with('[') && s.contains("]:")
    {
        Opaque
    } else {
        Paragraph
    }
}

pub(super) fn closes(line: &str, mark: u8, width: usize) -> bool {
    let s = line.trim();
    s.len() >= width && s.bytes().all(|b| b == mark)
}

fn index(source: &str) -> Vec<SourceBlock> {
    use SourceKind::*;
    let mut at = 0;
    let mut lines = source
        .split_inclusive('\n')
        .map(|raw| {
            let start = at;
            at += raw.len();
            let s = raw.strip_suffix('\n').unwrap_or(raw);
            (start, s.strip_suffix('\r').unwrap_or(s))
        })
        .peekable();
    let mut blocks: Vec<SourceBlock> = Vec::new();
    while let Some((start, line)) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let mut end = start + line.len();
        let mut role = kind(line);
        if let Some((mark, width, _)) = fence(line.trim_start()) {
            for (pos, row) in lines.by_ref() {
                end = pos + row.len();
                if closes(row, mark, width) {
                    break;
                }
            }
        } else if role == Paragraph
            && lines
                .peek()
                .is_some_and(|(_, row)| table(line, row).is_some())
        {
            role = Table;
            while let Some((pos, row)) = lines.next_if(|(_, row)| row.contains('|')) {
                end = pos + row.len();
            }
        } else if matches!(role, Paragraph | Quote) {
            if let Some(last) = blocks.last_mut() {
                if role == last.kind && matches!(&source[last.range.end..start], "\n" | "\r\n") {
                    last.range.end = end;
                    continue;
                }
            }
        }
        blocks.push(SourceBlock {
            kind: role,
            range: start..end,
        });
    }
    blocks
}
