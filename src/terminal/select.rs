//! Selection geometry, search and link detection over the scrollback and screen.
use super::grid::{Position, TerminalState, ordered};

/// How a drag selects text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionKind {
    /// Character by character, flowing across rows.
    #[default]
    Simple,
    /// Whole words (double click).
    Word,
    /// Whole logical lines, following soft wraps (triple click).
    Line,
    /// A rectangle of cells (Alt-drag).
    Block,
}

/// A selection between two absolute positions (column, row counting scrollback first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Where the selection started.
    pub anchor: Position,
    /// Where it currently ends.
    pub head: Position,
    /// Granularity.
    pub kind: SelectionKind,
}

impl Selection {
    /// Start a selection of `kind` at `at`.
    #[must_use]
    pub fn new(at: Position, kind: SelectionKind) -> Self {
        Self {
            anchor: at,
            head: at,
            kind,
        }
    }
    /// Inclusive ordered cells. A simple drag includes both cells of a wide character.
    #[must_use]
    pub fn range(&self, t: &TerminalState) -> (Position, Position) {
        let (a, h) = (self.anchor, self.head);
        match self.kind {
            SelectionKind::Simple => {
                let (mut start, mut end) = ordered(a, h);
                let width = |(x, y): Position| t.line(y).cells.get(x).map_or(1, |c| c.width);
                if width(start) == 0 {
                    start.0 = start.0.saturating_sub(1);
                }
                if width(end) == 2 {
                    end.0 += 1;
                }
                (start, end)
            }
            SelectionKind::Block => ordered(a, h),
            SelectionKind::Word => {
                let (a0, a1) = t.word_bounds(a);
                let (h0, h1) = t.word_bounds(h);
                if (a.1, a.0) <= (h.1, h.0) {
                    (a0, h1)
                } else {
                    (h0, a1)
                }
            }
            SelectionKind::Line => {
                let (a0, a1) = t.line_bounds(a.1);
                let (h0, h1) = t.line_bounds(h.1);
                if a.1 <= h.1 { (a0, h1) } else { (h0, a1) }
            }
        }
    }
    /// Whether the cell at (`col`, absolute `row`) is selected.
    #[must_use]
    pub fn contains(&self, t: &TerminalState, col: usize, row: usize) -> bool {
        self.covers(self.range(t), col, row)
    }
    /// [`Self::contains`] with [`Self::range`] already computed, for testing many cells.
    pub(crate) fn covers(&self, range: (Position, Position), col: usize, row: usize) -> bool {
        let (a, b) = range;
        if self.kind == SelectionKind::Block {
            // The range is ordered by reading position, so its columns may be swapped.
            return (a.0.min(b.0)..=a.0.max(b.0)).contains(&col) && (a.1..=b.1).contains(&row);
        }
        ((a.1, a.0)..=(b.1, b.0)).contains(&(row, col))
    }
    /// The selected text.
    #[must_use]
    pub fn text(&self, t: &TerminalState) -> String {
        if self.kind != SelectionKind::Block {
            let (a, b) = self.range(t);
            return t.extract(a, b);
        }
        let (c0, c1) = (
            self.anchor.0.min(self.head.0),
            self.anchor.0.max(self.head.0),
        );
        let (r0, r1) = (
            self.anchor.1.min(self.head.1),
            self.anchor.1.max(self.head.1),
        );
        (r0..=r1)
            .map(|y| t.extract((c0, y), (c1, y)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A search hit between two inclusive absolute positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    /// First cell.
    pub start: Position,
    /// Last cell.
    pub end: Position,
}
impl Match {
    /// Whether the match covers (`col`, `row`).
    #[must_use]
    pub fn contains(&self, col: usize, row: usize) -> bool {
        ((self.start.1, self.start.0)..=(self.end.1, self.end.0)).contains(&(row, col))
    }
}

/// What a detected link points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// A URL, from OSC 8 or detected in text.
    Url,
    /// A local file reference, optionally with a line and column.
    File,
}

/// A link under a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// URL or path as written.
    pub target: String,
    /// URL or file reference.
    pub kind: LinkKind,
    /// 1-based line of a file reference.
    pub line: Option<u32>,
    /// 1-based column of a file reference.
    pub column: Option<u32>,
    /// First cell.
    pub start: Position,
    /// Last cell.
    pub end: Position,
}

impl Link {
    /// Whether the target is an absolute `http`, `https` or `mailto` link a browser may be
    /// given as it is. Targets come from program output: anything else, `file:` URLs and
    /// file references included, is for the host to judge.
    #[must_use]
    pub fn is_safe_web_link(&self) -> bool {
        self.kind == LinkKind::Url && crate::untrusted::is_safe_web_link(&self.target)
    }
}

/// Longest word, URL or path looked for around a cell, in characters.
const TOKEN_CAP: usize = 4096;

/// The inclusive bounds of the run around `at` without a `stop` character, or `None` when it
/// is longer than [`TOKEN_CAP`].
fn token_bounds(chars: &[char], at: usize, stop: impl Fn(char) -> bool) -> Option<(usize, usize)> {
    let mut a = at;
    while a > 0 && at - a < TOKEN_CAP && !stop(chars[a - 1]) {
        a -= 1;
    }
    let mut b = at;
    while b + 1 < chars.len() && b - a < TOKEN_CAP && !stop(chars[b + 1]) {
        b += 1;
    }
    (b - a < TOKEN_CAP).then_some((a, b))
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || "_-.~/:@%+=#?&".contains(c)
}

/// One logical line flattened to characters with their cell positions.
struct Flat {
    chars: Vec<char>,
    start: Vec<Position>,
    end: Vec<Position>,
}

impl TerminalState {
    fn flatten(&self, first: usize, last: usize) -> Flat {
        let mut f = Flat {
            chars: Vec::new(),
            start: Vec::new(),
            end: Vec::new(),
        };
        for y in first..=last {
            let row = self.line(y);
            let mut n = row.cells.len();
            if row.pad && row.wrapped {
                n -= 1;
            }
            let last_text = if y == last {
                row.cells[..n]
                    .iter()
                    .rposition(|c| c.width != 0 && (c.ch != ' ' || c.cluster != 0))
                    .map_or(0, |i| i + 1)
            } else {
                n
            };
            for (x, c) in row.cells[..last_text].iter().enumerate() {
                if c.width == 0 {
                    continue;
                }
                let end = (x + usize::from(c.width) - 1, y);
                for ch in std::iter::once(c.ch).chain(self.cluster(c).chars()) {
                    f.chars.push(ch);
                    f.start.push((x, y));
                    f.end.push(end);
                }
            }
        }
        f
    }

