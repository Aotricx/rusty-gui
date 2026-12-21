//! X11 clipboard text.
//!
//! Writing makes this process the owner of the `CLIPBOARD` selection: a thread with its own
//! connection blocks in `XNextEvent` and answers `SelectionRequest` events until another
//! program takes the selection (`SelectionClear`), so nothing polls. Reading asks the owner
//! to convert the selection to `UTF8_STRING` and waits for the reply with `poll`. Large text
//! moves in `INCR` transfers, both ways.
//!
//! [`Clipboard::read_text`] is synchronous, so a read runs on the caller's thread and is
//! bounded tightly instead of being handed to a worker: 250 ms for a silent owner and one
//! second for a whole transfer.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;
use crate::platform::synth::dl::dynamic_api;
use std::ffi::{CString, c_char, c_int, c_long, c_uchar, c_ulong, c_void};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Display = *mut c_void;
type Window = c_ulong;
type Atom = c_ulong;

/// How long a read waits for the selection owner to answer, or to send its next chunk.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(250);
/// The longest a whole read may take.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
/// The most a read accepts from another program.
const MAX_READ: usize = 64 * 1024 * 1024;
/// Text above this size is served with `INCR`: one request would exceed the server limit.
const INCR_ABOVE: usize = 200 * 1024;
/// Bytes written per `INCR` step.
const CHUNK: usize = 64 * 1024;
/// Transfers served at once, the least recently active is dropped for a new one.
const MAX_TRANSFERS: usize = 16;
/// How long a replaced owner waits for unfinished transfers to move.
const LINGER: Duration = Duration::from_secs(5);

const SELECTION_CLEAR: c_int = 29;
const SELECTION_REQUEST: c_int = 30;
const SELECTION_NOTIFY: c_int = 31;
const PROPERTY_NOTIFY: c_int = 28;
const DESTROY_NOTIFY: c_int = 17;
const PROPERTY_NEW_VALUE: c_int = 0;
const PROPERTY_DELETE: c_int = 1;
const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
const PROPERTY_CHANGE_MASK: c_long = 1 << 22;
const XA_ATOM: Atom = 4;
const XA_STRING: Atom = 31;
const PROP_MODE_REPLACE: c_int = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct SelectionRequest {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    owner: Window,
    requestor: Window,
    selection: Atom,
    target: Atom,
    property: Atom,
    time: c_ulong,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SelectionNotify {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    requestor: Window,
    selection: Atom,
    target: Atom,
    property: Atom,
    time: c_ulong,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PropertyEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: Window,
    atom: Atom,
    time: c_ulong,
    state: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DestroyEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    event: Window,
    window: Window,
}

#[repr(C)]
union Event {
    kind: c_int,
    request: SelectionRequest,
    notify: SelectionNotify,
    property: PropertyEvent,
    destroy: DestroyEvent,
    pad: [c_long; 24],
}

/// Set when the server rejects a request, such as one naming a window that has closed.
/// The handler is process-wide, so screen capture shares it.
pub(crate) static X_ERROR: AtomicBool = AtomicBool::new(false);

/// Records an X error and carries on. Xlib's default handler ends the process.
pub(crate) unsafe extern "C" fn on_x_error(_: *mut c_void, _: *mut c_void) -> c_int {
    X_ERROR.store(true, Ordering::SeqCst);
    0
}

dynamic_api! {
    struct Xlib in [c"libX11.so.6", c"libX11.so"] {
        XOpenDisplay: fn(*const c_char) -> Display;
        XCloseDisplay: fn(Display) -> c_int;
        XDefaultRootWindow: fn(Display) -> Window;
        XCreateSimpleWindow: fn(Display, Window, c_int, c_int, u32, u32, u32, c_ulong, c_ulong) -> Window;
        XDestroyWindow: fn(Display, Window) -> c_int;
        XInternAtom: fn(Display, *const c_char, c_int) -> Atom;
        XSetSelectionOwner: fn(Display, Atom, Window, c_ulong) -> c_int;
        XGetSelectionOwner: fn(Display, Atom) -> Window;
        XConvertSelection: fn(Display, Atom, Atom, Atom, Window, c_ulong) -> c_int;
        XNextEvent: fn(Display, *mut Event) -> c_int;
        XPending: fn(Display) -> c_int;
        XSendEvent: fn(Display, Window, c_int, c_long, *mut Event) -> c_int;
        XChangeProperty: fn(Display, Window, Atom, Atom, c_int, c_int, *const c_uchar, c_int) -> c_int;
        XGetWindowProperty: fn(Display, Window, Atom, c_long, c_long, c_int, Atom, *mut Atom, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut c_uchar) -> c_int;
        XSelectInput: fn(Display, Window, c_long) -> c_int;
        XConnectionNumber: fn(Display) -> c_int;
        XFlush: fn(Display) -> c_int;
        XFree: fn(*mut c_void) -> c_int;
        XSetErrorHandler: fn(Option<unsafe extern "C" fn(Display, *mut c_void) -> c_int>) -> *mut c_void;
    }
}

unsafe extern "C" {
    fn poll(fds: *mut c_void, count: c_ulong, timeout: c_int) -> c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

/// A connection with its own hidden window.
struct Connection {
    x: Arc<Xlib>,
    display: Display,
    window: Window,
}

// A connection moves to the serving thread and is used by one thread at a time.
unsafe impl Send for Connection {}

impl Connection {
    fn open(x: &Arc<Xlib>) -> Result<Self, ClipboardError> {
        let display = unsafe { (x.XOpenDisplay)(ptr::null()) };
        if display.is_null() {
            return Err(ClipboardError::Unavailable(
                "cannot open the X display (is DISPLAY set?)".into(),
            ));
        }
        // A requestor may close before it is answered.
        unsafe { (x.XSetErrorHandler)(Some(on_x_error)) };
        let window = unsafe {
            let root = (x.XDefaultRootWindow)(display);
            (x.XCreateSimpleWindow)(display, root, -10, -10, 1, 1, 0, 0, 0)
        };
        Ok(Self {
            x: Arc::clone(x),
            display,
            window,
        })
    }

    fn atom(&self, name: &str) -> Atom {
        let Ok(name) = CString::new(name) else {
            return 0;
        };
        unsafe { (self.x.XInternAtom)(self.display, name.as_ptr(), 0) }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            (self.x.XDestroyWindow)(self.display, self.window);
            (self.x.XCloseDisplay)(self.display);
        }
    }
}

/// The X11 clipboard (plain text).
#[derive(Default)]
pub struct X11Clipboard {
    xlib: Option<Arc<Xlib>>,
}

impl std::fmt::Debug for X11Clipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("X11Clipboard")
    }
}

