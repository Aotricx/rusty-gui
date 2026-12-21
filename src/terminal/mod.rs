//! Pure-Rust terminal emulator (VT220/xterm subset used by shells, editors and agent CLIs),
//! cell grid with reflowing scrollback, search and selection helpers, state snapshots, and
//! the PTY bridge.

pub mod grid;
mod handler;
mod input;
#[cfg(any(unix, windows))]
mod input_queue;
mod modes;
mod parser;
pub mod pty;
mod select;
mod snapshot;
pub mod width;

pub use grid::{Cell, CellFlags, CursorStyle, TermColor, TermEvent, TerminalGrid, TerminalState};
pub use input::{MouseReport, encode_key};
pub use modes::{ClipboardAccess, Modes, MouseEncoding, MouseMode};
#[cfg(windows)]
pub use pty::ConPty;
#[cfg(any(unix, windows))]
pub use pty::NativePty;
#[cfg(unix)]
pub use pty::PosixPty;
pub use pty::{MemoryPty, OUTPUT_QUEUE_BYTES, Pty, PtyCommand, PtyExit, PtySignal, PtyWaker};
pub use select::{Link, LinkKind, Match, Selection, SelectionKind};
pub use snapshot::Snapshot;