    /// The rows of the logical line `first..=last` near row `y`: enough on each side to hold
    /// [`TOKEN_CAP`] characters even when all of them are wide.
    fn window(&self, y: usize, (first, last): (usize, usize)) -> (usize, usize) {
        let reach = 2 * TOKEN_CAP / self.cols() + 2;
        (first.max(y.saturating_sub(reach)), last.min(y + reach))
    }

    /// First and last absolute rows of the logical line containing `row`.
    pub fn line_span(&self, row: usize) -> (usize, usize) {
        let total = self.scrollback_len() + self.rows();
        let mut first = row.min(total - 1);
        while first > 0 && self.line(first - 1).wrapped {
            first -= 1;
        }
        let mut last = row.min(total - 1);
        while last + 1 < total && self.line(last).wrapped {
            last += 1;
        }
        (first, last)
    }
    /// Start and end cells of the logical line containing absolute `row`.
    pub fn line_bounds(&self, row: usize) -> (Position, Position) {
        let (a, b) = self.line_span(row);
        ((0, a), (self.cols() - 1, b))
    }
    /// Start and end cells of the word at `at` (following soft wraps), or of the blank run
    /// under it.
    pub fn word_bounds(&self, at: Position) -> (Position, Position) {
        let total = self.scrollback_len() + self.rows();
        let y = at.1.min(total - 1);
        let (first, last) = self.window(y, self.line_span(y));
        let flat = self.flatten(first, last);
        let class = |c: char| {
            if c == ' ' {
                0
            } else if word_char(c) || super::width::char_width(c) == 2 {
                1
            } else {
                2
            }
        };
        let at = (at.0, y);
        let found = flat
            .start
            .iter()
            .zip(&flat.end)
            .position(|(s, e)| (s.1, s.0) <= (at.1, at.0) && (at.1, at.0) <= (e.1, e.0));
        if let Some(i) = found {
            let k = class(flat.chars[i]);
            let same = |j: usize| class(flat.chars[j]) == k && k != 2;
            let mut a = i;
            // Marks attached to the same cell share its position.
            while a > 0 && (same(a - 1) || flat.start[a - 1] == flat.start[a]) {
                a -= 1;
            }
            let mut b = i;
            while b + 1 < flat.chars.len() && (same(b + 1) || flat.start[b + 1] == flat.start[b]) {
                b += 1;
            }
            return (flat.start[a], flat.end[b]);
        }
        // Past the end of the text: the blank run on this row.
        let cells = &self.line(y).cells;
        let x = at.0.min(cells.len() - 1);
        let blank = |x: usize| cells[x].ch == ' ' && cells[x].cluster == 0;
        let mut a = x;
        while a > 0 && blank(a - 1) {
            a -= 1;
        }
        let mut b = x;
        while b + 1 < cells.len() && blank(b + 1) {
            b += 1;
        }
        ((a, y), (b, y))
    }