impl X11Clipboard {
    /// Creates a clipboard; the X connection opens on first use.
    #[must_use]
    pub const fn new() -> Self {
        Self { xlib: None }
    }

    fn xlib(&mut self) -> Result<Arc<Xlib>, ClipboardError> {
        if let Some(x) = &self.xlib {
            return Ok(Arc::clone(x));
        }
        let x = Arc::new(Xlib::load().map_err(ClipboardError::Unavailable)?);
        self.xlib = Some(Arc::clone(&x));
        Ok(x)
    }

    /// Takes the selection and serves `text` from a thread.
    fn own(&mut self, text: &str, secret: bool) -> Result<(), ClipboardError> {
        let x = self.xlib()?;
        let conn = Connection::open(&x)?;
        let clipboard = conn.atom("CLIPBOARD");
        let owned = unsafe {
            (x.XSetSelectionOwner)(conn.display, clipboard, conn.window, 0);
            (x.XFlush)(conn.display);
            (x.XGetSelectionOwner)(conn.display, clipboard) == conn.window
        };
        if !owned {
            return Err(ClipboardError::Failed(
                "the X server refused the selection".into(),
            ));
        }
        let text = text.to_string();
        std::thread::Builder::new()
            .name("clipboard-owner".into())
            .spawn(move || serve(conn, text, clipboard, secret))
            .map_err(|e| ClipboardError::Failed(e.to_string()))?;
        Ok(())
    }
}

/// One large value being handed to a requestor a chunk at a time.
struct Transfer {
    requestor: Window,
    property: Atom,
    kind: Atom,
    latin1: bool,
    sent: usize,
}

/// Transfers in progress, least recently active first.
#[derive(Default)]
struct Transfers(Vec<Transfer>);

