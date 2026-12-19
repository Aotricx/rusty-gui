//! Terminal mode flags reported to and toggled by programs.

/// Which pointer events a program wants reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseMode {
    /// No reporting; the terminal handles the pointer itself.
    #[default]
    None,
    /// Button press and release (1000).
    Press,
    /// Press, release and motion while a button is held (1002).
    Drag,
    /// All motion (1003).
    Motion,
}

/// Byte encoding of reported pointer events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseEncoding {
    /// Legacy `CSI M` with one byte per field (coordinates up to 223).
    #[default]
    Legacy,
    /// SGR extended (1006): `CSI < b ; x ; y M/m`.
    Sgr,
    /// UTF-8 extended (1005): the legacy layout with each field as a UTF-8 character.
    Utf8,
    /// urxvt extended (1015): decimal `CSI b ; x ; y M`, releases reported as button 3.
    Urxvt,
}

/// Which OSC 52 clipboard operations a program may perform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardAccess {
    /// Ignore all OSC 52 requests.
    #[default]
    Deny,
    /// Programs may set the clipboard but not read it.
    WriteOnly,
    /// Programs may set and read the clipboard.
    ReadWrite,
}

/// DEC/ANSI modes that influence emulation, input encoding and painting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    /// Application cursor keys (DECCKM, 1).
    pub app_cursor: bool,
    /// Application keypad (DECKPAM, `ESC =`).
    pub app_keypad: bool,
    /// Reverse video screen (DECSCNM, 5).
    pub reverse_video: bool,
    /// Origin mode (DECOM, 6): cursor addressing is relative to the scroll region.
    pub origin: bool,
    /// Automatic wrap at the right margin (DECAWM, 7).
    pub autowrap: bool,
    /// Insert mode (IRM, ANSI 4).
    pub insert: bool,
    /// Line feed also returns the carriage (LNM, ANSI 20).
    pub newline: bool,
    /// Cursor blink (12).
    pub cursor_blink: bool,
    /// Cursor visible (DECTCEM, 25).
    pub cursor_visible: bool,
    /// Pointer reporting level (1000/1002/1003).
    pub mouse: MouseMode,
    /// Pointer report encoding (1006).
    pub mouse_encoding: MouseEncoding,
    /// Report focus changes (1004).
    pub focus_events: bool,
    /// Wheel scrolls the alternate screen with cursor keys (1007).
    pub alt_scroll: bool,
    /// Bracketed paste (2004).
    pub bracketed_paste: bool,
    /// Synchronized output pending (2026).
    pub sync_output: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            app_cursor: false,
            app_keypad: false,
            reverse_video: false,
            origin: false,
            autowrap: true,
            insert: false,
            newline: false,
            cursor_blink: true,
            cursor_visible: true,
            mouse: MouseMode::None,
            mouse_encoding: MouseEncoding::Legacy,
            focus_events: false,
            alt_scroll: true,
            bracketed_paste: false,
            sync_output: false,
        }
    }
}