    /// All occurrences of `query` in scrollback and screen, oldest first. Matches may span
    /// soft-wrapped rows.
    #[must_use]
    pub fn search(&self, query: &str, case_sensitive: bool) -> Vec<Match> {
        let fold = |c: char| {
            if case_sensitive {
                c
            } else {
                c.to_lowercase().next().unwrap_or(c)
            }
        };
        let needle: Vec<char> = query.chars().map(fold).collect();
        let mut out = Vec::new();
        if needle.is_empty() {
            return out;
        }
        let total = self.scrollback_len() + self.rows();
        let mut y = 0;
        while y < total {
            let (_, last) = self.line_span(y);
            let flat = self.flatten(y, last);
            let hay: Vec<char> = flat.chars.iter().map(|&c| fold(c)).collect();
            let mut i = 0;
            while i + needle.len() <= hay.len() {
                if hay[i..i + needle.len()] == needle[..] {
                    out.push(Match {
                        start: flat.start[i],
                        end: flat.end[i + needle.len() - 1],
                    });
                    i += needle.len();
                } else {
                    i += 1;
                }
            }
            y = last + 1;
        }
        out
    }

    /// The link under (`col`, absolute `row`): an OSC 8 hyperlink, a URL or a file reference.
    #[must_use]
    pub fn link_at(&self, col: usize, row: usize) -> Option<Link> {
        let total = self.scrollback_len() + self.rows();
        if row >= total {
            return None;
        }
        let cell = *self.line(row).cells.get(col)?;
        let (first, last) = self.line_span(row);
        if let Some(url) = self.hyperlink(&cell) {
            let id = cell.link;
            let mut start = (col, row);
            let mut end = (col, row);
            for y in first..=last {
                for (x, c) in self.line(y).cells.iter().enumerate() {
                    if c.link == id {
                        if (y, x) < (start.1, start.0) {
                            start = (x, y);
                        }
                        if (y, x) > (end.1, end.0) {
                            end = (x, y);
                        }
                    }
                }
            }
            return Some(Link {
                target: url.to_string(),
                kind: LinkKind::Url,
                line: None,
                column: None,
                start,
                end,
            });
        }
        let (first, last) = self.window(row, (first, last));
        let flat = self.flatten(first, last);
        let at = flat
            .start
            .iter()
            .zip(&flat.end)
            .position(|(s, e)| (s.1, s.0) <= (row, col) && (row, col) <= (e.1, e.0))?;
        detect_link(&flat, at)
    }
}

const TRAILING: &str = ".,;:!?'\"";

fn detect_link(f: &Flat, at: usize) -> Option<Link> {
    // URL token: extends over everything but whitespace and angle brackets/quotes.
    let url_stop = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '\'' | '|');
    let bounds = (!url_stop(f.chars[at]))
        .then(|| token_bounds(&f.chars, at, url_stop))
        .flatten();
    if let Some((a, b)) = bounds {
        let token: String = f.chars[a..=b].iter().collect();
        for scheme in ["https://", "http://", "ftp://", "file://", "mailto:"] {
            if let Some(off) = token.find(scheme) {
                let off = token[..off].chars().count();
                let mut text: Vec<char> = token.chars().skip(off).collect();
                trim_url(&mut text);
                let (s, e) = (a + off, a + off + text.len());
                if at >= s && at < e && text.len() > scheme.len() {
                    return Some(Link {
                        target: text.iter().collect(),
                        kind: LinkKind::Url,
                        line: None,
                        column: None,
                        start: f.start[s],
                        end: f.end[e - 1],
                    });
                }
            }
        }
        if token.starts_with("www.") && token.len() > 6 {
            let mut text: Vec<char> = token.chars().collect();
            while text.last().is_some_and(|c| TRAILING.contains(*c)) {
                text.pop();
            }
            if at < a + text.len() {
                return Some(Link {
                    target: format!("https://{}", text.iter().collect::<String>()),
                    kind: LinkKind::Url,
                    line: None,
                    column: None,
                    start: f.start[a],
                    end: f.end[a + text.len() - 1],
                });
            }
        }
    }
    detect_file(f, at)
}

