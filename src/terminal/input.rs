//! Encoding of keys, pointer events, focus changes and pasted text for the child program.
use super::grid::TerminalState;
use super::modes::{MouseEncoding, MouseMode};
use crate::{Key, Modifiers};

/// Function and editing keys arrive from the platform layers as private-use characters
/// (the macOS `NSFunctionKey` range: F1 is U+F704, Insert is U+F727).
const FUNCTION_BASE: u32 = 0xf704;
const INSERT: char = '\u{f727}';

/// xterm modifier parameter (1 + shift + 2·alt + 4·ctrl + 8·super), or 0 when none is held.
fn modifier_param(m: Modifiers) -> u32 {
    let bits = u32::from(m.shift)
        | u32::from(m.alt) << 1
        | u32::from(m.ctrl) << 2
        | u32::from(m.meta) << 3;
    if bits == 0 { 0 } else { bits + 1 }
}

fn csi_final(final_byte: char, m: u32, app_cursor: bool) -> Vec<u8> {
    if m != 0 {
        format!("\x1b[1;{m}{final_byte}").into_bytes()
    } else if app_cursor {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

fn tilde(n: u32, m: u32) -> Vec<u8> {
    if m != 0 {
        format!("\x1b[{n};{m}~").into_bytes()
    } else {
        format!("\x1b[{n}~").into_bytes()
    }
}

fn function_key(n: u32, m: u32) -> Option<Vec<u8>> {
    match n {
        1..=4 => {
            let f = ['P', 'Q', 'R', 'S'][n as usize - 1];
            Some(if m != 0 {
                format!("\x1b[1;{m}{f}").into_bytes()
            } else {
                format!("\x1bO{f}").into_bytes()
            })
        }
        5..=20 => {
            const CODES: [u32; 16] = [
                15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34,
            ];
            Some(tilde(CODES[n as usize - 5], m))
        }
        _ => None,
    }
}

fn control_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' | 'A'..='Z' => Some(c as u8 & 31),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(27),
        '\\' | '4' => Some(28),
        ']' | '5' => Some(29),
        '^' | '6' => Some(30),
        '_' | '7' | '/' | '-' => Some(31),
        '8' | '?' => Some(127),
        _ => None,
    }
}

/// Encode a logical key for a terminal in normal cursor-key mode with no kitty flags.
/// Printable input from a GUI comes through committed text instead of keydown.
#[must_use]
pub fn encode_key(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    encode(key, modifiers, false, 0)
}

/// SS3 final byte for a keypad key in application mode.
fn keypad_sequence(key: Key, mods: Modifiers) -> Option<Vec<u8>> {
    let final_byte = match key {
        Key::Enter => 'M',
        Key::Character(c) => match c {
            '0'..='9' => char::from(b'p' + (c as u8 - b'0')),
            '.' => 'n',
            ',' => 'l',
            '+' => 'k',
            '-' => 'm',
            '*' => 'j',
            '/' => 'o',
            '=' => 'X',
            _ => return None,
        },
        _ => return None,
    };
    let m = modifier_param(mods);
    Some(if m == 0 {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1bO{m}{final_byte}").into_bytes()
    })
}

fn encode(key: Key, mods: Modifiers, app_cursor: bool, kitty: u8) -> Option<Vec<u8>> {
    let m = modifier_param(mods);
    let disambiguate = kitty & 1 != 0;
    let kitty_u = |code: u32| format!("\x1b[{code};{m}u").into_bytes();
    let with_alt = |mut bytes: Vec<u8>| {
        if mods.alt {
            bytes.insert(0, 0x1b);
        }
        bytes
    };
    let out = match key {
        Key::ArrowUp => csi_final('A', m, app_cursor),
        Key::ArrowDown => csi_final('B', m, app_cursor),
        Key::ArrowRight => csi_final('C', m, app_cursor),
        Key::ArrowLeft => csi_final('D', m, app_cursor),
        Key::Home => csi_final('H', m, app_cursor),
        Key::End => csi_final('F', m, app_cursor),
        Key::PageUp => tilde(5, m),
        Key::PageDown => tilde(6, m),
        Key::Delete => tilde(3, m),
        Key::Escape if disambiguate => {
            if m == 0 {
                b"\x1b[27u".to_vec()
            } else {
                kitty_u(27)
            }
        }
        Key::Escape => with_alt(b"\x1b".to_vec()),
        Key::Enter if disambiguate && m != 0 => kitty_u(13),
        Key::Enter => with_alt(b"\r".to_vec()),
        Key::Tab if disambiguate && m != 0 => kitty_u(9),
        Key::Tab if mods.shift => with_alt(b"\x1b[Z".to_vec()),
        Key::Tab => with_alt(b"\t".to_vec()),
        Key::Backspace if disambiguate && m != 0 => kitty_u(127),
        Key::Backspace => with_alt(if mods.ctrl { vec![8] } else { vec![0x7f] }),
        Key::Character(INSERT) => tilde(2, m),
        Key::Character(c) if (FUNCTION_BASE..FUNCTION_BASE + 20).contains(&(c as u32)) => {
            function_key(c as u32 - FUNCTION_BASE + 1, m)?
        }
        Key::Character(c) if mods.meta => {
            if disambiguate {
                kitty_u(c.to_lowercase().next().map_or(c as u32, |l| l as u32))
            } else {
                return None;
            }
        }
        Key::Character(c) if mods.ctrl || mods.alt => {
            if disambiguate {
                kitty_u(c.to_lowercase().next().map_or(c as u32, |l| l as u32))
            } else if mods.ctrl {
                with_alt(vec![control_byte(c)?])
            } else {
                with_alt(c.to_string().into_bytes())
            }
        }
        Key::Character(c) if ('\u{e000}'..='\u{f8ff}').contains(&c) => return None,
        Key::Character(c) if c.is_control() => return None,
        Key::Character(c) => c.to_string().into_bytes(),
        Key::Unknown => return None,
    };
    Some(out)
}