impl Transfers {
    /// Adds a transfer, returning the requestor of one dropped to make room.
    fn start(&mut self, transfer: Transfer) -> Option<Window> {
        self.0
            .retain(|t| (t.requestor, t.property) != (transfer.requestor, transfer.property));
        let dropped = (self.0.len() >= MAX_TRANSFERS).then(|| self.0.remove(0).requestor);
        self.0.push(transfer);
        dropped
    }

    /// The next chunk for a property the requestor has just emptied. An empty chunk ends
    /// the transfer.
    fn advance<'a>(
        &mut self,
        requestor: Window,
        property: Atom,
        utf8: &'a [u8],
        latin1: &'a [u8],
    ) -> Option<(Atom, &'a [u8])> {
        let at = self
            .0
            .iter()
            .position(|t| t.requestor == requestor && t.property == property)?;
        let mut transfer = self.0.remove(at);
        let data = if transfer.latin1 { latin1 } else { utf8 };
        let end = transfer.sent.saturating_add(CHUNK).min(data.len());
        let chunk = &data[transfer.sent.min(end)..end];
        let kind = transfer.kind;
        if !chunk.is_empty() {
            transfer.sent = end;
            self.0.push(transfer);
        }
        Some((kind, chunk))
    }

    fn holds(&self, requestor: Window) -> bool {
        self.0.iter().any(|t| t.requestor == requestor)
    }

    fn forget(&mut self, requestor: Window) {
        self.0.retain(|t| t.requestor != requestor);
    }
}

/// The target clipboard managers ask for before keeping a copy, and the answer that stops them.
const SECRET_HINT: (&str, &[u8]) = ("x-kde-passwordManagerHint", b"secret");

/// The targets a selection offers. Only a secret offers `hint`.
fn offered(plain: [Atom; 4], hint: Option<Atom>) -> Vec<Atom> {
    plain.into_iter().chain(hint).collect()
}

/// Answers requests for `text` until the selection is taken away.
fn serve(conn: Connection, text: String, clipboard: Atom, secret: bool) {
    let x = Arc::clone(&conn.x);
    let utf8 = conn.atom("UTF8_STRING");
    let targets = conn.atom("TARGETS");
    let text_atom = conn.atom("TEXT");
    let incr = conn.atom("INCR");
    let hint = secret.then(|| conn.atom(SECRET_HINT.0));
    let latin1: Vec<u8> = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    let mut transfers = Transfers::default();
    let mut replaced = false;
    loop {
        // Unfinished transfers outlive the selection, but not a requestor that has stalled.
        if replaced && (transfers.0.is_empty() || !wait_readable(&conn, Instant::now() + LINGER)) {
            return;
        }
        let mut event = Event { pad: [0; 24] };
        unsafe { (x.XNextEvent)(conn.display, &mut event) };
        match unsafe { event.kind } {
            SELECTION_CLEAR => replaced = true,
            DESTROY_NOTIFY => transfers.forget(unsafe { event.destroy.window }),
            PROPERTY_NOTIFY if unsafe { event.property.state } == PROPERTY_DELETE => {
                let (window, property) = unsafe { (event.property.window, event.property.atom) };
                let Some((kind, chunk)) =
                    transfers.advance(window, property, text.as_bytes(), &latin1)
                else {
                    continue;
                };
                unsafe {
                    (x.XChangeProperty)(
                        conn.display,
                        window,
                        property,
                        kind,
                        8,
                        PROP_MODE_REPLACE,
                        chunk.as_ptr(),
                        chunk.len() as c_int,
                    );
                    if !transfers.holds(window) {
                        (x.XSelectInput)(conn.display, window, 0);
                    }
                    (x.XFlush)(conn.display);
                }
            }
            SELECTION_REQUEST => {
                let req = unsafe { event.request };
                let property = if req.property == 0 {
                    req.target
                } else {
                    req.property
                };
                let value = if req.target == utf8 || req.target == text_atom {
                    Some((utf8, text.as_bytes(), false))
                } else if req.target == XA_STRING {
                    Some((XA_STRING, latin1.as_slice(), true))
                } else if Some(req.target) == hint {
                    Some((req.target, SECRET_HINT.1, false))
                } else {
                    None
                };
                let mut answered = true;
                unsafe {
                    if req.selection != clipboard || replaced {
                        answered = false;
                    } else if req.target == targets {
                        let list = offered([targets, utf8, XA_STRING, text_atom], hint);
                        (x.XChangeProperty)(
                            conn.display,
                            req.requestor,
                            property,
                            XA_ATOM,
                            32,
                            PROP_MODE_REPLACE,
                            list.as_ptr().cast(),
                            list.len() as c_int,
                        );
                    } else if let Some((kind, data, latin1)) = value {
                        if data.len() > INCR_ABOVE {
                            // Watch before answering, so the first delete is not missed.
                            (x.XSelectInput)(
                                conn.display,
                                req.requestor,
                                PROPERTY_CHANGE_MASK | STRUCTURE_NOTIFY_MASK,
                            );
                            let dropped = transfers.start(Transfer {
                                requestor: req.requestor,
                                property,
                                kind,
                                latin1,
                                sent: 0,
                            });
                            if let Some(window) = dropped.filter(|w| !transfers.holds(*w)) {
                                (x.XSelectInput)(conn.display, window, 0);
                            }
                            // The size is a lower bound, in the long that format 32 takes.
                            let size = data.len() as c_long;
                            (x.XChangeProperty)(
                                conn.display,
                                req.requestor,
                                property,
                                incr,
                                32,
                                PROP_MODE_REPLACE,
                                (&raw const size).cast(),
                                1,
                            );
                        } else {
                            (x.XChangeProperty)(
                                conn.display,
                                req.requestor,
                                property,
                                kind,
                                8,
                                PROP_MODE_REPLACE,
                                data.as_ptr(),
                                data.len() as c_int,
                            );
                        }
                    } else {
                        answered = false;
                    }
                    let mut reply = Event {
                        notify: SelectionNotify {
                            kind: SELECTION_NOTIFY,
                            serial: 0,
                            send_event: 1,
                            display: conn.display,
                            requestor: req.requestor,
                            selection: req.selection,
                            target: req.target,
                            property: if answered { property } else { 0 },
                            time: req.time,
                        },
                    };
                    (x.XSendEvent)(conn.display, req.requestor, 0, 0, &mut reply);
                    (x.XFlush)(conn.display);
                }
            }
            _ => {}
        }
    }
}

