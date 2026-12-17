//! Fixed-width terminal screen, delayed wrapping, and primary-screen history.
use super::parser::Parser;
use std::collections::VecDeque;

/// A terminal color, independent of the rendering theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermColor {
    /// Theme foreground or surface.
    #[default]
    Default,
    /// Standard or bright ANSI slot, 0–15.
    Ansi(u8),
    /// xterm 256-color slot.
    Indexed(u8),
    /// Explicit sRGB channels.
    Rgb(u8, u8, u8),
}

/// Active graphic rendition attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellFlags {
    /// Increased weight.
    pub bold: bool,
    /// Reduced intensity.
    pub dim: bool,
    /// Italic rendition requested.
    pub italic: bool,
    /// Underline this cell.
    pub underline: bool,
    /// Swap ink and paper.
    pub inverse: bool,
}

/// A single terminal column. Each Unicode scalar occupies one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Printable character or space.
    pub ch: char,
    /// Foreground ink.
    pub fg: TermColor,
    /// Background fill.
    pub bg: TermColor,
    /// Text attributes.
    pub flags: CellFlags,
}
impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            flags: CellFlags::default(),
        }
    }
}

/// Shape requested by DECSCUSR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorStyle {
    /// Filled character cell.
    #[default]
    Block,
    /// Vertical stroke on the leading edge.
    Bar,
    /// Horizontal stroke at the bottom.
    Underline,
}

type Position = (usize, usize);

struct Screen {
    lines: VecDeque<Vec<Cell>>,
    x: usize,
    y: usize,
    cols: usize,
    top: usize,
    bottom: usize,
    saved: Position,
    wrap: bool,
    pen: Cell,
}

impl Screen {
    fn new(cols: usize, rows: usize) -> Self {
        Self {
            lines: VecDeque::from(vec![vec![Cell::default(); cols]; rows]),
            x: 0,
            y: 0,
            cols,
            top: 0,
            bottom: rows - 1,
            saved: (0, 0),
            wrap: false,
            pen: Cell::default(),
        }
    }
    fn goto(&mut self, x: usize, y: usize) {
        self.x = x.min(self.cols - 1);
        self.y = y.min(self.lines.len() - 1);
        self.wrap = false;
    }
    fn resize(&mut self, cols: usize, rows: usize, history: Option<&mut VecDeque<Vec<Cell>>>) {
        let shift = (self.y + 1).saturating_sub(rows);
        let displaced = self.lines.drain(..shift);
        if let Some(history) = history {
            history.extend(displaced);
        } else {
            drop(displaced);
        }
        self.lines.resize_with(rows, Vec::new);
        for line in &mut self.lines {
            line.resize(cols, Cell::default());
        }
        self.cols = cols;
        self.saved.1 = self.saved.1.saturating_sub(shift);
        self.top = 0;
        self.bottom = rows - 1;
        self.goto(self.x, self.y - shift);
    }

    fn blank(&self) -> Cell {
        Cell {
            bg: self.pen.bg,
            ..Cell::default()
        }
    }

    fn sgr(&mut self, mut codes: &[usize]) {
        let pen = &mut self.pen;
        while let Some((&code, rest)) = codes.split_first() {
            codes = rest;
            match code {
                0 => *pen = Cell::default(),
                1 => pen.flags.bold = true,
                2 => pen.flags.dim = true,
                3 => pen.flags.italic = true,
                4 => pen.flags.underline = true,
                7 => pen.flags.inverse = true,
                22 => {
                    pen.flags.bold = false;
                    pen.flags.dim = false;
                }
                23 => pen.flags.italic = false,
                24 => pen.flags.underline = false,
                27 => pen.flags.inverse = false,
                30..=37 => pen.fg = TermColor::Ansi((code - 30) as u8),
                40..=47 => pen.bg = TermColor::Ansi((code - 40) as u8),
                90..=97 => pen.fg = TermColor::Ansi((code - 90 + 8) as u8),
                100..=107 => pen.bg = TermColor::Ansi((code - 100 + 8) as u8),
                39 => pen.fg = TermColor::Default,
                49 => pen.bg = TermColor::Default,
                38 | 48 => {
                    let color = match codes {
                        [5, n, tail @ ..] if *n <= 255 => {
                            codes = tail;
                            TermColor::Indexed(*n as u8)
                        }
                        [2, r, g, b, tail @ ..] if (*r | *g | *b) <= 255 => {
                            codes = tail;
                            TermColor::Rgb(*r as u8, *g as u8, *b as u8)
                        }
                        _ => break,
                    };
                    if code == 38 {
                        pen.fg = color;
                    } else {
                        pen.bg = color;
                    }
                }
                _ => (),
            }
        }
    }