/// A pointer event to report to the program, in 0-based cell coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseReport {
    /// Button: 0 left, 1 middle, 2 right; 64/65 for wheel up/down. `None` for motion with no button.
    pub button: Option<u8>,
    /// Column.
    pub col: usize,
    /// Row.
    pub row: usize,
    /// Modifier keys held.
    pub modifiers: Modifiers,
    /// Pointer moved (drag or hover) rather than changed button state.
    pub motion: bool,
    /// Button released.
    pub release: bool,
}

impl TerminalState {
    /// Encode a key using the program's cursor-key mode and kitty keyboard flags.
    #[must_use]
    pub fn encode_key(&self, key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
        self.encode_key_at(key, modifiers, false)
    }

    /// Like [`Self::encode_key`], with `keypad` set when the key is on the numeric keypad.
    /// In application keypad mode (DECKPAM) keypad digits, operators and Enter send
    /// `SS3` sequences (`ESC O p` ...) instead of their characters.
    #[must_use]
    pub fn encode_key_at(&self, key: Key, modifiers: Modifiers, keypad: bool) -> Option<Vec<u8>> {
        if keypad && self.modes.app_keypad && self.kitty_flags() & 1 == 0 {
            if let Some(bytes) = keypad_sequence(key, modifiers) {
                return Some(bytes);
            }
        }
        encode(key, modifiers, self.modes.app_cursor, self.kitty_flags())
    }

    /// Encode a pointer event, or `None` when the program has not asked for it.
    #[must_use]
    pub fn encode_mouse(&self, r: MouseReport) -> Option<Vec<u8>> {
        let wheel = matches!(r.button, Some(64 | 65));
        match self.modes.mouse {
            MouseMode::None => return None,
            MouseMode::Press if r.motion => return None,
            MouseMode::Drag if r.motion && r.button.is_none() => return None,
            _ => (),
        }
        if wheel && (r.release || r.motion) {
            return None;
        }
        let mut cb = u32::from(r.button.unwrap_or(3));
        cb |= u32::from(r.modifiers.shift) << 2
            | u32::from(r.modifiers.alt) << 3
            | u32::from(r.modifiers.ctrl) << 4;
        if r.motion {
            cb |= 32;
        }
        match self.modes.mouse_encoding {
            MouseEncoding::Sgr => Some(
                format!(
                    "\x1b[<{cb};{};{}{}",
                    r.col + 1,
                    r.row + 1,
                    if r.release { 'm' } else { 'M' }
                )
                .into_bytes(),
            ),
            MouseEncoding::Urxvt => {
                if r.release && !wheel {
                    cb = (cb & !3) | 3;
                }
                Some(format!("\x1b[{};{};{}M", cb + 32, r.col + 1, r.row + 1).into_bytes())
            }
            MouseEncoding::Utf8 => {
                if r.release && !wheel {
                    cb = (cb & !3) | 3;
                }
                let mut out = b"\x1b[M".to_vec();
                for v in [cb + 32, r.col as u32 + 33, r.row as u32 + 33] {
                    // Two-byte UTF-8 reaches 2047; larger coordinates cannot be reported.
                    let c = char::from_u32(v).filter(|_| v <= 0x7ff)?;
                    out.extend_from_slice(c.to_string().as_bytes());
                }
                Some(out)
            }
            MouseEncoding::Legacy => {
                if r.release && !wheel {
                    cb = (cb & !3) | 3;
                }
                if r.col + 33 > 255 || r.row + 33 > 255 {
                    return None;
                }
                Some(vec![
                    0x1b,
                    b'[',
                    b'M',
                    (cb + 32) as u8,
                    (r.col + 33) as u8,
                    (r.row + 33) as u8,
                ])
            }
        }
    }

    /// Focus-change report (`CSI I` / `CSI O`) when the program enabled mode 1004.
    #[must_use]
    pub fn encode_focus(&self, focused: bool) -> Option<Vec<u8>> {
        self.modes.focus_events.then(|| {
            if focused {
                b"\x1b[I".to_vec()
            } else {
                b"\x1b[O".to_vec()
            }
        })
    }

    /// Bytes to send for pasted `text`: bracketed when the program asked for it, otherwise
    /// with newlines as CR. Control characters other than tab and line breaks are removed in
    /// both cases, so a paste cannot end the bracket early or interrupt the line editor.
    #[must_use]
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        let clean: String = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
            .collect();
        if self.modes.bracketed_paste {
            format!("\x1b[200~{clean}\x1b[201~").into_bytes()
        } else {
            clean.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
        }
    }

    /// Cursor keys the wheel sends on the alternate screen when no mouse mode is active (1007).
    #[must_use]
    pub fn encode_wheel_as_keys(&self, up: bool, lines: usize) -> Option<Vec<u8>> {
        if !self.is_alternate() || !self.modes.alt_scroll || self.modes.mouse != MouseMode::None {
            return None;
        }
        let seq = match (up, self.modes.app_cursor) {
            (true, true) => "\x1bOA",
            (true, false) => "\x1b[A",
            (false, true) => "\x1bOB",
            (false, false) => "\x1b[B",
        };
        Some(seq.repeat(lines).into_bytes())
    }
}
