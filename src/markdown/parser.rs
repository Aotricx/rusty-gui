//! Line-oriented Markdown parser. HTML is literal text, except for the few tags a [`Flavor`]
//! reads.
//!
//! Each line is read once against a stack of open quotes and list items, so [`parse`] and a
//! growing reply run the same code and settled lines are never read again. Containers nest 32
//! deep at most, which bounds the work per line.

use super::html;
use super::inline::spans;
use std::collections::HashMap;
use std::sync::Arc;

/// Deepest nesting of quotes and lists. Markers beyond it stay literal text, which keeps every
/// recursive walk over a [`Document`] within a small stack.
const MAX_DEPTH: usize = 32;
/// Columns between tab stops.
const TAB: usize = 4;

/// How much of what services such as GitHub understand is read besides plain Markdown.
///
/// [`Flavor::Page`] and [`Flavor::Message`] add line breaks (two spaces or a backslash at the end
/// of a line, `<br>`), links whose address stands elsewhere (`[text][name]`), titles of links,
/// callouts (`> [!NOTE]`), entities, and the HTML tags that only shape text, such as `<b>`,
/// `<kbd>`, `<sub>`, `<details>` or `<img>`. Comments are left out. Pictures become links and are
/// never fetched. A tag that is not known stays as typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flavor {
    /// Markdown alone, as [`parse`] reads it. HTML stays as typed.
    #[default]
    Plain,
    /// A file or a page: a single line end is a space, so wrapped lines flow together.
    Page,
    /// A message or a comment: every line end is one the writer wanted.
    Message,
}

/// The flavor of a text and the addresses its links are named after.
#[derive(Clone, Debug, Default)]
pub(super) struct Reading {
    flavor: Flavor,
    links: HashMap<String, String>,
}

impl Reading {
    /// Whether more than plain Markdown is read.
    pub(super) fn github(&self) -> bool {
        self.flavor != Flavor::Plain
    }
    /// Whether any address is given by name.
    pub(super) fn has_links(&self) -> bool {
        !self.links.is_empty()
    }
    /// The address given for `name`.
    pub(super) fn link(&self, name: &str) -> Option<&str> {
        self.links.get(&link_name(name)).map(String::as_str)
    }
}

/// Names of links differ neither by case nor by white space.
fn link_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Reads `[name]: address "title"`.
fn definition(line: &str) -> Option<(String, String)> {
    let (name, rest) = line.strip_prefix('[')?.split_once("]:")?;
    let mut parts = rest.trim().splitn(2, char::is_whitespace);
    let url = parts.next()?.trim_start_matches('<').trim_end_matches('>');
    let title = parts.next().unwrap_or_default().trim();
    let quoted = title.is_empty()
        || title.starts_with(['"', '\'', '('])
            && title.ends_with(['"', '\'', ')'])
            && title.len() > 1;
    let name = name.trim();
    let named = !name.is_empty() && !name.starts_with('^') && !name.contains(['[', ']']);
    (named && quoted && !url.is_empty()).then(|| (link_name(name), url.to_owned()))
}

/// The title of a callout and the rest of its first paragraph.
fn callout(text: &str) -> Option<(&'static str, &str)> {
    let (kind, rest) = text.strip_prefix("[!")?.split_once(']')?;
    let title = ["Note", "Tip", "Important", "Warning", "Caution"]
        .into_iter()
        .find(|t| t.eq_ignore_ascii_case(kind))?;
    (rest.is_empty() || rest.starts_with([' ', '\n'])).then(|| (title, rest.trim()))
}

/// Blocks in source order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    /// Top-level elements.
    pub blocks: Vec<Block>,
}

/// Horizontal alignment within a table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    /// Unspecified, or where the text begins: left, or right for text from right to left.
    Left,
    /// Centered.
    Center,
    /// At the right edge.
    Right,
}

/// One list entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Task state, absent for ordinary entries.
    pub checked: Option<bool>,
    /// What the item holds, usually a paragraph first and then any nested list, code or quote.
    pub blocks: Vec<Block>,
}

