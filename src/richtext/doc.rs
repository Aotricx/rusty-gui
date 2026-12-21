//! Block and inline model of a rich document: text runs with marks inside typed blocks.
use std::ops::Range;

/// Inline formatting carried by a run of text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// Bold weight.
    pub bold: bool,
    /// Italic slant.
    pub italic: bool,
    /// Underline.
    pub underline: bool,
    /// Strike-through.
    pub strike: bool,
    /// Inline code.
    pub code: bool,
    /// Link destination.
    pub link: Option<String>,
    /// Identifier of the person a `@name` run mentions.
    pub mention: Option<String>,
}

/// One formatting toggle of [`Marks`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Bold weight.
    Bold,
    /// Italic slant.
    Italic,
    /// Underline.
    Underline,
    /// Strike-through.
    Strike,
    /// Inline code.
    Code,
}

impl Marks {
    /// Reads one toggle.
    pub fn has(&self, mark: Mark) -> bool {
        match mark {
            Mark::Bold => self.bold,
            Mark::Italic => self.italic,
            Mark::Underline => self.underline,
            Mark::Strike => self.strike,
            Mark::Code => self.code,
        }
    }
    /// Sets one toggle.
    pub fn set(&mut self, mark: Mark, on: bool) {
        match mark {
            Mark::Bold => self.bold = on,
            Mark::Italic => self.italic = on,
            Mark::Underline => self.underline = on,
            Mark::Strike => self.strike = on,
            Mark::Code => self.code = on,
        }
    }
}

/// A run of text sharing one set of marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The text. Contains `\n` for a hard line break.
    pub text: String,
    /// The run's formatting.
    pub marks: Marks,
}

/// What a block is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// Body text.
    Paragraph,
    /// Heading of level 1 to 3.
    Heading(u8),
    /// Bullet list item.
    Bullet,
    /// Numbered list item.
    Numbered,
    /// Task list item.
    Task {
        /// Whether it is ticked.
        checked: bool,
    },
    /// Quoted paragraph.
    Quote,
    /// Fenced code; the text is the source.
    Code {
        /// Language tag, possibly empty.
        lang: String,
    },
    /// Picture on its own line; the block has no text.
    Image {
        /// Source address.
        src: String,
        /// Alternative text.
        alt: String,
    },
    /// Horizontal rule; the block has no text.
    Rule,
}

impl BlockKind {
    /// Whether the block holds editable text.
    pub fn has_text(&self) -> bool {
        !matches!(self, Self::Image { .. } | Self::Rule)
    }
    /// Whether the block is a list item.
    pub fn is_list(&self) -> bool {
        matches!(self, Self::Bullet | Self::Numbered | Self::Task { .. })
    }
}

/// A block: a kind, a list depth and its inline runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The kind.
    pub kind: BlockKind,
    /// Nesting depth of a list item (0 to [`MAX_INDENT`]).
    pub indent: u8,
    /// Inline content, normalized: no empty runs, no equal neighbours.
    pub runs: Vec<Run>,
}

/// Deepest list nesting.
pub const MAX_INDENT: u8 = 4;

