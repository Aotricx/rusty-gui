//! Streaming byte decoder. Strings and parameter lists stay bounded even if a process
//! never terminates its control sequence.
use super::TerminalState;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Ground,
    Escape,
    EscapeInter,
    Csi,
    Osc,
    /// DCS payload, buffered (bounded) for DECRQSS.
    Dcs,
    /// SOS, SOS, PM and APC payloads are skipped up to their terminator.
    Ignore,
}

const MAX_PARAMS: usize = 32;
const OSC_LIMIT: usize = 4096;
const OSC_CLIPBOARD_LIMIT: usize = 1 << 20;

/// CSI parameters: values, colon-separated sub-parameter flags, private marker, intermediates.
#[derive(Clone, Copy)]
pub(super) struct Params {
    pub values: [u32; MAX_PARAMS],
    /// `colon[i]` is true when value `i` was separated from `i - 1` by a colon.
    pub colon: [bool; MAX_PARAMS],
    pub len: usize,
    pub marker: u8,
    pub inter: [u8; 2],
    pub inter_len: usize,
}
impl Default for Params {
    fn default() -> Self {
        Self {
            values: [0; MAX_PARAMS],
            colon: [false; MAX_PARAMS],
            len: 1,
            marker: 0,
            inter: [0; 2],
            inter_len: 0,
        }
    }
}
impl Params {
    /// Parameter `i`, or `default` when absent or zero.
    pub fn get(&self, i: usize, default: usize) -> usize {
        match self.values.get(i) {
            Some(&v) if i < self.len && v != 0 => v as usize,
            _ => default,
        }
    }
    /// Parameter `i` exactly as sent (absent is 0).
    pub fn raw(&self, i: usize) -> u32 {
        if i < self.len { self.values[i] } else { 0 }
    }
    pub fn has_inter(&self, b: u8) -> bool {
        self.inter[..self.inter_len].contains(&b)
    }
}

#[derive(Default)]
pub(super) struct Parser {
    mode: Mode,
    escaped: bool,
    params: Params,
    inter: Vec<u8>,
    buffer: Vec<u8>,
    overflow: bool,
    utf8: [u8; 4],
    len: usize,
}

impl Parser {
    pub(super) fn feed(&mut self, bytes: &[u8], t: &mut TerminalState) {
        let mut i = 0;
        while i < bytes.len() {
            if self.mode == Mode::Ground && self.len == 0 {
                // Fast path: a run of printable ASCII.
                let start = i;
                while i < bytes.len() && (0x20..0x7f).contains(&bytes[i]) {
                    t.print(char::from(bytes[i]));
                    i += 1;
                }
                if i > start {
                    continue;
                }
            }
            t.feed_pos = i;
            self.byte(bytes[i], t);
            i += 1;
        }
    }

    /// The bytes that bring a new parser to this one's state: an unfinished sequence or
    /// character. Bounded by the string limits.
    pub(super) fn pending(&self) -> Vec<u8> {
        let p = &self.params;
        let string = |introducer: u8| {
            let mut out = vec![0x1b, introducer];
            out.extend_from_slice(&self.buffer);
            out
        };
        let mut out = match self.mode {
            Mode::Ground => return self.utf8[..self.len].to_vec(),
            Mode::Escape => vec![0x1b],
            Mode::EscapeInter => {
                let mut out = vec![0x1b];
                out.extend_from_slice(&self.inter);
                out
            }
            // A sequence already given up on only needs to be swallowed.
            Mode::Csi if self.overflow => return b"\x1b[<<".to_vec(),
            Mode::Csi => {
                let mut out = b"\x1b[".to_vec();
                if p.marker != 0 {
                    out.push(p.marker);
                }
                for i in 0..p.len.min(MAX_PARAMS) {
                    if i > 0 {
                        out.push(if p.colon[i] { b':' } else { b';' });
                    }
                    if p.values[i] != 0 {
                        out.extend_from_slice(p.values[i].to_string().as_bytes());
                    }
                }
                out.extend_from_slice(&p.inter[..p.inter_len]);
                return out;
            }
            Mode::Osc | Mode::Dcs if self.overflow => vec![0x1b, b'_'],
            Mode::Osc => string(b']'),
            Mode::Dcs => string(b'P'),
            Mode::Ignore => vec![0x1b, b'_'],
        };
        if self.escaped && matches!(self.mode, Mode::Osc | Mode::Dcs | Mode::Ignore) {
            out.push(0x1b);
        }
        out
    }

    fn byte(&mut self, b: u8, t: &mut TerminalState) {
        if matches!(self.mode, Mode::Osc | Mode::Dcs | Mode::Ignore) {
            self.string_byte(b, t);
            return;
        }
        if self.len != 0 && b & 0xc0 != 0x80 {
            t.print(char::REPLACEMENT_CHARACTER);
            self.len = 0;
        }
        match b {
            0x1b => {
                self.mode = Mode::Escape;
                self.inter.clear();
            }
            0x18 | 0x1a => self.mode = Mode::Ground,
            0..=0x1f => t.control(b),
            0x7f => (),
            _ => match self.mode {
                Mode::Ground => self.text(b, t),
                Mode::Escape | Mode::EscapeInter => self.escape(b, t),
                Mode::Csi => self.csi_byte(b, t),
                _ => (),
            },
        }
    }

