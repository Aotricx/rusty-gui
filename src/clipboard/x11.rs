//! X11 clipboard: text, HTML, pictures and copied files.
//!
//! `CLIPBOARD` holds what was copied; `PRIMARY` holds the text that is marked at the moment,
//! which a click with the middle button pastes.
//!
//! Writing makes this process the owner of the `CLIPBOARD` selection: a thread with its own
//! connection blocks in `XNextEvent` and answers `SelectionRequest` events until another
//! program takes the selection (`SelectionClear`), so nothing polls. Reading asks the owner
//! for its preferred text format and waits for the reply with `poll`. Large text
//! moves in `INCR` transfers, both ways.
//!
//! [`Clipboard::read_text`] is synchronous, so a read runs on the caller's thread and is
//! bounded tightly instead of being handed to a worker: 250 ms for a silent owner and one
//! second for a whole transfer.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;
use crate::platform::synth::dl::dynamic_api;
use std::ffi::{CString, c_char, c_int, c_long, c_uchar, c_ulong, c_void};
use std::path::PathBuf;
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

/// What copying fills.
const CLIPBOARD: &str = "CLIPBOARD";
/// What marking text fills, for a middle click.
const PRIMARY: &str = "PRIMARY";

/// The X11 clipboard.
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

    /// Takes the clipboard and serves `values`, each with its target, from a thread.
    fn own(&mut self, values: Vec<(&str, Vec<u8>)>) -> Result<(), ClipboardError> {
        self.own_as(CLIPBOARD, values)
    }

    fn own_as(
        &mut self,
        selection: &str,
        values: Vec<(&str, Vec<u8>)>,
    ) -> Result<(), ClipboardError> {
        let x = self.xlib()?;
        let conn = Connection::open(&x)?;
        let clipboard = conn.atom(selection);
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
        let offers = values
            .into_iter()
            .map(|(target, data)| {
                let target = conn.atom(target);
                let kind = if target == conn.atom("TEXT") {
                    conn.atom("UTF8_STRING")
                } else {
                    target
                };
                Offer {
                    target,
                    kind,
                    data: data.into(),
                }
            })
            .collect();
        std::thread::Builder::new()
            .name("clipboard-owner".into())
            .spawn(move || serve(conn, offers, clipboard))
            .map_err(|e| ClipboardError::Failed(e.to_string()))?;
        Ok(())
    }

    /// Asks the owner for the clipboard as `target`. `None` when it has nothing of the kind.
    fn read(&mut self, target: &str) -> Result<Option<Vec<u8>>, ClipboardError> {
        self.read_as(CLIPBOARD, &[target])
            .map(|answer| answer.map(|(_, bytes)| bytes))
    }

    fn text(&mut self, selection: &str) -> Result<Option<String>, ClipboardError> {
        // Prefer Unicode. ICCCM STRING is ISO Latin-1, even when the bytes
        // happen to form valid UTF-8. A bridge may offer only MIME names.
        let targets = [
            "UTF8_STRING",
            "text/plain;charset=utf-8",
            "text/plain;charset=UTF-8",
            "text/plain",
            "STRING",
        ];
        Ok(self.read_as(selection, &targets)?.map(|(target, bytes)| {
            if target == "STRING" {
                bytes.into_iter().map(char::from).collect()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            }
        }))
    }

    fn read_as<'a>(
        &mut self,
        selection: &str,
        targets: &[&'a str],
    ) -> Result<Option<(&'a str, Vec<u8>)>, ClipboardError> {
        let x = self.xlib()?;
        let conn = Connection::open(&x)?;
        let selection = conn.atom(selection);
        if unsafe { (x.XGetSelectionOwner)(conn.display, selection) } == 0 {
            return Ok(None);
        }
        let listed = conn
            .ask(selection, conn.atom("TARGETS"))?
            .unwrap_or_default();
        for &target in targets {
            let atom = conn.atom(target);
            if offers(&listed, atom) {
                if let Some(bytes) = conn.ask(selection, atom)? {
                    return Ok(Some((target, bytes)));
                }
            }
        }
        Ok(None)
    }
}

