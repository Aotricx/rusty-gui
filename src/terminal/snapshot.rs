//! Serialize a terminal to an escape-sequence stream and restore it.
//!
//! The stream is ordinary terminal output: replaying it into a blank terminal of the same size
//! (ours, or any xterm-compatible one such as a web view) reproduces scrollback, both screens,
//! cursor, rendition and modes.
use super::grid::{Cell, CursorStyle, Row, Screen, TermColor, TerminalState};
use super::modes::{Modes, MouseEncoding, MouseMode};
use std::fmt::Write as _;

/// A serialized terminal and the size it must be restored at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Columns at capture time.
    pub cols: usize,
    /// Rows at capture time.
    pub rows: usize,
    /// Escape-sequence replay stream.
    pub data: Vec<u8>,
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
    fn emit_row(&self, out: &mut String, row: &Row, pen: &mut Cell, link: &mut u32) {
        let mut end = row.cells.len();
        if row.pad && row.wrapped {
            end -= 1;
        }
        if !row.wrapped {
            while end > 0 && row.cells[end - 1] == Cell::default() {
                end -= 1;
            }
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
        for row in history {
            self.emit_row(out, row, &mut pen, &mut link);
            if !row.wrapped {
                out.push_str("\r\n");
            }
        }
        let n = screen.rows.len();
        for (i, row) in screen.rows.iter().enumerate() {
            self.emit_row(out, row, &mut pen, &mut link);
            if i + 1 < n && !row.wrapped {
                out.push_str("\r\n");
            }
        }
    }

    fn emit_state(&self, out: &mut String, screen: &Screen, modes: &Modes) {
        let (cols, rows) = (screen.cols, screen.rows.len());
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
        if modes.origin {
            out.push_str("\x1b[?6h");
        }
        let origin_top = if modes.origin { screen.top } else { 0 };
        let pending = screen.pending;
        let x = if pending { cols - 1 } else { screen.x };
        let head = if pending && screen.rows[screen.y].cells[x].width == 0 {
            x - 1
        } else {
            x
        };
        let _ = write!(out, "\x1b[{};{}H", screen.y - origin_top + 1, head + 1);
        out.push_str(&sgr(&screen.pen));
        let _ = out; // pen restored after the cursor-pending reprint below
        if pending {
            // Reprint the last cell so the cursor lands in the pending-wrap state.
            let cell = screen.rows[screen.y].cells[head];
            out.push_str(&sgr(&cell));
            out.push(cell.ch);
            out.push_str(self.cluster(&cell));
            out.push_str(&sgr(&screen.pen));
        }
        if screen.sets[0] {
            out.push_str("\x1b(0");
        }
        if screen.sets[1] {
            out.push_str("\x1b)0");
        }
        if screen.shift == 1 {
            out.push('\x0e');
        }
        out.push_str("\x1b7");
    }

    /// Capture scrollback, both screens, cursor, rendition, charsets, tab stops, title, working
    /// directory, palette overrides and modes.
    #[must_use]
    pub fn serialize(&self) -> Snapshot {
        let mut out = String::from("\x1bc");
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
            out.push_str("\x1b[?1049h");
            self.emit_screen(&mut out, screen, &[]);
            self.emit_state(&mut out, screen, modes);
        }
        if let Some(title) = self.title() {
            let _ = write!(out, "\x1b]2;{title}\x1b\\");
        }
        if let Some(cwd) = self.cwd() {
            let _ = write!(out, "\x1b]7;file://localhost{}\x1b\\", percent(cwd));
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
        let mut data = out.into_bytes();
        if held.is_some() {
            data.extend_from_slice(b"\x1b[?2026h");
            data.extend_from_slice(&self.sync_log);
        }
        Snapshot {
            cols: self.cols(),
            rows: self.rows(),
            data,
        }
    }

    /// Rebuild a terminal from a [`Snapshot`], keeping up to `scrollback_limit` history lines.
    #[must_use]
    pub fn restore(snapshot: &Snapshot, scrollback_limit: usize) -> Self {
        let mut t = Self::new(snapshot.cols, snapshot.rows);
        t.set_scrollback_limit(scrollback_limit);
        t.feed_bytes(&snapshot.data);
        t.take_events();
        t.take_responses();
        t.mark_all();
        t
    }
}
