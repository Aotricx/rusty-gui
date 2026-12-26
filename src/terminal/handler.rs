//! Escape, CSI, OSC and mode dispatch for [`TerminalState`].
use super::grid::{Cell, CursorStyle, TermColor, TermEvent, TerminalState};
use super::modes::{ClipboardAccess, Modes, MouseEncoding, MouseMode};
use super::parser::Params;
use super::snapshot::WINDOWS_CONSOLE;

impl TerminalState {
    /// C0 control characters.
    pub(super) fn control(&mut self, b: u8) {
        self.join_next = false;
        match b {
            7 => self.bell(),
            8 => {
                let s = &mut self.screen;
                s.pending = false;
                s.x = s.x.saturating_sub(1);
            }
            9 => self.tab_forward(1),
            10..=12 => {
                if self.modes.newline {
                    self.screen.x = 0;
                }
                self.index();
            }
            13 => {
                self.screen.x = 0;
                self.screen.pending = false;
            }
            14 => self.screen.shift = 1,
            15 => self.screen.shift = 0,
            _ => (),
        }
    }

    fn tab_forward(&mut self, n: usize) {
        let s = &mut self.screen;
        s.pending = false;
        for _ in 0..n {
            if s.x + 1 >= s.cols {
                break;
            }
            let mut x = s.x + 1;
            while x < s.cols - 1 && !s.tabs[x] {
                x += 1;
            }
            s.x = x.min(s.cols - 1);
        }
    }
    fn tab_back(&mut self, n: usize) {
        let s = &mut self.screen;
        s.pending = false;
        for _ in 0..n {
            if s.x == 0 {
                break;
            }
            let mut x = s.x.saturating_sub(1);
            while x > 0 && !s.tabs[x] {
                x -= 1;
            }
            s.x = x;
        }
    }

    /// `ESC` followed by intermediates and a final byte.
    pub(super) fn escape(&mut self, inter: &[u8], b: u8) {
        self.join_next = false;
        match (inter, b) {
            ([b'('], c) | ([b')'], c) => {
                let slot = usize::from(inter[0] == b')');
                self.screen.sets[slot] = c == b'0';
            }
            ([b'#'], b'8') => {
                let cell = Cell {
                    ch: 'E',
                    ..Cell::default()
                };
                for row in &mut self.screen.rows {
                    row.cells.fill(cell);
                    row.wrapped = false;
                    row.pad = false;
                }
                self.mark_all();
            }
            ([], b'7') => self.save_cursor(),
            ([], b'8') => self.restore_cursor(),
            ([], b'D') => self.index(),
            ([], b'E') => {
                self.screen.x = 0;
                self.index();
            }
            ([], b'M') => self.reverse_index(),
            ([], b'H') => {
                let s = &mut self.screen;
                s.tabs[s.x] = true;
            }
            ([], b'c') => self.reset(),
            ([], b'=') => self.modes.app_keypad = true,
            ([], b'>') => self.modes.app_keypad = false,
            ([], b'n') => self.screen.shift = 0,
            ([], b'o') => self.screen.shift = 1,
            _ => (),
        }
    }