/// A block in the supported CommonMark/GFM subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// ATX heading.
    Heading {
        /// Heading depth from one to six.
        level: u8,
        /// Styled title.
        content: Vec<Inline>,
    },
    /// A run of soft-wrapped text.
    Paragraph(Vec<Inline>),
    /// Quoted blocks, which may be quotes themselves.
    Quote(Vec<Block>),
    /// Thematic break.
    Rule,
    /// Ordered or bulleted list, possibly containing tasks.
    List {
        /// Initial number, absent for bullets.
        start: Option<usize>,
        /// No blank line separates the items or the blocks within one.
        tight: bool,
        /// Items in source order.
        items: Vec<ListItem>,
    },
    /// Pipe table with a required delimiter row.
    Table {
        /// Column titles.
        headers: Vec<Vec<Inline>>,
        /// One alignment per title.
        alignments: Vec<Alignment>,
        /// Body rows, with missing trailing cells implicit.
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// Fenced source, excluding the newline before the closing fence.
    Code {
        /// First word of the info string.
        tag: String,
        /// Source with LF line separators.
        code: String,
    },
}

/// Inline formatting, with bounded nesting for parsed input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Literal or escaped text.
    Text(String),
    /// Strong emphasis.
    Bold(Vec<Inline>),
    /// Emphasis.
    Italic(Vec<Inline>),
    /// GFM deletion.
    Strike(Vec<Inline>),
    /// Literal code.
    Code(String),
    /// A link. Activation is always left to the host.
    Link {
        /// Styled label.
        label: Vec<Inline>,
        /// Unmodified destination.
        url: String,
    },
}

fn cells(line: &str) -> Vec<&str> {
    let s = line.trim();
    let mut start = usize::from(s.starts_with('|'));
    let mut cells = Vec::new();
    let mut escape = false;
    for (i, c) in s.char_indices().skip(start) {
        if c == '|' && !escape {
            cells.push(s[start..i].trim());
            start = i + 1
        }
        escape = c == '\\' && !escape;
    }
    if start < s.len() {
        cells.push(s[start..].trim())
    }
    cells
}

pub(super) fn table(header: &str, delimiter: &str) -> Option<Vec<Alignment>> {
    if !header.contains('|') || !delimiter.contains('|') {
        return None;
    }
    let marks = cells(delimiter);
    if marks.is_empty() || marks.len() != cells(header).len() {
        return None;
    }
    marks
        .iter()
        .map(|m| {
            let left = m.starts_with(':');
            let right = m.ends_with(':');
            let bar = m.strip_prefix(':').unwrap_or(m);
            let bar = bar.strip_suffix(':').unwrap_or(bar);
            if bar.is_empty() || !bar.bytes().all(|c| c == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Alignment::Center,
                (_, true) => Alignment::Right,
                _ => Alignment::Left,
            })
        })
        .collect()
}

/// The unread rest of a line and the column it starts at.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    rest: &'a str,
    col: usize,
    /// Columns left over from a tab that was only partly used as indentation.
    pad: usize,
}

impl<'a> Cursor<'a> {
    fn new(rest: &'a str) -> Self {
        Self {
            rest,
            col: 0,
            pad: 0,
        }
    }
    fn is_blank(&self) -> bool {
        self.rest.trim_start().is_empty()
    }
    /// Columns of leading white space.
    fn indent(&self) -> usize {
        let mut col = self.col;
        for b in self.rest.bytes() {
            match b {
                b' ' => col += 1,
                b'\t' => col += TAB - col % TAB,
                _ => break,
            }
        }
        col - self.col + self.pad
    }
    /// Consumes at most `n` columns of white space.
    fn skip(&mut self, mut n: usize) {
        while n > 0 {
            if self.pad > 0 {
                let used = self.pad.min(n);
                self.pad -= used;
                n -= used;
            } else if let Some(rest) = self.rest.strip_prefix(' ') {
                self.rest = rest;
                self.col += 1;
                n -= 1;
            } else if let Some(rest) = self.rest.strip_prefix('\t') {
                self.rest = rest;
                self.pad = TAB - self.col % TAB;
                self.col += self.pad;
            } else {
                break;
            }
        }
    }
    /// Consumes `n` bytes of an ASCII marker.
    fn advance(&mut self, n: usize) {
        self.rest = &self.rest[n..];
        self.col += n;
    }
    /// Consumes a quote marker and the space after it.
    fn quote(&mut self) -> bool {
        if !self.text().starts_with('>') {
            return false;
        }
        self.skip(self.indent());
        self.advance(1);
        self.skip(1);
        true
    }
    /// The rest without its indentation.
    fn text(&self) -> &'a str {
        self.rest.trim_start_matches([' ', '\t'])
    }
}