    fn erase(&mut self, display: bool, mode: usize) {
        let blank = self.blank();
        let line = &mut self.lines[self.y];
        match mode {
            0 => line[self.x..].fill(blank),
            1 => line[..=self.x].fill(blank),
            2 => line.fill(blank),
            _ => return,
        }
        if display {
            for (y, line) in self.lines.iter_mut().enumerate() {
                if (y < self.y && mode != 0) || (y > self.y && mode != 1) {
                    line.fill(blank);
                }
            }
        }
    }
}

/// Stateful VT decoder and screen. Coordinates are zero-based (column, row).
pub struct TerminalState {
    parser: Parser,
    screen: Screen,
    primary: Option<Screen>,
    history: VecDeque<Vec<Cell>>,
    limit: usize,
    title: Option<String>,
    bells: u64,
    visible: bool,
    style: CursorStyle,
    paste: bool,
    pub(crate) scrolled: u64,
}

/// The terminal grid includes its streaming decoder.
pub type TerminalGrid = TerminalState;

impl TerminalState {
    /// Start with a blank screen and 2,000 lines of scrollback.
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            parser: Parser::default(),
            screen: Screen::new(cols.max(1), rows.max(1)),
            primary: None,
            history: VecDeque::new(),
            limit: 2000,
            title: None,
            bells: 0,
            visible: true,
            style: CursorStyle::Block,
            paste: false,
            scrolled: 0,
        }
    }
    /// Change the history limit, evicting oldest lines immediately.
    pub fn set_scrollback_limit(&mut self, lines: usize) {
        self.limit = lines;
        self.history
            .drain(..self.history.len().saturating_sub(lines));
    }
    /// Feed any partial or complete byte stream.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        parser.feed(bytes, self);
        self.parser = parser;
    }
    /// Resize both screens, keeping the active cursor in view without reflow.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if (cols, rows) == (self.cols(), self.rows()) {
            return;
        }
        if let Some(s) = &mut self.primary {
            s.resize(cols, rows, Some(&mut self.history));
            self.screen.resize(cols, rows, None);
        } else {
            self.screen.resize(cols, rows, Some(&mut self.history));
        }
        self.set_scrollback_limit(self.limit);
    }
    /// Number of screen columns.
    pub fn cols(&self) -> usize {
        self.screen.cols
    }
    /// Number of screen rows.
    pub fn rows(&self) -> usize {
        self.screen.lines.len()
    }
    /// Current cursor column and row.
    pub fn cursor(&self) -> Position {
        (self.screen.x, self.screen.y)
    }
    /// Whether DEC cursor visibility is enabled.
    pub fn cursor_visible(&self) -> bool {
        self.visible
    }
    /// Current cursor shape.
    pub fn cursor_style(&self) -> CursorStyle {
        self.style
    }
    /// Whether to surround pasted text with CSI 200~ and CSI 201~.
    pub fn bracketed_paste(&self) -> bool {
        self.paste
    }
    /// Last OSC window title.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    /// Number of audible bell requests, excluding OSC terminators.
    pub fn bell_count(&self) -> u64 {
        self.bells
    }
    /// Whether the history-free alternate screen is active.
    pub fn is_alternate(&self) -> bool {
        self.primary.is_some()
    }
    /// Number of rows available above the active screen.
    pub fn scrollback_len(&self) -> usize {
        if self.is_alternate() {
            0
        } else {
            self.history.len()
        }
    }
    /// Cell on the active screen.
    pub fn cell(&self, col: usize, row: usize) -> Option<&Cell> {
        self.screen.lines.get(row)?.get(col)
    }
    /// Active screen line with trailing blank cells removed.
    pub fn line_text(&self, row: usize) -> String {
        self.screen
            .lines
            .get(row)
            .map_or_else(String::new, |line| text(line))
    }
    /// Scrollback text, starting from the oldest row.
    pub fn history_line(&self, row: usize) -> Option<String> {
        if row >= self.scrollback_len() {
            return None;
        }
        self.history.get(row).map(|line| text(line))
    }
    /// Extract an inclusive range of active screen cells, in either direction.
    pub fn selected_text(&self, a: Position, b: Position) -> String {
        let translate = |(x, y): Position| (x, self.scrollback_len() + y.min(self.rows() - 1));
        self.extract(translate(a), translate(b))
    }
    pub(crate) fn line(&self, y: usize) -> &[Cell] {
        if y < self.scrollback_len() {
            &self.history[y]
        } else {
            &self.screen.lines[y - self.scrollback_len()]
        }
    }
    pub(crate) fn extract(&self, a: Position, b: Position) -> String {
        let (a, b) = ordered(a, b);
        let mut out = String::new();
        for y in a.1..=b.1 {
            if y != a.1 {
                out.push('\n');
            }
            let line = self.line(y);
            let end = if y == b.1 {
                b.0.saturating_add(1)
            } else {
                self.cols()
            };
            let start = if y == a.1 { a.0 } else { 0 };
            let end = end.min(line.len());
            out.push_str(&text(&line[start.min(end)..end]));
        }
        out
    }
    pub(super) fn set_title(&mut self, value: String) {
        self.title = Some(value);
    }
    pub(super) fn print(&mut self, ch: char) {
        if self.screen.wrap {
            self.screen.x = 0;
            self.index();
        }
        let s = &mut self.screen;
        s.lines[s.y][s.x] = Cell { ch, ..s.pen };
        s.wrap = s.x + 1 == s.cols;
        if !s.wrap {
            s.x += 1;
        }
    }
    pub(super) fn control(&mut self, b: u8) {
        let s = &mut self.screen;
        match b {
            7 => self.bells = self.bells.wrapping_add(1),
            8 => s.goto(s.x.saturating_sub(1), s.y),
            9 => s.goto((s.x / 8 + 1) * 8, s.y),
            10..=12 => self.index(),
            13 => s.goto(0, s.y),
            _ => (),
        }
    }
    pub(super) fn escape(&mut self, b: u8) {
        let s = &mut self.screen;
        match b {
            b'7' => s.saved = (s.x, s.y),
            b'8' => s.goto(s.saved.0, s.saved.1),
            b'D' => self.index(),
            b'E' => {
                s.x = 0;
                self.index();
            }
            b'M' if s.y == s.top => {
                let top = s.top;
                self.scroll(top, 1, false, false);
            }
            b'M' => s.goto(s.x, s.y.saturating_sub(1)),
            _ => (),
        }
    }
    fn index(&mut self) {
        let s = &mut self.screen;
        s.wrap = false;
        if s.y == s.bottom {
            let top = s.top;
            self.scroll(top, 1, true, true);
        } else {
            s.goto(s.x, s.y + 1);
        }
    }

    fn scroll(&mut self, top: usize, count: usize, up: bool, record: bool) {
        let s = &mut self.screen;
        let save = record
            && up
            && self.primary.is_none()
            && top == 0
            && s.bottom + 1 == s.lines.len()
            && self.limit > 0;
        let (from, to) = if up { (top, s.bottom) } else { (s.bottom, top) };
        for _ in 0..count.min(s.bottom - top + 1) {
            let Some(mut row) = s.lines.remove(from) else {
                return;
            };
            if save {
                self.scrolled = self.scrolled.wrapping_add(1);
                self.history.push_back(row);
                row = if self.history.len() > self.limit {
                    self.history.pop_front().unwrap_or_default()
                } else {
                    Vec::new()
                };
            }
            row.clear();
            row.resize(s.cols, s.blank());
            s.lines.insert(to, row);
        }
    }
    fn mode(&mut self, code: usize, on: bool) {
        match code {
            25 => self.visible = on,
            2004 => self.paste = on,
            1049 if on && !self.is_alternate() => {
                let alt = Screen::new(self.cols(), self.rows());
                self.primary = Some(std::mem::replace(&mut self.screen, alt));
            }
            1049 if !on => {
                if let Some(primary) = self.primary.take() {
                    self.screen = primary;
                }
            }
            _ => (),
        }
    }
    pub(super) fn csi(&mut self, private: bool, p: &[usize], b: u8) {
        if private {
            if matches!(b, b'h' | b'l') {
                for &code in p {
                    self.mode(code, b == b'h');
                }
            }
            return;
        }
        let n = p[0].max(1);
        let second = p.get(1).copied().unwrap_or(0);
        let s = &mut self.screen;
        let (x, y) = (s.x, s.y);
        match b {
            b'A' => s.goto(x, y.saturating_sub(n)),
            b'B' => s.goto(x, y + n),
            b'C' => s.goto(x + n, y),
            b'D' => s.goto(x.saturating_sub(n), y),
            b'E' => s.goto(0, y + n),
            b'F' => s.goto(0, y.saturating_sub(n)),
            b'G' => s.goto(n - 1, y),
            b'H' | b'f' => s.goto(second.saturating_sub(1), n - 1),
            b's' => s.saved = (x, y),
            b'u' => s.goto(s.saved.0, s.saved.1),
            b'm' => s.sgr(p),
            b'q' => {
                self.style = match p[0] {
                    3 | 4 => CursorStyle::Underline,
                    5 | 6 => CursorStyle::Bar,
                    _ => CursorStyle::Block,
                }
            }
            b'r' => {
                let end = if second == 0 { s.lines.len() } else { second };
                if n < end && end <= s.lines.len() {
                    s.top = n - 1;
                    s.bottom = end - 1;
                    s.goto(0, 0);
                }
            }
            b'J' if p[0] == 3 => self.history.clear(),
            b'J' | b'K' => {
                s.wrap = false;
                s.erase(b == b'J', p[0]);
            }
            b'L' | b'M' if (s.top..=s.bottom).contains(&y) => {
                s.wrap = false;
                self.scroll(y, n, b == b'M', false);
            }
            b'S' | b'T' => {
                let top = s.top;
                self.scroll(top, n, b == b'S', true);
            }
            b'P' | b'@' => {
                s.wrap = false;
                let blank = s.blank();
                let row = &mut s.lines[y][x..];
                let len = row.len();
                let count = n.min(len);
                if b == b'P' {
                    row.rotate_left(count);
                    row[len - count..].fill(blank);
                } else {
                    row.rotate_right(count);
                    row[..count].fill(blank);
                }
            }
            _ => (),
        }
    }
}

fn text(line: &[Cell]) -> String {
    let end = line.iter().rposition(|c| c.ch != ' ').map_or(0, |i| i + 1);
    line[..end].iter().map(|c| c.ch).collect()
}

pub(crate) fn ordered(a: Position, b: Position) -> (Position, Position) {
    if (a.1, a.0) <= (b.1, b.0) {
        (a, b)
    } else {
        (b, a)
    }
}