    /// A complete CSI sequence.
    pub(super) fn csi(&mut self, p: &Params, b: u8) {
        self.join_next = false;
        match (p.marker, b) {
            (b'?', b'h' | b'l') => {
                for i in 0..p.len {
                    self.private_mode(p.raw(i), b == b'h');
                }
                return;
            }
            (b'?', b'u') => {
                let flags = self.kitty_flags();
                self.reply(&format!("\x1b[?{flags}u"));
                return;
            }
            (b'?', b'n') => {
                if p.raw(0) == 6 {
                    self.cursor_report("?");
                }
                return;
            }
            (b'?', b'J' | b'K') => (),
            (b'?', b'p') if p.has_inter(b'$') => {
                let code = p.raw(0);
                let state = self.private_mode_state(code);
                self.reply(&format!("\x1b[?{code};{state}$y"));
                return;
            }
            (b'>', b'u') => {
                if self.kitty.len() < 64 {
                    self.kitty.push(p.raw(0) as u8 & 31);
                }
                return;
            }
            (b'<', b'u') => {
                let n = p.get(0, 1);
                let keep = self.kitty.len().saturating_sub(n);
                self.kitty.truncate(keep);
                return;
            }
            (b'=', b'u') => {
                let flags = p.raw(0) as u8 & 31;
                let mode = p.get(1, 1);
                if self.kitty.is_empty() {
                    self.kitty.push(0);
                }
                if let Some(top) = self.kitty.last_mut() {
                    *top = match mode {
                        2 => *top | flags,
                        3 => *top & !flags,
                        _ => flags,
                    };
                }
                return;
            }
            (b'>', b'c') => {
                self.reply("\x1b[>0;276;0c");
                return;
            }
            (b'>', b'q') => {
                self.reply("\x1bP>|rusty-gui\x1b\\");
                return;
            }
            (0, _) => (),
            _ => return,
        }
        if p.has_inter(b'$') && b == b'p' {
            let code = p.raw(0);
            let state = match code {
                4 => u8::from(!self.modes.insert) + 1,
                20 => u8::from(!self.modes.newline) + 1,
                _ => 0,
            };
            self.reply(&format!("\x1b[{code};{state}$y"));
            return;
        }
        if p.has_inter(b' ') && b == b'q' {
            let n = p.raw(0);
            self.style = match n {
                3 | 4 => CursorStyle::Underline,
                5 | 6 => CursorStyle::Bar,
                _ => CursorStyle::Block,
            };
            self.modes.cursor_blink = n == 0 || n % 2 == 1;
            return;
        }
        if p.has_inter(b'!') && b == b'p' {
            self.soft_reset();
            return;
        }
        if p.inter_len > 0 {
            return;
        }
        let n = p.get(0, 1);
        let second = p.get(1, 1);
        let (x, y) = (self.screen.x, self.screen.y);
        match b {
            b'A' => {
                let (lo, _) = self.vertical_bounds();
                let lo = if y >= lo { lo } else { 0 };
                self.screen.goto(x, y.saturating_sub(n).max(lo));
            }
            b'B' | b'e' => {
                let (_, hi) = self.vertical_bounds();
                let hi = if y <= hi { hi } else { self.rows() - 1 };
                self.screen.goto(x, (y + n).min(hi));
            }
            b'C' | b'a' => self.screen.goto(x + n, y),
            b'D' => self.screen.goto(x.saturating_sub(n), y),
            b'E' => self.screen.goto(0, y + n),
            b'F' => self.screen.goto(0, y.saturating_sub(n)),
            b'G' | b'`' => self.screen.goto(n - 1, y),
            b'd' => self.goto_origin(x, n - 1),
            b'H' | b'f' => self.goto_origin(second - 1, n - 1),
            b'I' => self.tab_forward(n),
            b'Z' => self.tab_back(n),
            b'g' => {
                let s = &mut self.screen;
                match p.raw(0) {
                    0 => s.tabs[s.x] = false,
                    3 => s.tabs.fill(false),
                    _ => (),
                }
            }
            b's' => self.save_cursor(),
            b'u' => self.restore_cursor(),
            b'm' => self.sgr(p),
            b'r' => {
                let rows = self.rows();
                let end = p.get(1, rows);
                let top = n;
                if top < end && end <= rows {
                    self.screen.top = top - 1;
                    self.screen.bottom = end - 1;
                    self.goto_origin(0, 0);
                }
            }
            b'J' => {
                let mode = p.raw(0);
                if mode == 3 {
                    self.history.clear();
                } else {
                    self.erase_display(mode);
                }
            }
            b'K' => self.erase_line(p.raw(0)),
            b'L' | b'M' => {
                let s = &self.screen;
                if (s.top..=s.bottom).contains(&y) {
                    self.screen.x = 0;
                    self.screen.pending = false;
                    if b == b'L' {
                        self.scroll_down(y, n);
                    } else {
                        self.scroll_up(y, n, false);
                    }
                }
            }
            b'S' => {
                let top = self.screen.top;
                self.scroll_up(top, n, true);
            }
            b'T' => {
                let top = self.screen.top;
                self.scroll_down(top, n);
            }
            b'P' | b'@' | b'X' => self.edit_chars(b, n),
            b'b' => {
                // REP: repeat the last printed character.
                let s = &self.screen;
                let px = if s.pending {
                    s.x
                } else {
                    s.x.saturating_sub(1)
                };
                let cell = s.rows[s.y].cells[px];
                if cell.ch != ' ' || cell.cluster != 0 {
                    let count = n.min(self.cols() * self.rows()).min(self.rep_budget);
                    self.rep_budget -= count;
                    for _ in 0..count {
                        self.print(cell.ch);
                    }
                }
            }
            b'h' | b'l' => {
                for i in 0..p.len {
                    match p.raw(i) {
                        4 => self.modes.insert = b == b'h',
                        20 => self.modes.newline = b == b'h',
                        _ => (),
                    }
                }
            }
            b'c' => self.reply("\x1b[?62;22c"),
            b'n' => match p.raw(0) {
                5 => self.reply("\x1b[0n"),
                6 => self.cursor_report(""),
                _ => (),
            },
            b't' if p.raw(0) == 18 || p.raw(0) == 19 => {
                let (c, r) = (self.cols(), self.rows());
                self.reply(&format!("\x1b[8;{r};{c}t"));
            }
            _ => (),
        }
    }