/// A bullet or number: the number, the width of the marker, and whether nothing follows it.
pub(super) fn marker(line: &str) -> Option<(Option<usize>, usize, bool)> {
    let (start, width) = if line.starts_with(['-', '*', '+']) {
        (None, 1)
    } else {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !line[digits..].starts_with(['.', ')']) {
            return None;
        }
        (Some(line[..digits].parse().ok()?), digits + 1)
    };
    let body = &line[width..];
    (body.is_empty() || body.starts_with([' ', '\t'])).then(|| {
        let empty = body.trim_start().is_empty();
        (start, width, empty)
    })
}

/// The state of a `[ ]` or `[x]` at the start of an item.
pub(super) fn task(body: &str) -> Option<bool> {
    let checked = match body.get(..3)? {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    (body.len() == 3 || body[3..].starts_with(char::is_whitespace)).then_some(checked)
}

pub(super) fn rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let first = marks.next();
    matches!(first, Some('-' | '*' | '_'))
        && marks.next() == first
        && marks.next() == first
        && marks.all(|c| Some(c) == first)
}

fn heading(line: &str, how: &Reading) -> Option<Block> {
    let level = line.bytes().take_while(|&c| c == b'#').count();
    let body = &line[level..];
    if !(1..=6).contains(&level) || !(body.is_empty() || body.starts_with(char::is_whitespace)) {
        return None;
    }
    let title = body.trim_end_matches('#');
    let title = if title.ends_with(char::is_whitespace) {
        title
    } else {
        body
    };
    Some(Block::Heading {
        level: level as u8,
        content: spans(title.trim(), how),
    })
}

/// The mark, its count and the tag of a line that opens a fence.
pub(super) fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let mark = *line.as_bytes().first()?;
    if !matches!(mark, b'`' | b'~') {
        return None;
    }
    let count = line.bytes().take_while(|&c| c == mark).count();
    let info = &line[count..];
    // Backticks later on the line make it a code span.
    if count < 3 || (mark == b'`' && info.contains('`')) {
        return None;
    }
    Some((
        mark,
        count,
        info.split_whitespace().next().unwrap_or_default(),
    ))
}

/// Cells of a body row, at most `columns` of them.
fn row(line: &str, columns: usize, how: &Reading) -> Vec<Vec<Inline>> {
    // A pipe has to be escaped to stay inside a cell, even in a code span, so the backslash
    // belongs to the table syntax and is removed before inline parsing.
    cells(line)
        .into_iter()
        .take(columns)
        .map(|cell| spans(&cell.replace("\\|", "|"), how))
        .collect()
}

/// A list whose last item is still open.
#[derive(Clone)]
struct OpenList {
    start: Option<usize>,
    items: Vec<ListItem>,
    tight: bool,
    /// A blank line came after the latest content of this list.
    gap: bool,
    /// Columns a line needs to belong to the open item.
    offset: usize,
    checked: Option<bool>,
    blocks: Vec<Block>,
    /// A blank line right after a lone marker ends the item.
    ended: bool,
}

impl OpenList {
    fn end_item(&mut self) {
        self.items.push(ListItem {
            checked: self.checked.take(),
            blocks: std::mem::take(&mut self.blocks),
        });
        self.ended = false;
    }
}

#[derive(Clone)]
enum Container {
    Quote(Vec<Block>),
    List(OpenList),
}

