//! Fingers on a touch screen (XInput 2.2). Without asking for them a program gets a mouse that the
//! server makes of the first finger: no scrolling, no menu and no second finger.

use super::{Edge, Handle, Library, XEvent, Xid};
use crate::event::TouchPhase;
use std::ffi::{c_int, c_uint, c_ulong, c_void};

/// The kind of all events of newer extensions. Their content is fetched on its own.
const GENERIC: i32 = 35;
const ALL_MASTERS: c_int = 1;
const BEGIN: c_int = 18;
const UPDATE: c_int = 19;
const END: c_int = 20;

/// `XGenericEventCookie`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Cookie {
    kind: c_int,
    serial: c_ulong,
    sent: c_int,
    display: Handle,
    extension: c_int,
    what: c_int,
    cookie: c_uint,
    data: *mut c_void,
}

/// The start of `XIDeviceEvent`.
#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceEvent {
    kind: c_int,
    serial: c_ulong,
    sent: c_int,
    display: Handle,
    extension: c_int,
    what: c_int,
    time: c_ulong,
    device: c_int,
    source: c_int,
    detail: c_int,
    root: Xid,
    window: Xid,
    child: Xid,
    root_x: f64,
    root_y: f64,
    x: f64,
    y: f64,
}

/// `XIEventMask`.
#[repr(C)]
struct Mask {
    device: c_int,
    len: c_int,
    bits: *mut u8,
}

/// What one finger did, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Finger {
    pub(super) window: Xid,
    pub(super) id: u32,
    pub(super) phase: TouchPhase,
    pub(super) time: c_ulong,
    pub(super) at: (f32, f32),
    /// On the whole desktop.
    pub(super) root: (i32, i32),
}

impl DeviceEvent {
    fn finger(&self) -> Option<Finger> {
        let phase = match self.what {
            BEGIN => TouchPhase::Started,
            UPDATE => TouchPhase::Moved,
            END => TouchPhase::Ended,
            _ => return None,
        };
        Some(Finger {
            window: self.window,
            id: self.detail as u32,
            phase,
            time: self.time,
            at: (self.x as f32, self.y as f32),
            root: (self.root_x as i32, self.root_y as i32),
        })
    }
}

/// The extension on one connection (libXi).
pub(super) struct Fingers {
    _libraries: [Library; 2],
    select: unsafe extern "C" fn(Handle, Xid, *mut Mask, c_int) -> c_int,
    fetch: unsafe extern "C" fn(Handle, *mut Cookie) -> c_int,
    free: unsafe extern "C" fn(Handle, *mut Cookie),
    /// The number of the extension.
    number: c_int,
}

impl Fingers {
    /// `None` where the server or the libraries are too old. A finger then stays a mouse.
    pub(super) fn open(display: Handle) -> Option<Self> {
        type Find = unsafe extern "C" fn(
            Handle,
            *const std::ffi::c_char,
            *mut c_int,
            *mut c_int,
            *mut c_int,
        ) -> c_int;
        type Version = unsafe extern "C" fn(Handle, *mut c_int, *mut c_int) -> c_int;
        let xi = Library::open(&[c"libXi.so.6", c"libXi.so"])?;
        let x = Library::open(&[c"libX11.so.6", c"libX11.so"])?;
        let find: Find = x.symbol(c"XQueryExtension")?;
        let version: Version = xi.symbol(c"XIQueryVersion")?;
        let (mut number, mut event, mut error) = (0, 0, 0);
        let (mut major, mut minor) = (2, 2);
        // SAFETY: the signatures of libX11 and libXi, on a live connection.
        unsafe {
            let name = c"XInputExtension".as_ptr();
            if find(display, name, &mut number, &mut event, &mut error) == 0
                || version(display, &mut major, &mut minor) != 0
                || (major, minor) < (2, 2)
            {
                return None;
            }
        }
        Some(Self {
            select: xi.symbol(c"XISelectEvents")?,
            fetch: x.symbol(c"XGetEventData")?,
            free: x.symbol(c"XFreeEventData")?,
            number,
            _libraries: [xi, x],
        })
    }