    fn escape(&mut self, b: u8, t: &mut TerminalState) {
        match b {
            0x20..=0x2f => {
                if self.inter.len() < 4 {
                    self.inter.push(b);
                }
                self.mode = Mode::EscapeInter;
            }
            b'[' if self.inter.is_empty() => {
                self.params = Params::default();
                self.mode = Mode::Csi;
                self.overflow = false;
            }
            b']' if self.inter.is_empty() => {
                self.buffer.clear();
                self.escaped = false;
                self.overflow = false;
                self.mode = Mode::Osc;
            }
            b'P' if self.inter.is_empty() => {
                self.buffer.clear();
                self.escaped = false;
                self.overflow = false;
                self.mode = Mode::Dcs;
            }
            b'_' | b'^' | b'X' if self.inter.is_empty() => {
                self.escaped = false;
                self.mode = Mode::Ignore;
            }
            _ => {
                t.escape(&self.inter, b);
                self.mode = Mode::Ground;
            }
        }
    }

    fn csi_byte(&mut self, b: u8, t: &mut TerminalState) {
        let p = &mut self.params;
        match b {
            b'0'..=b'9' => {
                if p.len <= MAX_PARAMS {
                    let v = &mut p.values[p.len - 1];
                    *v = (*v * 10 + u32::from(b - b'0')).min(65535);
                }
            }
            b';' | b':' => {
                if p.len < MAX_PARAMS {
                    p.colon[p.len] = b == b':';
                    p.len += 1;
                } else {
                    self.overflow = true;
                }
            }
            b'<'..=b'?' => {
                if p.len == 1 && p.values[0] == 0 && p.marker == 0 {
                    p.marker = b;
                } else {
                    self.overflow = true;
                }
            }
            0x20..=0x2f => {
                if p.inter_len < 2 {
                    p.inter[p.inter_len] = b;
                    p.inter_len += 1;
                } else {
                    self.overflow = true;
                }
            }
            0x40..=0x7e => {
                self.mode = Mode::Ground;
                if !self.overflow {
                    t.csi(&self.params, b);
                }
            }
            _ => self.overflow = true,
        }
    }

    fn string_byte(&mut self, b: u8, t: &mut TerminalState) {
        let end = (self.escaped && b == b'\\') || b == 7 || matches!(b, 0x18 | 0x1a);
        if end {
            if self.mode == Mode::Osc && !matches!(b, 0x18 | 0x1a) && !self.overflow {
                let buf = std::mem::take(&mut self.buffer);
                t.osc(&buf, b == 7);
                self.buffer = buf;
            }
            if self.mode == Mode::Dcs && !matches!(b, 0x18 | 0x1a) && !self.overflow {
                let buf = std::mem::take(&mut self.buffer);
                t.dcs(&buf);
                self.buffer = buf;
            }
            self.mode = Mode::Ground;
            self.escaped = false;
            return;
        }
        if self.escaped && b != b'\\' && matches!(self.mode, Mode::Osc | Mode::Dcs) {
            // ESC inside a string that is not ST aborts it and starts a new sequence.
            self.mode = Mode::Escape;
            self.inter.clear();
            self.escaped = false;
            self.escape(b, t);
            return;
        }
        if self.mode == Mode::Osc && b >= 0x20 {
            let limit = if self.buffer.starts_with(b"52;") {
                OSC_CLIPBOARD_LIMIT
            } else {
                OSC_LIMIT
            };
            if self.buffer.len() < limit {
                self.buffer.push(b);
            } else {
                self.overflow = true;
            }
        }
        if self.mode == Mode::Dcs && b >= 0x20 {
            if self.buffer.len() < 64 {
                self.buffer.push(b);
            } else {
                self.overflow = true;
            }
        }
        self.escaped = b == 0x1b;
    }

    fn text(&mut self, b: u8, t: &mut TerminalState) {
        if b.is_ascii() {
            t.print(char::from(b));
            return;
        }
        if self.len == 0 && !matches!(b, 0xc2..=0xf4) {
            t.print(char::REPLACEMENT_CHARACTER);
            return;
        }
        self.utf8[self.len] = b;
        self.len += 1;
        match std::str::from_utf8(&self.utf8[..self.len]) {
            Ok(s) => {
                if let Some(ch) = s.chars().next() {
                    t.print(ch);
                }
            }
            Err(e) if e.error_len().is_none() => return,
            Err(_) => t.print(char::REPLACEMENT_CHARACTER),
        }
        self.len = 0;
    }
}