/// The block that takes the next line of text.
#[derive(Clone, Default)]
enum Leaf {
    #[default]
    None,
    Paragraph {
        text: String,
        /// Where the latest line starts, which may turn out to be a table header.
        last: usize,
        /// The latest line ends with the two spaces that keep its line end.
        ends: bool,
    },
    Code {
        mark: u8,
        count: usize,
        indent: usize,
        tag: String,
        code: Option<String>,
    },
    Table {
        headers: Vec<Vec<Inline>>,
        alignments: Vec<Alignment>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
}

/// Everything still open after the lines read so far.
#[derive(Clone, Default)]
struct State {
    open: Vec<Container>,
    leaf: Leaf,
    how: Arc<Reading>,
    /// A comment has begun that did not end on its line.
    comment: bool,
    /// The addresses given by name so far.
    found: Vec<(String, String)>,
}

impl State {
    /// Adds a finished block to the innermost container.
    fn push(&mut self, block: Block, done: &mut Vec<Block>) {
        match self.open.last_mut() {
            Some(Container::Quote(blocks)) => blocks.push(block),
            Some(Container::List(list)) => list.blocks.push(block),
            None => done.push(block),
        }
    }

    /// Finishes a paragraph. One of nothing but tags that hold others is none.
    fn paragraph(&self, mut text: &str) -> Vec<Block> {
        let mut blocks = Vec::new();
        let first = matches!(self.open.last(), Some(Container::Quote(b)) if b.is_empty());
        if self.how.github() && first {
            if let Some((title, rest)) = callout(text) {
                let title = Inline::Text(title.to_owned());
                blocks.push(Block::Paragraph(vec![Inline::Bold(vec![title])]));
                text = rest;
            }
        }
        let content = spans(text, &self.how);
        if !self.how.github() || !content.is_empty() {
            blocks.push(Block::Paragraph(content));
        }
        blocks
    }

    /// Ends the open leaf and every container below `depth`.
    fn close(&mut self, depth: usize, done: &mut Vec<Block>) {
        let leaf = match std::mem::take(&mut self.leaf) {
            Leaf::None => None,
            Leaf::Paragraph { text, .. } => {
                for block in self.paragraph(&text) {
                    self.push(block, done);
                }
                None
            }
            Leaf::Code { tag, code, .. } => Some(Block::Code {
                tag,
                code: code.unwrap_or_default(),
            }),
            Leaf::Table {
                headers,
                alignments,
                rows,
            } => Some(Block::Table {
                headers,
                alignments,
                rows,
            }),
        };
        if let Some(block) = leaf {
            self.push(block, done);
        }
        while self.open.len() > depth {
            let block = match self.open.pop() {
                Some(Container::Quote(blocks)) => Block::Quote(blocks),
                Some(Container::List(mut list)) => {
                    list.end_item();
                    Block::List {
                        start: list.start,
                        tight: list.tight,
                        items: list.items,
                    }
                }
                None => break,
            };
            self.push(block, done);
        }
    }

    /// Ends what the coming block does not belong to and notes how it is spaced.
    fn begin(&mut self, depth: usize, done: &mut Vec<Block>) {
        self.close(depth, done);
        let count = self.open.len();
        for (i, container) in self.open.iter_mut().enumerate() {
            if let Container::List(list) = container {
                if i + 1 == count && list.gap && !list.blocks.is_empty() {
                    list.tight = false;
                }
                list.gap = false;
            }
        }
    }

    /// Follows the open containers down the line and returns how many go on.
    fn descend(&mut self, at: &mut Cursor<'_>) -> usize {
        let count = self.open.len();
        for (i, container) in self.open.iter_mut().enumerate() {
            match container {
                Container::Quote(_) => {
                    if !at.quote() {
                        return i;
                    }
                }
                Container::List(list) => {
                    if at.is_blank() {
                        list.ended |= i + 1 == count
                            && list.blocks.is_empty()
                            && list.checked.is_none()
                            && matches!(self.leaf, Leaf::None);
                    } else if list.ended || at.indent() < list.offset {
                        return i;
                    }
                    at.skip(list.offset);
                }
            }
        }
        count
    }