    fn cursor_report(&mut self, prefix: &str) {
        let s = &self.screen;
        let row = if self.modes.origin {
            s.y.saturating_sub(s.top)
        } else {
            s.y
        };
        let msg = format!("\x1b[{prefix}{};{}R", row + 1, s.x + 1);
        self.reply(&msg);
    }

    fn edit_chars(&mut self, b: u8, n: usize) {
        let s = &mut self.screen;
        s.pending = false;
        let blank = s.blank();
        let (x, y) = (s.x, s.y);
        let row = &mut s.rows[y];
        // Splitting a wide character blanks both halves.
        if row.cells[x].width == 0 && x > 0 {
            row.cells[x - 1] = blank;
            row.cells[x] = blank;
        }
        let cells = &mut row.cells[x..];
        let len = cells.len();
        let count = n.min(len);
        match b {
            b'P' => {
                cells.rotate_left(count);
                cells[len - count..].fill(blank);
            }
            b'@' => {
                cells.rotate_right(count);
                cells[..count].fill(blank);
            }
            _ => cells[..count].fill(blank),
        }
        // A wide character cut at the right edge of the edit leaves an orphan half.
        for i in 0..row.cells.len() {
            let w = row.cells[i].width;
            if (w == 2 && row.cells.get(i + 1).is_none_or(|c| c.width != 0))
                || (w == 0 && (i == 0 || row.cells[i - 1].width != 2))
            {
                row.cells[i] = blank;
            }
        }
        row.wrapped = false;
        self.mark(y);
    }