impl Block {
    /// An empty block of `kind`.
    pub fn new(kind: BlockKind) -> Self {
        Self {
            kind,
            indent: 0,
            runs: Vec::new(),
        }
    }
    /// A block of `kind` holding unformatted `text`.
    pub fn plain(kind: BlockKind, text: &str) -> Self {
        let mut b = Self::new(kind);
        b.insert(0, text, &Marks::default());
        b
    }
    /// Length of the text in bytes.
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum()
    }
    /// Whether the block has no text.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }
    /// The block's text.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    /// Makes `offset` a run boundary and returns the index of the run that starts there.
    fn cut(&mut self, offset: usize) -> usize {
        let mut at = 0;
        for i in 0..self.runs.len() {
            let len = self.runs[i].text.len();
            if offset == at {
                return i;
            }
            if offset < at + len {
                let tail = self.runs[i].text.split_off(offset - at);
                let marks = self.runs[i].marks.clone();
                self.runs.insert(i + 1, Run { text: tail, marks });
                return i + 1;
            }
            at += len;
        }
        self.runs.len()
    }
    /// Drops empty runs and joins equal neighbours, after runs were appended by hand.
    pub(super) fn normalize(&mut self) {
        self.runs.retain(|r| !r.text.is_empty());
        let mut out: Vec<Run> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            match out.last_mut() {
                Some(last) if last.marks == run.marks => last.text.push_str(&run.text),
                _ => out.push(run),
            }
        }
        self.runs = out;
    }
    /// Inserts `text` with `marks` at byte `offset`.
    pub fn insert(&mut self, offset: usize, text: &str, marks: &Marks) {
        if text.is_empty() {
            return;
        }
        let i = self.cut(offset.min(self.len()));
        self.runs.insert(
            i,
            Run {
                text: text.to_owned(),
                marks: marks.clone(),
            },
        );
        self.normalize();
    }
    /// Inserts runs at byte `offset`.
    pub fn insert_runs(&mut self, offset: usize, runs: Vec<Run>) {
        let i = self.cut(offset.min(self.len()));
        self.runs.splice(i..i, runs);
        self.normalize();
    }
    /// Removes a byte range.
    pub fn delete(&mut self, range: Range<usize>) {
        let end = range.end.min(self.len());
        if range.start >= end {
            return;
        }
        let a = self.cut(range.start);
        let b = self.cut(end);
        self.runs.drain(a..b.min(self.runs.len()));
        self.normalize();
    }
    /// Copies the runs of a byte range.
    pub fn slice(&self, range: Range<usize>) -> Vec<Run> {
        let mut copy = self.clone();
        copy.delete(range.end.min(copy.len())..copy.len());
        copy.delete(0..range.start.min(copy.len()));
        copy.runs
    }
    /// Splits at `offset`, leaving the head here and returning the tail's runs.
    pub fn split_off(&mut self, offset: usize) -> Vec<Run> {
        let i = self.cut(offset.min(self.len()));
        let tail = self.runs.split_off(i);
        self.normalize();
        tail
    }
    /// Applies `f` to the marks of every run inside `range`.
    pub fn map_marks(&mut self, range: Range<usize>, f: impl Fn(&mut Marks)) {
        let end = range.end.min(self.len());
        if range.start >= end {
            return;
        }
        let a = self.cut(range.start);
        let b = self.cut(end).min(self.runs.len());
        for run in &mut self.runs[a..b] {
            f(&mut run.marks);
        }
        self.normalize();
    }
    /// Whether every character of `range` satisfies `f`.
    pub fn all_marks(&self, range: Range<usize>, f: impl Fn(&Marks) -> bool) -> bool {
        let mut at = 0;
        for run in &self.runs {
            let (s, e) = (at, at + run.text.len());
            at = e;
            if s < range.end && e > range.start && !f(&run.marks) {
                return false;
            }
        }
        true
    }
    /// The marks a character typed at `offset` inherits: those of the text before it.
    pub fn marks_at(&self, offset: usize) -> Marks {
        let mut at = 0;
        for run in &self.runs {
            let end = at + run.text.len();
            if offset > at && offset <= end {
                return inherit(&run.marks);
            }
            at = end;
        }
        self.runs
            .first()
            .map(|r| inherit(&r.marks))
            .filter(|_| offset == 0)
            .unwrap_or_default()
    }
}

/// Links and mentions end where the caret leaves them; formatting continues.
fn inherit(marks: &Marks) -> Marks {
    Marks {
        link: None,
        mention: None,
        ..marks.clone()
    }
}

/// A position in a document: a block and a byte offset in its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    /// Block index.
    pub block: usize,
    /// Byte offset inside the block's text.
    pub offset: usize,
}

impl Pos {
    /// Creates a position.
    pub const fn new(block: usize, offset: usize) -> Self {
        Self { block, offset }
    }
}

/// An ordered list of blocks. Never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    /// The blocks.
    pub blocks: Vec<Block>,
}

impl Default for Doc {
    fn default() -> Self {
        Self {
            blocks: vec![Block::new(BlockKind::Paragraph)],
        }
    }
}

impl Doc {
    /// A document of unformatted paragraphs, one per line.
    pub fn from_plain(text: &str) -> Self {
        let blocks: Vec<Block> = text
            .split('\n')
            .map(|l| Block::plain(BlockKind::Paragraph, l.trim_end_matches('\r')))
            .collect();
        Self::from_blocks(blocks)
    }
    /// A document of `blocks`, or one empty paragraph when there are none.
    pub fn from_blocks(blocks: Vec<Block>) -> Self {
        if blocks.is_empty() {
            Self::default()
        } else {
            Self { blocks }
        }
    }
    /// Whether the document holds no text and only plain empty paragraphs.
    pub fn is_blank(&self) -> bool {
        self.blocks
            .iter()
            .all(|b| b.kind == BlockKind::Paragraph && b.is_empty())
    }
    /// All text, one block per line. Pictures and rules read as empty lines.
    pub fn plain_text(&self) -> String {
        self.blocks
            .iter()
            .map(Block::text)
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Offset in [`Self::plain_text`] of a position.
    pub fn flat_offset(&self, pos: Pos) -> usize {
        self.blocks
            .iter()
            .take(pos.block)
            .map(|b| b.len() + 1)
            .sum::<usize>()
            + pos.offset
    }
    /// Position of an offset in [`Self::plain_text`].
    pub fn pos_at(&self, mut flat: usize) -> Pos {
        for (i, b) in self.blocks.iter().enumerate() {
            if flat <= b.len() {
                return Pos::new(i, flat);
            }
            flat -= b.len() + 1;
        }
        self.end()
    }
    /// The position after the last character.
    pub fn end(&self) -> Pos {
        let i = self.blocks.len() - 1;
        Pos::new(i, self.blocks[i].len())
    }
    /// People still mentioned, as `(id, text)` in order.
    pub fn mentions(&self) -> Vec<(String, String)> {
        self.blocks
            .iter()
            .flat_map(|b| b.runs.iter())
            .filter_map(|r| r.marks.mention.clone().map(|id| (id, r.text.clone())))
            .collect()
    }
}