    /// Reads one line, without its line break.
    fn line(&mut self, raw: &str, done: &mut Vec<Block>) {
        let mut raw = raw.strip_suffix('\r').unwrap_or(raw);
        let kept;
        if self.how.github()
            && !matches!(self.leaf, Leaf::Code { .. })
            && (self.comment || raw.contains("<!--"))
        {
            kept = html::without_comments(raw, &mut self.comment);
            if kept.trim().is_empty() {
                return;
            }
            raw = &kept;
        }
        let mut at = Cursor::new(raw);
        let mut depth = self.descend(&mut at);
        let inside = depth == self.open.len();
        if inside && self.code_line(at, done) {
            return;
        }
        if inside && self.table_line(at.text().trim_end(), done) {
            return;
        }
        let paragraph = matches!(self.leaf, Leaf::Paragraph { .. });
        let mut opened = false;
        while !at.is_blank() {
            let text = at.text().trim_end();
            if text.starts_with('>') && depth < MAX_DEPTH {
                self.begin(depth, done);
                self.open.push(Container::Quote(Vec::new()));
                at.quote();
            } else if let Some(block) = heading(text, &self.how) {
                self.begin(depth, done);
                self.push(block, done);
                return;
            } else if let Some((mark, count, tag)) = fence(text) {
                self.begin(depth, done);
                self.leaf = Leaf::Code {
                    mark,
                    count,
                    indent: at.indent(),
                    tag: tag.to_owned(),
                    code: None,
                };
                return;
            } else if rule(text) || self.how.github() && matches!(text, "<hr>" | "<hr/>" | "<hr />")
            {
                self.begin(depth, done);
                self.push(Block::Rule, done);
                return;
            } else if let Some((start, width, empty)) = marker(text) {
                // Only a list that clearly is one may break into a paragraph.
                let unclear = empty || start.is_some_and(|n| n != 1);
                if unclear && paragraph && inside && !opened {
                    break;
                }
                let goes_on = matches!(self.open.get(depth), Some(Container::List(list))
                    if list.start.is_some() == start.is_some());
                if !goes_on && depth >= MAX_DEPTH {
                    break;
                }
                if self.item(start, width, goes_on, depth, &mut at, done) {
                    opened = true;
                    break;
                }
            } else {
                break;
            }
            depth += 1;
            opened = true;
        }
        if at.is_blank() {
            if !opened {
                self.close(depth, done);
                // Lines within a quote are not blank to the list around it.
                for container in self.open.iter_mut().rev() {
                    match container {
                        Container::List(list) => list.gap = true,
                        Container::Quote(_) => break,
                    }
                }
            }
            return;
        }
        let github = self.how.github();
        let every = self.how.flavor == Flavor::Message;
        let ending = at.rest.ends_with("  ");
        let text = at.text().trim();
        match &mut self.leaf {
            // A paragraph goes on even where its quote or item marker was left out.
            Leaf::Paragraph {
                text: all,
                last,
                ends,
            } if !opened => {
                let slashes = all.bytes().rev().take_while(|&b| b == b'\\').count();
                let slash = github && slashes % 2 == 1;
                if slash {
                    all.pop();
                }
                let keeps = every || github && (*ends || slash);
                all.push(if keeps { '\n' } else { ' ' });
                *last = all.len();
                all.push_str(text);
                *ends = ending;
            }
            _ => {
                if github {
                    if let Some(found) = definition(text) {
                        self.found.push(found);
                        return;
                    }
                }
                if !opened {
                    self.begin(depth, done);
                }
                self.leaf = Leaf::Paragraph {
                    text: text.to_owned(),
                    last: 0,
                    ends: ending,
                };
            }
        }
    }

