//! Serialize a terminal to an escape-sequence stream and restore it.
//!
//! The stream is ordinary terminal output: replaying it into a blank terminal of the same size
//! (ours, or any xterm-compatible one such as a web view) reproduces scrollback, both screens,
//! cursor, rendition and modes.
use super::grid::{
    Cell, CursorStyle, MAX_CELLS, MAX_DIMENSION, Row, Saved, Screen, TermColor, TerminalState,
    clamp_size,
};
use super::modes::{Modes, MouseEncoding, MouseMode};
use std::fmt::Write as _;
use std::io;

/// A private mode of ours: [`TerminalState::set_windows_console`]. Other terminals ignore it.
pub(super) const WINDOWS_CONSOLE: u32 = 7740;

/// Largest replay stream [`TerminalState::try_restore`] accepts.
const MAX_SNAPSHOT_BYTES: usize = 64 << 20;

/// A serialized terminal and the size it must be restored at.
#[derive(Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Columns at capture time.
    pub cols: usize,
    /// Rows at capture time.
    pub rows: usize,
    /// Escape-sequence replay stream.
    pub data: Vec<u8>,
}

/// Sizes only: the stream holds whatever was on screen.
impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .field("data_len", &self.data.len())
            .finish()
    }
}

fn color(out: &mut String, c: TermColor, base: u8) {
    match c {
        TermColor::Default => {
            let _ = write!(out, ";{}", base + 9);
        }
        TermColor::Ansi(n) | TermColor::Indexed(n @ 0..=15) => {
            let code = if n < 8 { base + n } else { base + 60 + n - 8 };
            let _ = write!(out, ";{code}");
        }
        TermColor::Indexed(n) => {
            let _ = write!(out, ";{};5;{n}", base + 8);
        }
        TermColor::Rgb(r, g, b) => {
            let _ = write!(out, ";{};2;{r};{g};{b}", base + 8);
        }
    }
}

fn sgr(cell: &Cell) -> String {
    let mut s = String::from("\x1b[0");
    let f = cell.flags;
    for (on, code) in [
        (f.bold, 1),
        (f.dim, 2),
        (f.italic, 3),
        (f.underline, 4),
        (f.blink, 5),
        (f.inverse, 7),
        (f.hidden, 8),
        (f.strike, 9),
    ] {
        if on {
            let _ = write!(s, ";{code}");
        }
    }
    if cell.fg != TermColor::Default {
        color(&mut s, cell.fg, 30);
    }
    if cell.bg != TermColor::Default {
        color(&mut s, cell.bg, 40);
    }
    s.push('m');
    s
}

fn same_look(a: &Cell, b: &Cell) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.flags == b.flags
}

fn emit_charsets(out: &mut String, sets: [bool; 2], shift: usize) {
    if sets[0] {
        out.push_str("\x1b(0");
    }
    if sets[1] {
        out.push_str("\x1b)0");
    }
    if shift == 1 {
        out.push('\x0e');
    }
}