/// Drop trailing punctuation and closing brackets that have no opener in the URL.
fn trim_url(text: &mut Vec<char>) {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    // How many more closers than openers there are of each pair, counted once.
    let mut excess = [0isize; 3];
    for &c in text.iter() {
        for (n, (open, close)) in excess.iter_mut().zip(PAIRS) {
            if c == close {
                *n += 1;
            } else if c == open {
                *n -= 1;
            }
        }
    }
    while let Some(&c) = text.last() {
        match PAIRS.iter().position(|&(_, close)| close == c) {
            Some(i) if excess[i] > 0 => excess[i] -= 1,
            _ if TRAILING.contains(c) => (),
            _ => break,
        }
        text.pop();
    }
}

fn parse_suffix(text: &str) -> (String, Option<u32>, Option<u32>) {
    let mut parts: Vec<&str> = text.rsplitn(3, ':').collect();
    parts.reverse();
    let num = |s: &str| s.parse::<u32>().ok().filter(|&n| n >= 1);
    match parts.as_slice() {
        [path, line, col] if num(line).is_some() && num(col).is_some() => {
            ((*path).to_string(), num(line), num(col))
        }
        [.., a, b] if num(b).is_some() => {
            let path = text[..text.len() - b.len() - 1].to_string();
            let _ = a;
            (path, num(b), None)
        }
        _ => (text.to_string(), None, None),
    }
}

fn detect_file(f: &Flat, at: usize) -> Option<Link> {
    let stop = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`'
            )
    };
    if stop(f.chars[at]) {
        return None;
    }
    let (a, mut b) = token_bounds(&f.chars, at, stop)?;
    let mut token: Vec<char> = f.chars[a..=b].to_vec();
    while token.last().is_some_and(|c| ".,;!?".contains(*c)) {
        token.pop();
        // Unused once the token is empty, which at the first cell would underflow.
        b = b.saturating_sub(1);
    }
    if token.is_empty() {
        return None;
    }
    let text: String = token.iter().collect();
    let (path, line, column) = parse_suffix(&text);
    if path.is_empty() || path.contains("://") || path.starts_with("www.") || path.contains('@') {
        return None;
    }
    let drive =
        path.len() > 2 && path.as_bytes()[1] == b':' && path.as_bytes()[0].is_ascii_alphabetic();
    if !drive
        && path.split_once(':').is_some_and(|(s, _)| {
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        })
    {
        return None;
    }
    let explicit = path.starts_with('/')
        || path.starts_with("./")
        || path.starts_with("../")
        || path.starts_with("~/")
        || drive
        || path.starts_with("\\\\");
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let ext = name.rsplit_once('.');
    let has_ext = ext.is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && ext.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && ext
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    });
    if !explicit && !has_ext {
        return None;
    }
    if !explicit
        && !path.contains(['/', '\\'])
        && ext.is_some_and(|(_, e)| {
            ["com", "org", "net", "io", "dev", "edu", "gov"]
                .contains(&e.to_ascii_lowercase().as_str())
        })
    {
        return None;
    }
    Some(Link {
        target: path,
        kind: LinkKind::File,
        line,
        column,
        start: f.start[a],
        end: f.end[b],
    })
}