    /// Opens a list item, in the list at `depth` when that one goes on. Returns whether the rest
    /// of the line is the text of a task.
    fn item(
        &mut self,
        start: Option<usize>,
        width: usize,
        goes_on: bool,
        depth: usize,
        at: &mut Cursor<'_>,
        done: &mut Vec<Block>,
    ) -> bool {
        let indent = at.indent();
        at.skip(indent);
        at.advance(width);
        let space = at.indent();
        // A lone marker, or one far from its text, takes one space.
        let space = if at.is_blank() || space > 4 { 1 } else { space };
        at.skip(space);
        let offset = indent + width + space;
        let checked = task(at.text());
        if checked.is_some() {
            at.skip(at.indent());
            at.advance(3);
        }
        if goes_on {
            self.close(depth + 1, done);
            for (i, container) in self.open.iter_mut().enumerate() {
                if let Container::List(list) = container {
                    if i == depth {
                        list.tight &= !list.gap;
                        list.end_item();
                        list.offset = offset;
                        list.checked = checked;
                    }
                    list.gap = false;
                }
            }
        } else {
            self.begin(depth, done);
            self.open.push(Container::List(OpenList {
                start,
                items: Vec::new(),
                tight: true,
                gap: false,
                offset,
                checked,
                blocks: Vec::new(),
                ended: false,
            }));
        }
        checked.is_some()
    }

    /// Takes a line of an open fence.
    fn code_line(&mut self, mut at: Cursor<'_>, done: &mut Vec<Block>) -> bool {
        let Leaf::Code {
            mark,
            count,
            indent,
            code,
            ..
        } = &mut self.leaf
        else {
            return false;
        };
        // The content loses as much indentation as the fence had.
        at.skip(*indent);
        let end = at.text().trim_end();
        if end.len() >= *count && at.indent() < 4 && end.bytes().all(|b| b == *mark) {
            let depth = self.open.len();
            self.close(depth, done);
            return true;
        }
        let code = match code {
            Some(code) => {
                code.push('\n');
                code
            }
            None => code.insert(String::new()),
        };
        code.extend(std::iter::repeat_n(' ', at.pad));
        code.push_str(at.rest);
        true
    }

    /// Takes the delimiter below a table header, or a row of an open table.
    fn table_line(&mut self, line: &str, done: &mut Vec<Block>) -> bool {
        match &mut self.leaf {
            Leaf::Paragraph { text, last, .. } if line.contains('|') => {
                let Some(alignments) = table(&text[*last..], line) else {
                    return false;
                };
                let headers = row(&text[*last..], alignments.len(), &self.how);
                text.truncate(last.saturating_sub(1));
                if text.is_empty() {
                    self.leaf = Leaf::None;
                }
                let depth = self.open.len();
                self.close(depth, done);
                self.leaf = Leaf::Table {
                    headers,
                    alignments,
                    rows: Vec::new(),
                };
                true
            }
            Leaf::Table {
                alignments, rows, ..
            } if line.contains('|') => {
                let starts_block = line.starts_with('>')
                    || heading(line, &self.how).is_some()
                    || fence(line).is_some()
                    || rule(line)
                    || marker(line).is_some();
                if !starts_block {
                    rows.push(row(line, alignments.len(), &self.how));
                }
                !starts_block
            }
            _ => false,
        }
    }
}

/// Reads a growing text. Lines are read once, and only blocks still open are finished anew.
#[derive(Default)]
pub(crate) struct Stream {
    /// Blocks that later text can no longer change.
    done: Vec<Block>,
    state: State,
    /// Bytes of complete lines read.
    len: usize,
}

impl Stream {
    fn read(&mut self, text: &str) {
        while let Some(n) = text[self.len..].find('\n') {
            let line = &text[self.len..self.len + n];
            self.state.line(line, &mut self.done);
            self.len += n + 1;
        }
    }