    fn erase_display(&mut self, mode: u32) {
        let s = &mut self.screen;
        s.pending = false;
        let blank = s.blank();
        let (x, y) = (s.x, s.y);
        let rows = s.rows.len();
        let clear = |row: &mut super::grid::Row, from: usize, to: usize| {
            let to = to.min(row.cells.len());
            row.cells[from.min(to)..to].fill(blank);
            if to == row.cells.len() || from == 0 {
                row.wrapped = false;
                row.pad = false;
            }
        };
        match mode {
            0 => {
                let cols = s.cols;
                clear(&mut s.rows[y], x, cols);
                for row in s.rows.iter_mut().take(rows).skip(y + 1) {
                    clear(row, 0, cols);
                }
            }
            1 => {
                let cols = s.cols;
                for row in s.rows.iter_mut().take(y) {
                    clear(row, 0, cols);
                }
                clear(&mut s.rows[y], 0, x + 1);
            }
            2 => {
                for r in 0..rows {
                    clear(&mut s.rows[r], 0, s.cols);
                }
            }
            _ => return,
        }
        self.fix_orphans();
        self.mark_all();
    }
    fn erase_line(&mut self, mode: u32) {
        let s = &mut self.screen;
        s.pending = false;
        let blank = s.blank();
        let (x, y) = (s.x, s.y);
        let row = &mut s.rows[y];
        let n = row.cells.len();
        match mode {
            0 => row.cells[x..].fill(blank),
            1 => row.cells[..=x.min(n - 1)].fill(blank),
            2 => row.cells.fill(blank),
            _ => return,
        }
        if mode != 1 {
            row.wrapped = false;
            row.pad = false;
        }
        self.fix_orphans_row(y);
        self.mark(y);
    }
    fn fix_orphans(&mut self) {
        for y in 0..self.rows() {
            self.fix_orphans_row(y);
        }
    }
    pub(super) fn fix_orphans_row(&mut self, y: usize) {
        let blank = self.screen.blank();
        let row = &mut self.screen.rows[y];
        for i in 0..row.cells.len() {
            let w = row.cells[i].width;
            if (w == 2 && row.cells.get(i + 1).is_none_or(|c| c.width != 0))
                || (w == 0 && (i == 0 || row.cells[i - 1].width != 2))
            {
                row.cells[i] = blank;
            }
        }
    }

    fn soft_reset(&mut self) {
        self.modes = Modes {
            alt_scroll: self.modes.alt_scroll,
            mouse: self.modes.mouse,
            mouse_encoding: self.modes.mouse_encoding,
            bracketed_paste: self.modes.bracketed_paste,
            focus_events: self.modes.focus_events,
            ..Modes::default()
        };
        self.style = CursorStyle::default();
        let s = &mut self.screen;
        s.top = 0;
        s.bottom = s.rows.len() - 1;
        s.pen = Cell::default();
        s.sets = [false; 2];
        s.shift = 0;
        s.pending = false;
        self.link = 0;
        self.save_cursor();
    }

