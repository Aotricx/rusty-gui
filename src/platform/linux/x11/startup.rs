//! The start of the program as the desktop sees it (startup notification). A menu gives the
//! program it starts an ID. The first window carries it, or GNOME takes the window for one that
//! opened by itself and leaves the keyboard where it is.

use super::{CLIENT_MESSAGE, Client, Conn, Header, Window, XEvent, Xid};
use std::ffi::{CStr, c_long};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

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

/// When the person last did something for this start, on the clock of the display, which reads
/// `now`. The ID tells when a key or a button went down in the menu. Letting go of it comes after,
/// so GNOME took the person for busy with something else and left the keyboard where it was. An ID
/// without a time is the one GNOME gives the first program that needs XWayland.
fn person_was_here(id: &str, now: u32) -> u32 {
    const LET_GO: u32 = 1_000;
    let told = id.rsplit_once("_TIME").and_then(|(_, at)| at.parse().ok());
    told.map_or(now, |at: u32| {
        // Clocks of 32 bits, which start again after 49 days.
        let since = now.wrapping_sub(at);
        let another_clock = since > u32::MAX / 2;
        at.wrapping_add(if another_clock { 0 } else { since.min(LET_GO) })
    })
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

/// Asks for the display until it answers, for five seconds. One that is only just starting, as at
/// login or on a busy computer, or that starts over turns programs away for a moment, and a
/// program that gives up then is gone before the person saw it. Without a display to ask for
/// there is nothing to wait for.
pub(super) fn until_answered<T>(
    named: bool,
    mut ask: impl FnMut() -> Option<T>,
    mut wait: impl FnMut(Duration),
) -> Option<T> {
    const STEP: Duration = Duration::from_millis(50);
    for _ in 0..if named { 100 } else { 0 } {
        if let Some(display) = ask() {
            return Some(display);
        }
        wait(STEP);
    }
    ask()
}

/// How far the desktop is with taking over a display that has just started.
#[derive(Clone, Copy, PartialEq)]
enum Desktop {
    Missing,
    /// It is there and may still be busy with its own start.
    There,
    Ready,
}

/// Looks every five milliseconds until the desktop is ready. One that stays missing or silent
/// (it is not told to answer everywhere) holds the program up for two seconds, or half a second.
fn until_ready(mut look: impl FnMut() -> Desktop, mut wait: impl FnMut(Duration)) {
    const STEP: Duration = Duration::from_millis(5);
    let (mut missing, mut there) = (0, 0);
    while missing < 400 && there < 100 {
        match look() {
            Desktop::Missing => missing += 1,
            Desktop::There => there += 1,
            Desktop::Ready => return,
        }
        wait(STEP);
    }
}

impl Conn {
    /// Waits for the desktop to take over the display. A Wayland desktop starts XWayland for the
    /// first program that wants it, so this program can be faster than the desktop. Its windows
    /// would have no place and scale then, and XWayland 24.1.10 crashes when a see-through one
    /// shows up, which takes the whole GNOME session along.
    pub(super) fn wait_for_desktop(&self) {
        if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
            return;
        }
        // SAFETY: plain calls on a live connection. The window is never shown.
        unsafe {
            let atom = |name: &CStr| (self.x.XInternAtom)(self.display, name.as_ptr(), 0);
            let manager = atom(c"_NET_SUPPORTING_WM_CHECK");
            let supported = atom(c"_NET_SUPPORTED");
            let ask = atom(c"_NET_REQUEST_FRAME_EXTENTS");
            let answer = atom(c"_NET_FRAME_EXTENTS");
            let window =
                (self.x.XCreateSimpleWindow)(self.display, self.root, -9, -9, 1, 1, 0, 0, 0);
            let look = || {
                if self.longs(self.root, manager).is_empty() {
                    return Desktop::Missing;
                }
                // GNOME says that it is there a moment before it is. Its answer comes after.
                if !self.longs(self.root, supported).contains(&ask)
                    || !self.longs(window, answer).is_empty()
                {
                    return Desktop::Ready;
                }
                let mut event = XEvent {
                    client: Client {
                        header: Header {
                            kind: CLIENT_MESSAGE,
                            serial: 0,
                            sent: 1,
                            display: self.display,
                            window,
                        },
                        message_type: ask,
                        format: 32,
                        data: [0; 5],
                    },
                };
                const MANAGER: c_long = (1 << 19) | (1 << 20);
                (self.x.XSendEvent)(self.display, self.root, 0, MANAGER, &mut event);
                (self.x.XFlush)(self.display);
                Desktop::There
            };
            until_ready(look, std::thread::sleep);
            (self.x.XDestroyWindow)(self.display, window);
        }
    }
}

impl Window {
    /// Marks the first window of the program as the one its start was for, before the window
    /// comes on the screen. Afterwards the start is over, see [`Window::end_start`].
    pub(super) fn take_start(&self, passive: bool) -> Option<&'static str> {
        const CARDINAL: Xid = 6;
        let start = id();
        if passive {
            // EWMH: zero explicitly requests no focus. A launch token inherited
            // from the original process does not belong to this window or the next.
            self.set_property(self.atom(c"_NET_WM_USER_TIME"), CARDINAL, &[0]);
            return None;
        }
        let id = start?;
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
        if let Some(now) = crate::platform::metrics::display_clock() {
            let at = person_was_here(id, now).into();
            self.set_property(self.atom(c"_NET_WM_USER_TIME"), CARDINAL, &[at]);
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
    fn a_program_that_is_faster_than_the_desktop_waits_for_it() {
        let looks = |steps: &[Desktop], rest| {
            let mut steps = steps.iter().copied();
            let mut waited = Duration::ZERO;
            until_ready(|| steps.next().unwrap_or(rest), |time| waited += time);
            waited.as_millis()
        };
        use Desktop::{Missing, Ready, There};
        assert_eq!(looks(&[], Ready), 0);
        assert_eq!(looks(&[Missing, Missing, There, There], Ready), 20);
        // A desktop without a window manager, or one that never answers, does not stop it.
        assert_eq!(looks(&[], Missing), 2000);
        assert_eq!(looks(&[Missing], There), 505);
    }

    #[test]
    fn a_program_opens_although_the_display_turned_it_away_at_first() {
        let start = |named, answers_after| {
            let (mut asked, mut waited) = (0, Duration::ZERO);
            let ask = || {
                asked += 1;
                (asked > answers_after).then_some(())
            };
            let opened = until_answered(named, ask, |time| waited += time).is_some();
            (opened, waited.as_millis())
        };
        assert_eq!(start(true, 0), (true, 0));
        assert_eq!(start(true, 40), (true, 2_000));
        assert_eq!(start(true, u32::MAX), (false, 5_000));
        // A terminal without a desktop hears at once that there is none.
        assert_eq!(start(false, u32::MAX), (false, 0));
    }

    #[test]
    fn letting_go_of_the_key_that_started_a_program_does_not_take_the_keyboard_from_it() {
        assert_eq!(
            person_was_here("gnome-shell/App/12-3-box_TIME5000", 9_000),
            6_000
        );
        // Never in the future, or the next click elsewhere would count as older.
        assert_eq!(
            person_was_here("gnome-shell/App/12-3-box_TIME5000", 5_400),
            5_400
        );
        assert_eq!(
            person_was_here("a7082893-3d14-42c5-b565-3494802410bb", 9_000),
            9_000
        );
        assert_eq!(
            person_was_here("menu_TIME9000", 5_000),
            9_000,
            "another clock"
        );
    }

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