fn percent(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

impl TerminalState {
    fn emit_row(
        &self,
        out: &mut String,
        row: &Row,
        (wrapped_before, next): (bool, Option<&Row>),
        pen: &mut Cell,
        link: &mut u32,
    ) {
        let mut end = row.cells.len();
        // The padding cell is only skipped when a wide character will wrap over it again.
        if row.pad
            && row.wrapped
            && next.is_none_or(|n| n.cells.first().is_some_and(|c| c.width == 2))
        {
            end = end.saturating_sub(1);
        }
        if !row.wrapped {
            while end > 0 && row.cells[end - 1] == Cell::default() {
                end -= 1;
            }
        }
        // The soft wrap only happens once something is printed on this row.
        if wrapped_before && end == 0 {
            end = row.cells.len().min(1);
        }
        for c in &row.cells[..end] {
            if c.width == 0 {
                continue;
            }
            if !same_look(c, pen) {
                out.push_str(&sgr(c));
                *pen = *c;
            }
            if c.link != *link {
                match self.hyperlink(c) {
                    Some(uri) => {
                        let _ = write!(out, "\x1b]8;;{uri}\x1b\\");
                    }
                    None => out.push_str("\x1b]8;;\x1b\\"),
                }
                *link = c.link;
            }
            out.push(c.ch);
            out.push_str(self.cluster(c));
        }
        if *link != 0 {
            out.push_str("\x1b]8;;\x1b\\");
            *link = 0;
        }
        if !same_look(&Cell::default(), pen) {
            out.push_str("\x1b[0m");
            *pen = Cell::default();
        }
    }

    fn emit_screen(&self, out: &mut String, screen: &Screen, history: &[&Row]) {
        let mut pen = Cell::default();
        let mut link = 0;
        let rows: Vec<&Row> = history.iter().copied().chain(&screen.rows).collect();
        for (i, row) in rows.iter().enumerate() {
            let around = (i > 0 && rows[i - 1].wrapped, rows.get(i + 1).copied());
            self.emit_row(out, row, around, &mut pen, &mut link);
            if i + 1 < rows.len() && !row.wrapped {
                out.push_str("\r\n");
            }
        }
    }

    fn emit_state(&self, out: &mut String, screen: &Screen, modes: &Modes) {
        let rows = screen.rows.len();
        if screen.top != 0 || screen.bottom + 1 != rows {
            let _ = write!(out, "\x1b[{};{}r", screen.top + 1, screen.bottom + 1);
        }
        if screen
            .tabs
            .iter()
            .enumerate()
            .any(|(i, t)| *t != (i % 8 == 0))
        {
            out.push_str("\x1b[3g");
            for (i, t) in screen.tabs.iter().enumerate() {
                if *t {
                    let _ = write!(out, "\x1b[{}G\x1bH", i + 1);
                }
            }
        }
        let saved = screen.saved;
        let custom = saved != Saved::default();
        if custom {
            out.push_str(if saved.origin { "\x1b[?6h" } else { "\x1b[?6l" });
            let at = (saved.x, saved.y);
            self.emit_cursor(out, screen, at, saved.pen, saved.pending, saved.origin);
            emit_charsets(out, saved.sets, saved.shift);
            // Save it, then clear the charsets before placing the current cursor.
            out.push_str("\x1b7\x1b(B\x1b)B\x0f");
        }
        if modes.origin {
            out.push_str("\x1b[?6h");
        } else if custom && saved.origin {
            out.push_str("\x1b[?6l");
        }
        let at = (screen.x, screen.y);
        self.emit_cursor(out, screen, at, screen.pen, screen.pending, modes.origin);
        emit_charsets(out, screen.sets, screen.shift);
    }

    /// Place the cursor at `at` with `pen`, leaving a pending wrap if there was one.
    fn emit_cursor(
        &self,
        out: &mut String,
        screen: &Screen,
        at: (usize, usize),
        pen: Cell,
        pending: bool,
        origin: bool,
    ) {
        let (cols, rows) = (screen.cols, screen.rows.len());
        let y = at.1.min(rows - 1);
        let x = if pending {
            cols - 1
        } else {
            at.0.min(cols - 1)
        };
        let head = if pending && x > 0 && screen.rows[y].cells[x].width == 0 {
            x - 1
        } else {
            x
        };
        let top = if origin { screen.top } else { 0 };
        let _ = write!(out, "\x1b[{};{}H", y.saturating_sub(top) + 1, head + 1);
        out.push_str(&sgr(&pen));
        if pending {
            // Reprint the last cell so the cursor lands in the pending-wrap state.
            let cell = screen.rows[y].cells[head];
            out.push_str(&sgr(&cell));
            if let Some(uri) = self.hyperlink(&cell) {
                let _ = write!(out, "\x1b]8;;{uri}\x1b\\");
            }
            out.push(cell.ch);
            out.push_str(self.cluster(&cell));
            if cell.link != 0 {
                out.push_str("\x1b]8;;\x1b\\");
            }
            out.push_str(&sgr(&pen));
        }
    }

    /// Capture scrollback, both screens, cursor, rendition, charsets, tab stops, title, working
    /// directory, palette overrides and modes.
    #[must_use]
    pub fn serialize(&self) -> Snapshot {
        let mut out = String::from("\x1bc");
        if self.windows_console {
            let _ = write!(out, "\x1b[?{WINDOWS_CONSOLE}h");
        }
        // While a synchronized update is held, replay the held frame and then the output
        // that arrived since, so the restored terminal is mid-update in the same way.
        let held = self.frozen.as_deref();
        let (screen, behind, modes, style) = match held {
            Some(f) => (&f.screen, f.primary.as_ref(), &f.modes, f.style),
            None => (&self.screen, self.primary.as_ref(), &self.modes, self.style),
        };
        let kept = match held {
            Some(f) => {
                let added = self.scrolled.wrapping_sub(f.scrolled) as usize;
                let evicted = (f.history_len + added).saturating_sub(self.scrollback_limit());
                f.history_len
                    .saturating_sub(evicted)
                    .min(self.history.len())
            }
            None => self.history.len(),
        };
        let history: Vec<&Row> = self.history.iter().take(kept).collect();
        let primary = behind.unwrap_or(screen);
        self.emit_screen(&mut out, primary, &history);
        self.emit_state(&mut out, primary, modes);
        if behind.is_some() {
            // 1047 leaves the primary screen's saved cursor alone; the new screen starts
            // with the pen reset so its first cells are styled correctly.
            out.push_str("\x1b[?1047h\x1b[0m");
            self.emit_screen(&mut out, screen, &[]);
            self.emit_state(&mut out, screen, modes);
        }
        if let Some(title) = self.title() {
            let _ = write!(out, "\x1b]2;{title}\x1b\\");
        }
        if let Some(cwd) = self.cwd() {
            let host = self.cwd_host().unwrap_or("localhost");
            let _ = write!(out, "\x1b]7;file://{host}{}\x1b\\", percent(cwd));
        }
        for (i, c) in self.palette.iter().enumerate() {
            if let Some((r, g, b)) = c {
                let _ = write!(out, "\x1b]4;{i};rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\");
            }
        }
        let m = modes;
        let mut set = |code: u32, on: bool| {
            let _ = write!(out, "\x1b[?{code}{}", if on { 'h' } else { 'l' });
        };
        if m.app_cursor {
            set(1, true);
        }
        if m.reverse_video {
            set(5, true);
        }
        if !m.autowrap {
            set(7, false);
        }
        if !m.cursor_visible {
            set(25, false);
        }
        match m.mouse {
            MouseMode::None => (),
            MouseMode::Press => set(1000, true),
            MouseMode::Drag => set(1002, true),
            MouseMode::Motion => set(1003, true),
        }
        match m.mouse_encoding {
            MouseEncoding::Legacy => (),
            MouseEncoding::Utf8 => set(1005, true),
            MouseEncoding::Sgr => set(1006, true),
            MouseEncoding::Urxvt => set(1015, true),
        }
        if m.focus_events {
            set(1004, true);
        }
        if !m.alt_scroll {
            set(1007, false);
        }
        if m.bracketed_paste {
            set(2004, true);
        }
        if m.app_keypad {
            out.push_str("\x1b=");
        }
        if m.insert {
            out.push_str("\x1b[4h");
        }
        if m.newline {
            out.push_str("\x1b[20h");
        }
        let style = match (style, m.cursor_blink) {
            (CursorStyle::Block, true) => 1,
            (CursorStyle::Block, false) => 2,
            (CursorStyle::Underline, true) => 3,
            (CursorStyle::Underline, false) => 4,
            (CursorStyle::Bar, true) => 5,
            (CursorStyle::Bar, false) => 6,
        };
        let _ = write!(out, "\x1b[{style} q");
        for &flags in &self.kitty {
            let _ = write!(out, "\x1b[>{flags}u");
        }
        // A hyperlink still open covers whatever the program prints next.
        let link = held.map_or(self.link, |f| f.link);
        if let Some(uri) = self.links.get(link) {
            let _ = write!(out, "\x1b]8;;{uri}\x1b\\");
        }
        let mut data = out.into_bytes();
        if held.is_some() {
            data.extend_from_slice(b"\x1b[?2026h");
            data.extend_from_slice(&self.sync_log);
        } else {
            data.extend_from_slice(&self.partial_input());
        }
        Snapshot {
            cols: self.cols(),
            rows: self.rows(),
            data,
        }
    }

    /// Rebuild a terminal from a [`Snapshot`], keeping up to `scrollback_limit` history lines.
    /// A snapshot [`Self::try_restore`] refuses yields a blank terminal.
    #[must_use]
    pub fn restore(snapshot: &Snapshot, scrollback_limit: usize) -> Self {
        Self::try_restore(snapshot, scrollback_limit).unwrap_or_else(|_| {
            let (cols, rows) = clamp_size(snapshot.cols, snapshot.rows);
            let mut t = Self::new(cols, rows);
            t.set_scrollback_limit(scrollback_limit);
            t
        })
    }

    /// [`Self::restore`] for a snapshot from somewhere else, reporting one that is too large.
    ///
    /// # Errors
    /// `InvalidData` when a side exceeds [`MAX_DIMENSION`], the
    /// screen exceeds [`MAX_CELLS`] or the stream is over 64 MiB.
    pub fn try_restore(snapshot: &Snapshot, scrollback_limit: usize) -> io::Result<Self> {
        let (cols, rows) = (snapshot.cols, snapshot.rows);
        if cols > MAX_DIMENSION
            || rows > MAX_DIMENSION
            || cols.saturating_mul(rows) > MAX_CELLS
            || snapshot.data.len() > MAX_SNAPSHOT_BYTES
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "terminal snapshot is too large",
            ));
        }
        let mut t = Self::new(cols, rows);
        t.set_scrollback_limit(scrollback_limit);
        t.feed_bytes(&snapshot.data);
        t.take_events();
        t.take_responses();
        t.mark_all();
        Ok(t)
    }
}