impl Connection {
    fn ask(&self, clipboard: Atom, target: Atom) -> Result<Option<Vec<u8>>, ClipboardError> {
        let x = &self.x;
        let incr = self.atom("INCR");
        let prop = self.atom("RUSTY_GUI_CLIPBOARD");
        unsafe {
            (x.XSelectInput)(self.display, self.window, PROPERTY_CHANGE_MASK);
            (x.XConvertSelection)(self.display, clipboard, target, prop, self.window, 0);
            (x.XFlush)(self.display);
        }
        let give_up = Instant::now() + READ_TIMEOUT;
        let mut deadline = Instant::now() + ANSWER_TIMEOUT;
        let mut bytes = Vec::new();
        let mut incremental = false;
        loop {
            if Instant::now() >= give_up || !wait_readable(self, deadline) {
                return Err(ClipboardError::Failed(
                    "the clipboard owner did not answer".into(),
                ));
            }
            let mut event = Event { pad: [0; 24] };
            unsafe { (x.XNextEvent)(self.display, &mut event) };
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
                    self.display,
                    self.window,
                    prop,
                    0,
                    (MAX_READ / 4) as c_long,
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
            if kind == incr || after != 0 {
                if !data.is_null() {
                    unsafe { (x.XFree)(data.cast()) };
                }
                if after != 0 {
                    return Err(ClipboardError::Failed("the clipboard is too large".into()));
                }
                incremental = true;
                continue;
            }
            if !data.is_null() {
                // Xlib returns `count` bytes at `data`, or as many longs for a format of 32.
                let each = match format {
                    8 => 1,
                    32 => size_of::<c_ulong>(),
                    _ => 0,
                };
                let length = (count as usize).checked_mul(each);
                let Some(length) = length.filter(|n| *n <= MAX_READ - bytes.len()) else {
                    unsafe { (x.XFree)(data.cast()) };
                    return Err(ClipboardError::Failed("the clipboard is too large".into()));
                };
                bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(data, length) });
                unsafe { (x.XFree)(data.cast()) };
            }
            if !incremental || count == 0 {
                break;
            }
        }
        Ok(Some(bytes))
    }
}

/// Whether an owner whose `TARGETS` are `listed` has `wanted`. Some answer every question with
/// what they have, so that a copied picture would pass for text. One that lists nothing is asked
/// all the same.
fn offers(listed: &[u8], wanted: Atom) -> bool {
    // Xlib hands out what the wire carries in 32 bits as longs.
    let mut atoms = listed.chunks_exact(size_of::<Atom>());
    listed.is_empty() || atoms.any(|atom| atom == wanted.to_ne_bytes())
}

/// `text` under every name programs ask for.
fn text_values(text: &str) -> Vec<(&'static str, Vec<u8>)> {
    let latin1 = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    let utf8 = || text.as_bytes().to_vec();
    vec![
        ("UTF8_STRING", utf8()),
        ("STRING", latin1),
        ("TEXT", utf8()),
        ("text/plain;charset=utf-8", utf8()),
        ("text/plain", utf8()),
    ]
}

/// One form of the content.
struct Offer {
    target: Atom,
    /// The type of the answer.
    kind: Atom,
    data: Arc<[u8]>,
}

