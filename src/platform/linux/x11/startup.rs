//! The start of the program as the desktop sees it (startup notification). A menu gives the
//! program it starts an ID. The first window carries it, or GNOME takes the window for one that
//! opened by itself and leaves the keyboard where it is.

use super::{CLIENT_MESSAGE, Client, Conn, Header, Window, XEvent, Xid};
use std::ffi::{CStr, c_long};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The ID of this start, for as long as nobody used it.
fn id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    static USED: AtomicBool = AtomicBool::new(false);
    let id = ID
        .get_or_init(|| std::env::var("DESKTOP_STARTUP_ID").ok())
        .as_deref()
        .filter(|id| !id.is_empty())?;
    (!USED.swap(true, Relaxed)).then_some(id)
}

/// The message that a start is over, in the parts it is sent in.
fn over(id: &str) -> Vec<[u8; 20]> {
    let mut text = String::from("remove: ID=\"");
    for c in id.chars() {
        if matches!(c, '"' | '\\') {
            text.push('\\');
        }
        text.push(c);
    }
    text.push_str("\"\0");
    let part = |bytes: &[u8]| {
        let mut part = [0; 20];
        part[..bytes.len()].copy_from_slice(bytes);
        part
    };
    text.as_bytes().chunks(20).map(part).collect()
}

/// Tells every program on the display that the start `id` is over. `window` only marks the parts
/// that belong together.
fn tell(c: &Conn, window: Xid, id: &str) {
    // SAFETY: plain calls on a live connection.
    let atom = |name: &CStr| unsafe { (c.x.XInternAtom)(c.display, name.as_ptr(), 0) };
    let kinds = [atom(c"_NET_STARTUP_INFO_BEGIN"), atom(c"_NET_STARTUP_INFO")];
    for (n, part) in over(id).into_iter().enumerate() {
        const WORD: usize = std::mem::size_of::<c_long>();
        let mut data: [c_long; 5] = [0; 5];
        for (word, bytes) in data.iter_mut().zip(part.chunks(WORD)) {
            let mut whole = [0; WORD];
            whole[..bytes.len()].copy_from_slice(bytes);
            *word = c_long::from_ne_bytes(whole);
        }
        let mut event = XEvent {
            client: Client {
                header: Header {
                    kind: CLIENT_MESSAGE,
                    serial: 0,
                    sent: 1,
                    display: c.display,
                    window,
                },
                message_type: kinds[n.min(1)],
                format: 8,
                data,
            },
        };
        const PROPERTY_CHANGE: c_long = 1 << 22;
        // SAFETY: Xlib copies the event.
        unsafe { (c.x.XSendEvent)(c.display, c.root, 0, PROPERTY_CHANGE, &mut event) };
    }
    // SAFETY: as above.
    unsafe { (c.x.XFlush)(c.display) };
}

impl Window {
    /// Marks the first window of the program as the one its start was for, before the window
    /// comes on the screen. Afterwards the start is over, see [`Window::end_start`].
    pub(super) fn take_start(&self) -> Option<&'static str> {
        let id = id()?;
        let (name, utf8) = (self.atom(c"_NET_STARTUP_ID"), self.atom(c"UTF8_STRING"));
        // SAFETY: Xlib copies the bytes, `len` of them.
        unsafe {
            (self.c.x.XChangeProperty)(
                self.c.display,
                self.id,
                name,
                utf8,
                8,
                0, // PropModeReplace
                id.as_ptr(),
                id.len() as i32,
            );
        }
        Some(id)
    }

    /// Tells the desktop that the program is there, which ends the waiting pointer.
    pub(super) fn end_start(&self, id: &str) {
        tell(&self.c, self.id, id);
    }
}

/// Tells the desktop that this start of the program is over although it opens no window, such as
/// a second start that only calls the window of the first. The pointer would show that the
/// program is starting for many seconds otherwise. Does nothing for a start from a terminal.
pub fn finish_startup() {
    let Some(id) = id() else { return };
    let Ok(c) = Conn::open() else { return };
    // SAFETY: plain calls on a live connection. The window is never shown.
    let window = unsafe { (c.x.XCreateSimpleWindow)(c.display, c.root, -9, -9, 1, 1, 0, 0, 0) };
    tell(&c, window, id);
    // SAFETY: made above.
    unsafe { (c.x.XDestroyWindow)(c.display, window) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_start_is_told_in_parts_of_twenty_bytes() {
        let parts = over("shell/My \"App\"/7_TIME42");
        let text: Vec<u8> = parts.concat();
        let end = text.iter().position(|b| *b == 0);
        assert_eq!(
            end.map(|end| &text[..end]),
            Some(br#"remove: ID="shell/My \"App\"/7_TIME42""#.as_slice())
        );
    }
}