    fn private_mode(&mut self, code: u32, on: bool) {
        match code {
            1 => self.modes.app_cursor = on,
            5 => {
                self.modes.reverse_video = on;
                self.mark_all();
            }
            6 => {
                self.modes.origin = on;
                self.goto_origin(0, 0);
            }
            7 => self.modes.autowrap = on,
            12 => self.modes.cursor_blink = on,
            25 => self.modes.cursor_visible = on,
            47 | 1047 => {
                if on {
                    self.enter_alternate(false);
                } else {
                    self.leave_alternate(false);
                }
            }
            1048 => {
                if on {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            1049 => {
                if on {
                    self.enter_alternate(true);
                } else {
                    self.leave_alternate(true);
                }
            }
            66 => self.modes.app_keypad = on,
            1000 | 1002 | 1003 => {
                let mode = match code {
                    1000 => MouseMode::Press,
                    1002 => MouseMode::Drag,
                    _ => MouseMode::Motion,
                };
                if on {
                    self.modes.mouse = mode;
                } else if self.modes.mouse == mode {
                    self.modes.mouse = MouseMode::None;
                }
            }
            1004 => self.modes.focus_events = on,
            1005 | 1006 | 1015 => {
                let wanted = match code {
                    1005 => MouseEncoding::Utf8,
                    1006 => MouseEncoding::Sgr,
                    _ => MouseEncoding::Urxvt,
                };
                // The encodings are mutually exclusive: resetting one the program is not
                // using leaves the active one alone.
                if on {
                    self.modes.mouse_encoding = wanted;
                } else if self.modes.mouse_encoding == wanted {
                    self.modes.mouse_encoding = MouseEncoding::Legacy;
                }
            }
            1007 => self.modes.alt_scroll = on,
            WINDOWS_CONSOLE => self.windows_console = on,
            2004 => self.modes.bracketed_paste = on,
            2026 => self.begin_sync(on),
            _ => (),
        }
    }

    /// DECRQM value: 0 unknown, 1 set, 2 reset, 4 permanently reset.
    fn private_mode_state(&self, code: u32) -> u8 {
        let m = &self.modes;
        let flag = |v: bool| if v { 1 } else { 2 };
        match code {
            1 => flag(m.app_cursor),
            5 => flag(m.reverse_video),
            6 => flag(m.origin),
            7 => flag(m.autowrap),
            12 => flag(m.cursor_blink),
            25 => flag(m.cursor_visible),
            47 | 1047 | 1049 => flag(self.is_alternate()),
            66 => flag(m.app_keypad),
            1000 => flag(m.mouse == MouseMode::Press),
            1002 => flag(m.mouse == MouseMode::Drag),
            1003 => flag(m.mouse == MouseMode::Motion),
            1004 => flag(m.focus_events),
            1005 => flag(m.mouse_encoding == MouseEncoding::Utf8),
            1006 => flag(m.mouse_encoding == MouseEncoding::Sgr),
            1015 => flag(m.mouse_encoding == MouseEncoding::Urxvt),
            1007 => flag(m.alt_scroll),
            2004 => flag(m.bracketed_paste),
            2026 => flag(m.sync_output),
            3 | 2027 => 4,
            _ => 0,
        }
    }

    fn sgr(&mut self, p: &Params) {
        let pen = &mut self.screen.pen;
        let mut i = 0;
        while i < p.len {
            let code = p.raw(i);
            i += 1;
            match code {
                0 => *pen = Cell::default(),
                1 => pen.flags.bold = true,
                2 => pen.flags.dim = true,
                3 => pen.flags.italic = true,
                4 => {
                    // 4:0 turns underline off; other sub-styles are drawn as a plain underline.
                    pen.flags.underline = !(i < p.len && p.colon[i] && p.values[i] == 0);
                    while i < p.len && p.colon[i] {
                        i += 1;
                    }
                }
                5 | 6 => pen.flags.blink = true,
                7 => pen.flags.inverse = true,
                8 => pen.flags.hidden = true,
                9 => pen.flags.strike = true,
                21 => pen.flags.underline = true,
                22 => {
                    pen.flags.bold = false;
                    pen.flags.dim = false;
                }
                23 => pen.flags.italic = false,
                24 => pen.flags.underline = false,
                25 => pen.flags.blink = false,
                27 => pen.flags.inverse = false,
                28 => pen.flags.hidden = false,
                29 => pen.flags.strike = false,
                30..=37 => pen.fg = TermColor::Ansi((code - 30) as u8),
                40..=47 => pen.bg = TermColor::Ansi((code - 40) as u8),
                90..=97 => pen.fg = TermColor::Ansi((code - 90 + 8) as u8),
                100..=107 => pen.bg = TermColor::Ansi((code - 100 + 8) as u8),
                39 => pen.fg = TermColor::Default,
                49 => pen.bg = TermColor::Default,
                38 | 48 | 58 => {
                    if let Some(color) = extended_color(p, &mut i) {
                        match code {
                            38 => pen.fg = color,
                            48 => pen.bg = color,
                            _ => (),
                        }
                    }
                }
                59 => (),
                _ => (),
            }
        }
    }

    /// A complete OSC string (without its introducer and terminator).
    /// Device control strings. Only DECRQSS (`DCS $ q Pt ST`) is answered; everything else
    /// is ignored.
    pub(super) fn dcs(&mut self, data: &[u8]) {
        let Some(request) = data.strip_prefix(b"$q") else {
            return;
        };
        let body = match request {
            b"m" => format!("{}m", self.sgr_report()),
            b"r" => format!("{};{}r", self.screen.top + 1, self.screen.bottom + 1),
            b" q" => {
                let base = match self.style {
                    CursorStyle::Block => 2,
                    CursorStyle::Underline => 4,
                    CursorStyle::Bar => 6,
                };
                format!("{} q", base - u8::from(self.modes.cursor_blink))
            }
            _ => {
                self.reply("\x1bP0$r\x1b\\");
                return;
            }
        };
        self.reply(&format!("\x1bP1$r{body}\x1b\\"));
    }

    fn sgr_report(&self) -> String {
        let pen = &self.screen.pen;
        let mut out = String::from("0");
        for (on, code) in [
            (pen.flags.bold, "1"),
            (pen.flags.dim, "2"),
            (pen.flags.italic, "3"),
            (pen.flags.underline, "4"),
            (pen.flags.blink, "5"),
            (pen.flags.inverse, "7"),
            (pen.flags.hidden, "8"),
            (pen.flags.strike, "9"),
        ] {
            if on {
                out.push(';');
                out.push_str(code);
            }
        }
        for (color, base, ext) in [(pen.fg, 30, 38), (pen.bg, 40, 48)] {
            match color {
                TermColor::Default => (),
                TermColor::Ansi(n) if n < 8 => out.push_str(&format!(";{}", base + u32::from(n))),
                TermColor::Ansi(n) => out.push_str(&format!(";{}", base + 52 + u32::from(n))),
                TermColor::Indexed(n) => out.push_str(&format!(";{ext};5;{n}")),
                TermColor::Rgb(r, g, b) => out.push_str(&format!(";{ext};2;{r};{g};{b}")),
            }
        }
        out
    }

    pub(super) fn osc(&mut self, data: &[u8], bel: bool) {
        let Some(split) = data.iter().position(|&b| b == b';') else {
            return;
        };
        let (code, rest) = (&data[..split], &data[split + 1..]);
        let Some(code) = std::str::from_utf8(code)
            .ok()
            .and_then(|c| c.parse::<u32>().ok())
        else {
            return;
        };
        let end = if bel { "\x07" } else { "\x1b\\" };
        // Titles, paths and link targets never carry control characters, C1 included.
        let text: String = String::from_utf8_lossy(rest)
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        match code {
            0 | 2 => self.set_title(text),
            4 => {
                let parts: Vec<&str> = text.split(';').collect();
                for pair in parts.chunks(2) {
                    let [idx, spec] = pair else { continue };
                    let Ok(idx) = idx.parse::<usize>() else {
                        continue;
                    };
                    if idx > 255 {
                        continue;
                    }
                    if *spec == "?" {
                        let (r, g, b) = self.palette_color(idx);
                        let msg = format!("\x1b]4;{idx};{}{end}", rgb_spec(r, g, b));
                        self.reply(&msg);
                    } else if let Some(c) = parse_color(spec) {
                        self.palette[idx] = Some(c);
                        self.mark_all();
                    }
                }
            }
            104 => {
                if text.is_empty() {
                    self.palette.iter_mut().for_each(|c| *c = None);
                } else {
                    for idx in text.split(';').filter_map(|s| s.parse::<usize>().ok()) {
                        if idx < 256 {
                            self.palette[idx] = None;
                        }
                    }
                }
                self.mark_all();
            }
            7 => {
                if let Some((host, path)) = file_url_path(&text) {
                    self.set_cwd(host, path);
                }
            }
            8 => {
                let uri = text.split_once(';').map_or("", |(_, uri)| uri);
                self.link = if uri.is_empty() {
                    0
                } else {
                    self.intern_link(uri)
                };
            }
            10..=12 if text == "?" => {
                let (r, g, b) = if code == 11 {
                    self.theme_bg
                } else {
                    self.theme_fg
                };
                let msg = format!("\x1b]{code};{}{end}", rgb_spec(r, g, b));
                self.reply(&msg);
            }
            52 => self.osc_clipboard(&text),
            _ => (),
        }
    }

    fn osc_clipboard(&mut self, text: &str) {
        let Some((_, data)) = text.split_once(';') else {
            return;
        };
        if data == "?" {
            if self.clipboard == ClipboardAccess::ReadWrite {
                self.push_event(TermEvent::ClipboardRead);
            }
            return;
        }
        if self.clipboard == ClipboardAccess::Deny {
            return;
        }
        let mut b64: String = data.chars().filter(|c| !c.is_whitespace()).collect();
        while b64.len() % 4 != 0 {
            b64.push('=');
        }
        if let Ok(bytes) = crate::ipc::base64_decode(&b64) {
            self.push_event(TermEvent::ClipboardWrite(
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
        }
    }

    /// Effective sRGB of palette slot `idx`: program override, theme ANSI colors, then the xterm cube.
    pub fn palette_color(&self, idx: usize) -> (u8, u8, u8) {
        if let Some(c) = self.palette[idx] {
            return c;
        }
        match idx {
            0..=15 => self.theme_ansi[idx],
            16..=231 => {
                let v = idx - 16;
                let level = |i: usize| if i == 0 { 0 } else { (55 + 40 * i) as u8 };
                (level(v / 36), level((v / 6) % 6), level(v % 6))
            }
            _ => {
                let v = (8 + (idx - 232) * 10) as u8;
                (v, v, v)
            }
        }
    }
}

/// Parse the arguments after SGR 38/48/58 (`;5;n`, `;2;r;g;b`, `:5:n`, `:2::r:g:b`).
fn extended_color(p: &Params, i: &mut usize) -> Option<TermColor> {
    let colon = *i < p.len && p.colon[*i];
    let next = |i: &mut usize| {
        let v = (*i < p.len).then(|| p.values[*i]);
        *i += 1;
        v
    };
    match next(i)? {
        5 => next(i).map(|n| TermColor::Indexed(n.min(255) as u8)),
        2 => {
            // `38:2::r:g:b` carries an empty color-space id before the channels.
            if colon && p.len.saturating_sub(*i) >= 4 {
                *i += 1;
            }
            let (r, g, b) = (next(i)?, next(i)?, next(i)?);
            Some(TermColor::Rgb(
                r.min(255) as u8,
                g.min(255) as u8,
                b.min(255) as u8,
            ))
        }
        _ => None,
    }
}

fn rgb_spec(r: u8, g: u8, b: u8) -> String {
    let wide = |v: u8| u16::from(v) * 257;
    format!("rgb:{:04x}/{:04x}/{:04x}", wide(r), wide(g), wide(b))
}

fn parse_color(spec: &str) -> Option<(u8, u8, u8)> {
    if let Some(hex) = spec.strip_prefix('#') {
        if !hex.is_ascii() || hex.is_empty() || hex.len() % 3 != 0 || hex.len() > 12 {
            return None;
        }
        let n = hex.len() / 3;
        let max = (1u32 << (4 * n as u32)) - 1;
        let ch = |i: usize| {
            let v = u32::from_str_radix(&hex[i * n..(i + 1) * n], 16).ok()?;
            Some((v * 255 / max) as u8)
        };
        return Some((ch(0)?, ch(1)?, ch(2)?));
    }
    let body = spec.strip_prefix("rgb:")?;
    let mut it = body.split('/').map(|h| {
        if h.is_empty() || h.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        let max = (1u32 << (4 * h.len() as u32)) - 1;
        Some((v * 255 / max) as u8)
    });
    Some((it.next()??, it.next()??, it.next()??))
}

/// Host and percent-decoded path of a `file://` URL. Paths that decode to control
/// characters or invalid UTF-8 are refused, as are hosts that are not a plain name.
fn file_url_path(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let odd = |c: char| c.is_whitespace() || c == '\\' || crate::untrusted::reorders_text(c);
    if host.contains(odd) {
        return None;
    }
    let bytes = path.as_bytes();
    let hex = |i: usize| char::from(bytes[i]).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(i + 1), hex(i + 2)) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let path = String::from_utf8(out).ok()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    Some((host.to_string(), path))
}