/// One large value being handed to a requestor a chunk at a time.
struct Transfer {
    requestor: Window,
    property: Atom,
    kind: Atom,
    data: Arc<[u8]>,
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
    fn advance(&mut self, requestor: Window, property: Atom) -> Option<(Atom, Vec<u8>)> {
        let at = self
            .0
            .iter()
            .position(|t| t.requestor == requestor && t.property == property)?;
        let mut transfer = self.0.remove(at);
        let end = transfer.sent.saturating_add(CHUNK).min(transfer.data.len());
        let chunk = transfer.data[transfer.sent.min(end)..end].to_vec();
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

/// The browsers of the Mozilla family write HTML as UTF-16.
fn html(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_owned(),
    }
}

/// Answers requests for `offers` until the selection is taken away.
fn serve(conn: Connection, offers: Vec<Offer>, clipboard: Atom) {
    let x = Arc::clone(&conn.x);
    let targets = conn.atom("TARGETS");
    let incr = conn.atom("INCR");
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
                let Some((kind, chunk)) = transfers.advance(window, property) else {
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
                let value = offers.iter().find(|offer| offer.target == req.target);
                let mut answered = true;
                unsafe {
                    if req.selection != clipboard || replaced {
                        answered = false;
                    } else if req.target == targets {
                        let list: Vec<Atom> = std::iter::once(targets)
                            .chain(offers.iter().map(|offer| offer.target))
                            .collect();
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
                    } else if let Some(Offer { kind, data, .. }) = value {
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
                                kind: *kind,
                                data: Arc::clone(data),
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
                                *kind,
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
        self.text(CLIPBOARD)
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        let bytes = self.read("text/html")?.filter(|b| !b.is_empty());
        Ok(bytes.map(|b| html(&b)))
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        let bytes = self.read("image/png")?;
        Ok(bytes.filter(|b| b.starts_with(&super::PNG_SIGNATURE)))
    }

    fn read_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        let bytes = self.read("text/uri-list")?.unwrap_or_default();
        Ok(crate::platform::uri_list::parse(&bytes).0)
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.own(text_values(text))
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        let mut values = text_values(text);
        values.push(("text/html", html.as_bytes().to_vec()));
        self.own(values)
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        if !png.starts_with(&super::PNG_SIGNATURE) {
            return Err(ClipboardError::Failed("not a PNG picture".into()));
        }
        self.own(vec![("image/png", png.to_vec())])
    }

    fn write_files(&mut self, files: &[PathBuf]) -> Result<(), ClipboardError> {
        let list = crate::platform::uri_list::write(files)
            .map_err(|e| ClipboardError::Failed(e.to_string()))?;
        // File managers of the GNOME family paste only their own form, which names the action.
        let gnome = format!("copy\n{}", list.trim_end().replace("\r\n", "\n"));
        let names: Vec<_> = files.iter().map(|f| f.to_string_lossy()).collect();
        let mut values = text_values(&names.join("\n"));
        values.push(("text/uri-list", list.into_bytes()));
        values.push(("x-special/gnome-copied-files", gnome.into_bytes()));
        self.own(values)
    }

    fn offer_selection(&mut self, text: &str) {
        // Without it a middle click pastes what was marked before. That is no news.
        let _ = self.own_as(PRIMARY, text_values(text));
    }

    fn read_selection(&mut self) -> Option<String> {
        self.text(PRIMARY).ok().flatten()
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        let mut values = text_values(text);
        values.push((SECRET_HINT.0, SECRET_HINT.1.to_vec()));
        self.own(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    #[ignore = "takes both selections on a disposable X server"]
    fn paste_uses_the_text_format_offered_by_the_source() -> Result<(), ClipboardError> {
        let _turn = TURN.lock();
        let mut source = X11Clipboard::new();
        let mut reader = X11Clipboard::new();
        for (target, bytes, expected) in [
            ("STRING", &b"caf\xe9"[..], "café"),
            ("text/plain;charset=utf-8", "東京".as_bytes(), "東京"),
            ("text/plain;charset=UTF-8", "Å".as_bytes(), "Å"),
            ("text/plain", "π".as_bytes(), "π"),
        ] {
            source.own(vec![(target, bytes.to_vec())])?;
            source.own_as(PRIMARY, vec![(target, bytes.to_vec())])?;
            assert_eq!(reader.read_text()?.as_deref(), Some(expected));
            assert_eq!(reader.read_selection().as_deref(), Some(expected));
        }
        Ok(())
    }

    #[test]
    #[ignore = "takes the clipboard on a disposable X server"]
    fn copying_a_relative_file_keeps_its_directory() -> Result<(), ClipboardError> {
        let _turn = TURN.lock();
        let mut clipboard = X11Clipboard::new();
        let path = PathBuf::from("reports/April.pdf");
        clipboard.write_files(std::slice::from_ref(&path))?;
        let here = std::env::current_dir().map_err(|e| ClipboardError::Failed(e.to_string()))?;
        assert_eq!(clipboard.read_files()?, [here.join(path)]);
        Ok(())
    }

    #[test]
    fn large_text_round_trips_and_a_silent_owner_is_given_up_on() {
        // Needs a display, such as Xvfb.
        let _turn = TURN.lock();
        let mut clipboard = X11Clipboard::new();
        let large = "rusty-gui ".repeat(200_000);
        if clipboard.write_text(&large).is_err() {
            return;
        }
        assert_eq!(clipboard.read_text().ok().flatten(), Some(large.clone()));

        // Marked text is apart from what was copied.
        clipboard.offer_selection("marked");
        assert_eq!(clipboard.read_selection().as_deref(), Some("marked"));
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
    fn pictures_files_and_html_come_back_as_they_were_copied() {
        // Needs a display. The tests of this file take turns, as all use the one selection.
        let _turn = TURN.lock();
        let mut clipboard = X11Clipboard::new();
        let mut png = crate::clipboard::PNG_SIGNATURE.to_vec();
        png.resize(INCR_ABOVE * 2, 7);
        if clipboard.write_image(&png).is_err() {
            return;
        }
        assert_eq!(clipboard.read_image().ok().flatten(), Some(png));
        assert_eq!(clipboard.read_text().ok().flatten(), None);

        let files: Vec<PathBuf> = vec!["/tmp/a b.txt".into(), "/tmp/ü".into()];
        assert!(clipboard.write_files(&files).is_ok());
        assert_eq!(clipboard.read_files().ok(), Some(files));

        assert!(clipboard.write_rich("plain", "<b>rich</b>").is_ok());
        assert_eq!(clipboard.read_text().ok().flatten(), Some("plain".into()));
        assert_eq!(
            clipboard.read_html().ok().flatten(),
            Some("<b>rich</b>".into())
        );
        assert_eq!(clipboard.read_files().ok(), Some(vec![]));

        // Only a secret asks clipboard managers not to keep it.
        assert_eq!(clipboard.read(SECRET_HINT.0).ok().flatten(), None);
        assert!(clipboard.write_secret("hush").is_ok());
        assert_eq!(
            clipboard.read(SECRET_HINT.0).ok().flatten(),
            Some(b"secret".to_vec())
        );
    }

    #[test]
    fn an_owner_is_only_asked_for_what_it_lists() {
        // `xclip` with a picture gives the picture to who asks for text too.
        let listed: Vec<u8> = [7, 9].into_iter().flat_map(Atom::to_ne_bytes).collect();
        assert!(offers(&listed, 9));
        assert!(!offers(&listed, 8));
        assert!(offers(&[], 8));
    }

    #[test]
    fn html_of_both_browser_families_is_read() {
        assert_eq!(html(b"<i>a</i>\0"), "<i>a</i>");
        assert_eq!(html(&[0xff, 0xfe, b'<', 0, 0xfc, 0]), "<ü");
    }

    #[test]
    fn transfers_are_chunked_bounded_and_forgotten() {
        let data: Arc<[u8]> = vec![b'a'; CHUNK + 1].into();
        let mut transfers = Transfers::default();
        let transfer = |requestor| Transfer {
            requestor,
            property: 1,
            kind: 2,
            data: Arc::clone(&data),
            sent: 0,
        };
        transfers.start(transfer(1));
        for expected in [CHUNK, 1, 0] {
            let chunk = transfers.advance(1, 1);
            assert_eq!(chunk.map(|(_, c)| c.len()), Some(expected));
        }
        assert!(!transfers.holds(1));
        for window in 0..MAX_TRANSFERS as Window {
            assert_eq!(transfers.start(transfer(window)), None);
        }
        assert_eq!(transfers.start(transfer(99)), Some(0));
        transfers.forget(99);
        assert!(!transfers.holds(99));
        assert!(transfers.advance(99, 1).is_none());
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
                31, // STRING
                31, // STRING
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