    /// The document for `text`, which only ever grew since the last call. Equal to
    /// [`parse`] of the same text.
    pub(crate) fn document(&mut self, text: &str) -> Document {
        self.read(text);
        let mut blocks = self.done.clone();
        let mut state = self.state.clone();
        if self.len < text.len() {
            state.line(&text[self.len..], &mut blocks);
        }
        state.close(0, &mut blocks);
        Document { blocks }
    }
}

/// Parses Markdown into an owned document. Soft line breaks become spaces.
///
/// Quotes and list items hold blocks and may nest, 32 levels deep. Indentation alone never makes
/// code. Unclosed fences extend to the end of their container. Links accept HTTP(S), mailto, or
/// relative references, a bare `http://` or `https://` address is a link too, and none is ever
/// opened by this library.
#[must_use]
pub fn parse(source: &str) -> Document {
    parse_as(source, Flavor::Plain)
}

/// Parses Markdown as [`parse`] does, with what `flavor` adds.
#[must_use]
pub fn parse_as(source: &str, flavor: Flavor) -> Document {
    let (blocks, found) = read(
        source,
        Reading {
            flavor,
            links: HashMap::new(),
        },
    );
    if found.is_empty() {
        return Document { blocks };
    }
    // An address may stand after the links it belongs to. The first one of a name counts.
    let mut links = HashMap::new();
    for (name, url) in found {
        links.entry(name).or_insert(url);
    }
    let (blocks, _) = read(source, Reading { flavor, links });
    Document { blocks }
}

fn read(source: &str, how: Reading) -> (Vec<Block>, Vec<(String, String)>) {
    let mut stream = Stream::default();
    stream.state.how = Arc::new(how);
    stream.read(source);
    if stream.len < source.len() {
        stream.state.line(&source[stream.len..], &mut stream.done);
    }
    stream.state.close(0, &mut stream.done);
    (stream.done, stream.state.found)
}

#[cfg(test)]
mod tests {
    use super::super::inline::work::BYTES;
    use super::*;

    /// Everything a chat reply mixes, with the awkward spots next to each other.
    const SAMPLE: &str = "# Title\n\nRun ```cargo test``` and `x`, see https://example.com/a_(b).\n\
        ```not a fence``` here\n\n1. one\n   more\n\n   second paragraph\n   - nested **b**\n     1. deep\n\n\
        \u{20}       deeper é\n   - ```rust\n     let a = 1;\n\n       let b = 2;\n     ```\n2. two\nlazy\n\
        \n~~~~md\n~~~\n```\n~~~~\n\n> quote\n> - item\n>   > inner → 🦀\n>   ~~~\n>   code\n>\n>   ~~~\n\
        lazy no more\n>> two\n> one\n\n- [ ] task\n\t- [x] tab\n-\n  late\n\n| a | b |\n|---|:-:|\n| 1 \\| 2 | \
        (https://example.com) |\n> after\r\n\r\n```\r\ncrlf\r\n```\r\n[l](https://example.com \n***\n```sh\nopen";

    fn boundaries(text: &str) -> impl Iterator<Item = usize> {
        (0..=text.len()).filter(|&i| text.is_char_boundary(i))
    }

    #[test]
    fn a_text_split_anywhere_reads_like_the_whole() {
        let whole = parse(SAMPLE);
        for at in boundaries(SAMPLE) {
            let mut stream = Stream::default();
            assert_eq!(
                stream.document(&SAMPLE[..at]),
                parse(&SAMPLE[..at]),
                "at {at}"
            );
            assert_eq!(stream.document(SAMPLE), whole, "split at {at}");
        }
    }

    #[test]
    fn chunks_of_every_size_read_like_the_text_so_far() {
        for size in 1..24 {
            let mut stream = Stream::default();
            for at in boundaries(SAMPLE).step_by(size) {
                assert_eq!(stream.document(&SAMPLE[..at]), parse(&SAMPLE[..at]));
            }
            assert_eq!(stream.document(SAMPLE), parse(SAMPLE));
        }
    }

    #[test]
    fn a_stream_reads_only_what_is_still_open() {
        // One top-level list or quote that never closes, the worst case for settling blocks.
        for unit in [
            "- item with `code`\n  - nested [a](/b)\n\n    more\n",
            "> quoted text\n>\n> > inner\n>\n",
            "text\n\n",
        ] {
            let text = unit.repeat(400);
            let mut stream = Stream::default();
            BYTES.set(0);
            let mut chunks = 0;
            for at in (0..text.len()).step_by(7).chain([text.len()]) {
                stream.document(&text[..at]);
                chunks += 1;
            }
            let read = BYTES.get();
            // Each chunk may read the paragraph under way again, never the ones before it.
            let bound = text.len() + chunks * 2 * unit.len();
            assert!(
                read <= bound,
                "{read} bytes read for {} of text",
                text.len()
            );
            assert_eq!(stream.document(&text), parse(&text));
        }
    }
}