/// Waits until the connection has an event, up to `deadline`.
fn wait_readable(conn: &Connection, deadline: Instant) -> bool {
    if unsafe { (conn.x.XPending)(conn.display) } > 0 {
        return true;
    }
    let left = deadline.saturating_duration_since(Instant::now());
    let mut fd = PollFd {
        fd: unsafe { (conn.x.XConnectionNumber)(conn.display) },
        events: 1,
        revents: 0,
    };
    let ms = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
    unsafe { poll((&raw mut fd).cast(), 1, ms) > 0 }
}

impl Clipboard for X11Clipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        let x = self.xlib()?;
        let conn = Connection::open(&x)?;
        let clipboard = conn.atom("CLIPBOARD");
        let utf8 = conn.atom("UTF8_STRING");
        let incr = conn.atom("INCR");
        let prop = conn.atom("RUSTY_GUI_CLIPBOARD");
        unsafe {
            if (x.XGetSelectionOwner)(conn.display, clipboard) == 0 {
                return Ok(None);
            }
            (x.XSelectInput)(conn.display, conn.window, PROPERTY_CHANGE_MASK);
            (x.XConvertSelection)(conn.display, clipboard, utf8, prop, conn.window, 0);
            (x.XFlush)(conn.display);
        }
        let give_up = Instant::now() + READ_TIMEOUT;
        let mut deadline = Instant::now() + ANSWER_TIMEOUT;
        let mut bytes = Vec::new();
        let mut incremental = false;
        loop {
            if Instant::now() >= give_up || !wait_readable(&conn, deadline) {
                return Err(ClipboardError::Failed(
                    "the clipboard owner did not answer".into(),
                ));
            }
            let mut event = Event { pad: [0; 24] };
            unsafe { (x.XNextEvent)(conn.display, &mut event) };
            let is_notify = unsafe { event.kind } == SELECTION_NOTIFY;
            let is_chunk = incremental
                && unsafe { event.kind } == PROPERTY_NOTIFY
                && unsafe { event.property.state } == PROPERTY_NEW_VALUE
                && unsafe { event.property.atom } == prop;
            if is_notify && unsafe { event.notify.property } == 0 {
                return Ok(None);
            }
            if !is_notify && !is_chunk {
                continue;
            }
            let (mut kind, mut format, mut count, mut after) = (0, 0, 0, 0);
            let mut data: *mut c_uchar = ptr::null_mut();
            let ok = unsafe {
                (x.XGetWindowProperty)(
                    conn.display,
                    conn.window,
                    prop,
                    0,
                    c_long::MAX / 4,
                    1,
                    0,
                    &mut kind,
                    &mut format,
                    &mut count,
                    &mut after,
                    &mut data,
                )
            };
            if ok != 0 {
                return Err(ClipboardError::Failed("cannot read the selection".into()));
            }
            // The owner is alive: allow it the same time again for its next step.
            deadline = give_up.min(Instant::now() + ANSWER_TIMEOUT);
            if kind == incr {
                incremental = true;
                if !data.is_null() {
                    unsafe { (x.XFree)(data.cast()) };
                }
                continue;
            }
            if !data.is_null() {
                if format == 8 {
                    // Xlib returns `count` bytes at `data`.
                    bytes.extend_from_slice(unsafe {
                        std::slice::from_raw_parts(data, count as usize)
                    });
                }
                unsafe { (x.XFree)(data.cast()) };
            }
            if bytes.len() > MAX_READ {
                return Err(ClipboardError::Failed("the clipboard is too large".into()));
            }
            if !incremental || count == 0 {
                break;
            }
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.own(text, false)
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.own(text, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_text_round_trips_and_a_silent_owner_is_given_up_on() {
        // Needs a display, such as Xvfb. One test, as both use the one selection.
        let mut clipboard = X11Clipboard::new();
        let large = "rusty-gui ".repeat(200_000);
        if clipboard.write_text(&large).is_err() {
            return;
        }
        assert_eq!(clipboard.read_text().ok().flatten(), Some(large));

        let Ok(x) = clipboard.xlib() else { return };
        let Ok(silent) = Connection::open(&x) else {
            return;
        };
        unsafe {
            (x.XSetSelectionOwner)(silent.display, silent.atom("CLIPBOARD"), silent.window, 0);
        }
        silent.atom("RUSTY_GUI_CLIPBOARD_SYNC");
        let started = Instant::now();
        assert!(clipboard.read_text().is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn only_a_secret_offers_the_password_hint() {
        assert_eq!(offered([1, 2, 3, 4], None), [1, 2, 3, 4]);
        assert_eq!(offered([1, 2, 3, 4], Some(9)), [1, 2, 3, 4, 9]);
    }

    #[test]
    fn transfers_are_chunked_bounded_and_forgotten() {
        let data = vec![b'a'; CHUNK + 1];
        let mut transfers = Transfers::default();
        let transfer = |requestor| Transfer {
            requestor,
            property: 1,
            kind: 2,
            latin1: false,
            sent: 0,
        };
        transfers.start(transfer(1));
        for expected in [CHUNK, 1, 0] {
            let chunk = transfers.advance(1, 1, &data, &[]);
            assert_eq!(chunk.map(|(_, c)| c.len()), Some(expected));
        }
        assert!(!transfers.holds(1));
        for window in 0..MAX_TRANSFERS as Window {
            assert_eq!(transfers.start(transfer(window)), None);
        }
        assert_eq!(transfers.start(transfer(99)), Some(0));
        transfers.forget(99);
        assert!(!transfers.holds(99));
        assert!(transfers.advance(99, 1, &data, &[]).is_none());
    }

    #[test]
    fn a_vanished_requestor_does_not_end_the_process() {
        // Needs a display, such as Xvfb.
        let Ok(x) = Xlib::load() else { return };
        let x = Arc::new(x);
        let Ok(conn) = Connection::open(&x) else {
            return;
        };
        let gone = unsafe {
            let root = (x.XDefaultRootWindow)(conn.display);
            let window = (x.XCreateSimpleWindow)(conn.display, root, 0, 0, 1, 1, 0, 0, 0);
            (x.XDestroyWindow)(conn.display, window);
            window
        };
        X_ERROR.store(false, Ordering::SeqCst);
        unsafe {
            (x.XChangeProperty)(
                conn.display,
                gone,
                XA_STRING,
                XA_STRING,
                8,
                PROP_MODE_REPLACE,
                b"x".as_ptr(),
                1,
            );
        }
        // A round trip, so the error has arrived.
        conn.atom("RUSTY_GUI_CLIPBOARD_TEST");
        assert!(X_ERROR.load(Ordering::SeqCst));
    }
}