    /// Asks for the fingers on `window`. The server then makes no mouse of them there.
    pub(super) fn watch(&self, display: Handle, window: Xid) {
        let mut bits = [0u8; 3];
        for what in [BEGIN, UPDATE, END] {
            bits[what as usize / 8] |= 1 << (what % 8);
        }
        let mut mask = Mask {
            device: ALL_MASTERS,
            len: bits.len() as c_int,
            bits: bits.as_mut_ptr(),
        };
        // SAFETY: the mask and its bits outlive the call.
        unsafe { (self.select)(display, window, &mut mask, 1) };
    }

    /// What a finger did, if `event` tells of one.
    pub(super) fn read(&self, display: Handle, event: &mut XEvent) -> Option<Finger> {
        // SAFETY: every event starts with its kind, and this kind is a cookie. Its data is a
        // device event for the three kinds asked for, and is given back after it was copied.
        unsafe {
            if event.kind != GENERIC || event.cookie.extension != self.number {
                return None;
            }
            let cookie = &mut event.cookie;
            if (self.fetch)(display, cookie) == 0 {
                return None;
            }
            let ours = matches!(cookie.what, BEGIN | UPDATE | END) && !cookie.data.is_null();
            let finger = ours
                .then(|| cookie.data.cast::<DeviceEvent>().read())
                .and_then(|event| event.finger());
            (self.free)(display, cookie);
            finger
        }
    }
}

/// A window that a finger holds by its title bar or an edge. Window managers follow only a mouse
/// (`_NET_WM_MOVERESIZE`), so the window goes along by itself.
#[derive(Debug, Clone, Copy)]
pub(super) struct Held {
    pub(super) id: u32,
    /// Where the finger came down on the desktop.
    pub(super) from: (i32, i32),
    pub(super) origin: (i32, i32),
    pub(super) size: (i32, i32),
    /// `None` moves the window.
    pub(super) edge: Option<Edge>,
    /// It went far enough to mean it.
    pub(super) moved: bool,
}

impl Held {
    /// The place and the size of the window, no smaller than `min`, with the finger at `now`.
    pub(super) fn place(&self, now: (i32, i32), min: (i32, i32)) -> ((i32, i32), (i32, i32)) {
        use Edge::{Bottom, BottomLeft, BottomRight, Left, Right, Top, TopLeft, TopRight};
        let (dx, dy) = (now.0 - self.from.0, now.1 - self.from.1);
        let ((x, y), (w, h)) = (self.origin, self.size);
        let Some(edge) = self.edge else {
            return ((x + dx, y + dy), (w, h));
        };
        let width = match edge {
            Left | TopLeft | BottomLeft => w - dx,
            Right | TopRight | BottomRight => w + dx,
            Top | Bottom => w,
        };
        let height = match edge {
            Top | TopLeft | TopRight => h - dy,
            Bottom | BottomLeft | BottomRight => h + dy,
            Left | Right => h,
        };
        let (width, height) = (width.max(min.0.min(w)), height.max(min.1.min(h)));
        // The other side stays where it is.
        let left = matches!(edge, Left | TopLeft | BottomLeft);
        let top = matches!(edge, Top | TopLeft | TopRight);
        (
            (
                if left { x + w - width } else { x },
                if top { y + h - height } else { y },
            ),
            (width, height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_follows_the_finger_that_holds_it() {
        let place = |edge, now| {
            let held = Held {
                id: 1,
                from: (500, 500),
                origin: (100, 50),
                size: (800, 600),
                edge,
                moved: true,
            };
            held.place(now, (300, 200))
        };
        for (edge, now, origin, size) in [
            (None, (520, 470), (120, 20), (800, 600)),
            (Some(Edge::Right), (520, 470), (100, 50), (820, 600)),
            (Some(Edge::TopLeft), (520, 470), (120, 20), (780, 630)),
            // It gets no smaller than it may, and its other side stays.
            (Some(Edge::Left), (1400, 500), (600, 50), (300, 600)),
            (Some(Edge::Bottom), (500, 0), (100, 50), (800, 200)),
        ] {
            assert_eq!(place(edge, now), (origin, size), "{edge:?}");
        }
    }
}
