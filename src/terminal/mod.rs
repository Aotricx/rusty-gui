//! Pure-Rust VT100/ANSI/TrueColor terminal emulator, cell grid, and POSIX PTY bridge.

pub mod grid;
mod parser;
pub mod pty;

pub use grid::{Cell, CellFlags, CursorStyle, TermColor, TerminalGrid, TerminalState};
#[cfg(windows)]
pub use pty::ConPty;
#[cfg(unix)]
pub use pty::PosixPty;
pub use pty::{
    MemoryPty, NativePty, OUTPUT_QUEUE_BYTES, Pty, PtyCommand, PtyExit, PtySignal, PtyWaker,
};

use crate::{Key, Modifiers};

/// Encode a logical key for a terminal in normal cursor-key mode.
/// Printable input from a GUI comes through committed text instead of keydown.
pub fn encode_key(key: Key, modifiers: Modifiers) -> Option<Vec<u8>> {
    let seq = match key {
        Key::ArrowUp => "\x1b[A",
        Key::ArrowDown => "\x1b[B",
        Key::ArrowRight => "\x1b[C",
        Key::ArrowLeft => "\x1b[D",
        Key::Home => "\x1b[H",
        Key::End => "\x1b[F",
        Key::PageUp => "\x1b[5~",
        Key::PageDown => "\x1b[6~",
        Key::Backspace => "\x7f",
        Key::Delete => "\x1b[3~",
        Key::Enter => "\r",
        Key::Tab if modifiers.shift => "\x1b[Z",
        Key::Tab => "\t",
        Key::Escape => "\x1b",
        Key::Character(c) if modifiers.ctrl && c.is_ascii_alphabetic() => {
            return Some(vec![c as u8 & 31]);
        }
        Key::Character(c) if !modifiers.meta && !modifiers.ctrl => {
            return Some(c.to_string().into_bytes());
        }
        _ => return None,
    };
    Some(seq.as_bytes().to_vec())
}
