//! X11 clipboard text.
//!
//! Writing makes this process the owner of the `CLIPBOARD` selection: a thread with its own
//! connection blocks in `XNextEvent` and answers `SelectionRequest` events until another
//! program takes the selection (`SelectionClear`), so nothing polls. Reading asks the owner
//! to convert the selection to `UTF8_STRING` and waits for the reply with `poll`, following
//! `INCR` transfers for large text.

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

/// How long a read waits for the selection owner.
const READ_TIMEOUT: Duration = Duration::from_millis(1500);
/// Text above this size would need an `INCR` write; the request would exceed the server limit.
const MAX_WRITE: usize = 200 * 1024;

const SELECTION_CLEAR: c_int = 29;
const SELECTION_REQUEST: c_int = 30;
const SELECTION_NOTIFY: c_int = 31;
const PROPERTY_NOTIFY: c_int = 28;
const PROPERTY_NEW_VALUE: c_int = 0;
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
union Event {
    kind: c_int,
    request: SelectionRequest,
    notify: SelectionNotify,
    property: PropertyEvent,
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
}

/// Answers requests for `text` until the selection is taken away.
fn serve(conn: Connection, text: String, clipboard: Atom) {
    let x = Arc::clone(&conn.x);
    let utf8 = conn.atom("UTF8_STRING");
    let targets = conn.atom("TARGETS");
    let text_atom = conn.atom("TEXT");
    let latin1: Vec<u8> = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    loop {
        let mut event = Event { pad: [0; 24] };
        unsafe { (x.XNextEvent)(conn.display, &mut event) };
        match unsafe { event.kind } {
            SELECTION_CLEAR => return,
            SELECTION_REQUEST => {
                let req = unsafe { event.request };
                let property = if req.property == 0 {
                    req.target
                } else {
                    req.property
                };
                let mut answered = true;
                unsafe {
                    if req.selection != clipboard {
                        answered = false;
                    } else if req.target == targets {
                        let list = [targets, utf8, XA_STRING, text_atom];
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
                    } else if req.target == utf8 || req.target == text_atom {
                        (x.XChangeProperty)(
                            conn.display,
                            req.requestor,
                            property,
                            utf8,
                            8,
                            PROP_MODE_REPLACE,
                            text.as_ptr(),
                            text.len() as c_int,
                        );
                    } else if req.target == XA_STRING {
                        (x.XChangeProperty)(
                            conn.display,
                            req.requestor,
                            property,
                            XA_STRING,
                            8,
                            PROP_MODE_REPLACE,
                            latin1.as_ptr(),
                            latin1.len() as c_int,
                        );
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
        let deadline = Instant::now() + READ_TIMEOUT;
        let mut bytes = Vec::new();
        let mut incremental = false;
        loop {
            if !wait_readable(&conn, deadline) {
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
            if !incremental || count == 0 {
                break;
            }
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        if text.len() > MAX_WRITE {
            return Err(ClipboardError::Failed(format!(
                "text over {MAX_WRITE} bytes needs an INCR transfer, which is not supported for writing"
            )));
        }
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
            .spawn(move || serve(conn, text, clipboard))
            .map_err(|e| ClipboardError::Failed(e.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
