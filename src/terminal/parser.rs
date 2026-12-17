//! Streaming decoder. String and parameter buffers stay bounded even if
//! a process never terminates its control sequence.
use super::TerminalState;

#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Text,
    Escape,
    Charset,
    Csi,
    Osc,
    IgnoreString,
}

#[derive(Default)]
pub(super) struct Parser {
    mode: Mode,
    escaped: bool,
    buffer: Vec<u8>,
    utf8: [u8; 4],
    len: usize,
}

impl Parser {
    pub(super) fn feed(&mut self, bytes: &[u8], grid: &mut TerminalState) {
        for &b in bytes {
            if matches!(self.mode, Mode::Osc | Mode::IgnoreString) {
                if (self.escaped && b == b'\\') || b == 7 || matches!(b, 24 | 26) {
                    if self.mode == Mode::Osc && !matches!(b, 24 | 26) {
                        if let [b'0' | b'2', b';', title @ ..] = self.buffer.as_slice() {
                            grid.set_title(String::from_utf8_lossy(title).into_owned());
                        }
                    }
                    self.mode = Mode::Text;
                } else if self.mode == Mode::Osc && b >= 32 {
                    if self.buffer.len() < 4096 {
                        self.buffer.push(b);
                    } else {
                        self.mode = Mode::IgnoreString;
                    }
                }
                self.escaped = b == 27;
                continue;
            }
            if self.len != 0 && b & 0xc0 != 0x80 {
                grid.print(char::REPLACEMENT_CHARACTER);
                self.len = 0;
            }
            match b {
                27 => self.mode = Mode::Escape,
                24 | 26 => self.mode = Mode::Text,
                0..=31 => grid.control(b),
                127 => (),
                _ => match self.mode {
                    Mode::Text => self.text(b, grid),
                    Mode::Charset => self.mode = Mode::Text,
                    Mode::Escape => {
                        self.buffer.clear();
                        self.escaped = false;
                        self.mode = match b {
                            b'[' => Mode::Csi,
                            b']' => Mode::Osc,
                            b'P' | b'_' | b'^' | b'X' => Mode::IgnoreString,
                            b'(' | b')' | b'*' | b'+' => Mode::Charset,
                            _ => {
                                grid.escape(b);
                                Mode::Text
                            }
                        };
                    }
                    Mode::Csi => {
                        if (0x40..=0x7e).contains(&b) {
                            self.mode = Mode::Text;
                            if self.buffer.len() <= 256 {
                                self.csi(b, grid);
                            }
                        } else if self.buffer.len() <= 256 {
                            self.buffer.push(b);
                        }
                    }
                    _ => (),
                },
            }
        }
    }

    fn text(&mut self, b: u8, grid: &mut TerminalState) {
        if b.is_ascii() {
            grid.print(char::from(b));
            return;
        }
        self.utf8[self.len] = b;
        self.len += 1;
        match std::str::from_utf8(&self.utf8[..self.len]) {
            Ok(s) => {
                if let Some(ch) = s.chars().next() {
                    grid.print(ch);
                }
            }
            Err(e) if e.error_len().is_none() => return,
            Err(_) => grid.print(char::REPLACEMENT_CHARACTER),
        }
        self.len = 0;
    }

    fn csi(&self, final_byte: u8, grid: &mut TerminalState) {
        let mut data = self.buffer.as_slice();
        let private = data.starts_with(b"?");
        if private {
            data = &data[1..];
        }
        if final_byte == b'q' {
            data = data.strip_suffix(b" ").unwrap_or(data);
        }
        let mut params = [0usize; 64];
        let mut i = 0;
        for &b in data {
            match b {
                b'0'..=b'9' => params[i] = (params[i] * 10 + usize::from(b - b'0')).min(65535),
                b';' if i + 1 < params.len() => i += 1,
                _ => return,
            }
        }
        grid.csi(private, &params[..=i], final_byte);
    }
}
