//! X11 MIT-SCREEN-SAVER, or the session bus idle monitors on Wayland and headless-X setups.
use super::IdleError;
use crate::platform::dbus::{Connection, Value};
use std::ffi::{c_char, c_int, c_ulong, c_void};
use std::time::Duration;

type Handle = *mut c_void;

#[repr(C)]
struct ScreenSaverInfo {
    window: c_ulong,
    state: c_int,
    kind: c_int,
    til_or_since: c_ulong,
    idle: c_ulong,
    event_mask: c_ulong,
}

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> Handle;
    fn dlsym(handle: Handle, symbol: *const c_char) -> Handle;
    fn dlclose(handle: Handle) -> c_int;
}

struct Library(Handle);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful dlopen and is closed once.
        unsafe { dlclose(self.0) };
    }
}

fn open(names: &[&std::ffi::CStr]) -> Option<Library> {
    names
        .iter()
        // SAFETY: names are NUL-terminated; RTLD_NOW = 2.
        .map(|n| unsafe { dlopen(n.as_ptr(), 2) })
        .find(|h| !h.is_null())
        .map(Library)
}

macro_rules! sym {
    ($lib:expr, $name:literal, $ty:ty) => {{
        // SAFETY: dlsym of a NUL-terminated name; the signature is the documented one.
        let p = unsafe { dlsym($lib.0, concat!($name, "\0").as_ptr().cast()) };
        if p.is_null() {
            None
        } else {
            // SAFETY: POSIX dlsym returns a callable address for a function symbol.
            Some(unsafe { std::mem::transmute::<Handle, $ty>(p) })
        }
    }};
}

/// `unsigned long` milliseconds as `u64` (the same type on LP64, widened on 32-bit Linux).
#[allow(clippy::unnecessary_cast)]
fn idle_ms(value: c_ulong) -> u64 {
    value as u64
}

/// Idle time from the X server's screen-saver extension (needs `DISPLAY` and `libXss`).
///
/// # Errors
/// [`IdleError::Unavailable`] when there is no X display, no `libXss`, or no extension.
pub fn idle_from_x11() -> Result<Duration, IdleError> {
    let err = |m: &str| IdleError::Unavailable(m.to_owned());
    if std::env::var_os("DISPLAY").is_none() {
        return Err(err("no X11 display"));
    }
    let x11 =
        open(&[c"libX11.so.6", c"libX11.so"]).ok_or_else(|| err("libX11 is not installed"))?;
    let xss =
        open(&[c"libXss.so.1", c"libXss.so"]).ok_or_else(|| err("libXss is not installed"))?;
    type OpenDisplay = unsafe extern "C" fn(*const c_char) -> Handle;
    type CloseDisplay = unsafe extern "C" fn(Handle) -> c_int;
    type Root = unsafe extern "C" fn(Handle, c_int) -> c_ulong;
    type DefaultScreen = unsafe extern "C" fn(Handle) -> c_int;
    type Alloc = unsafe extern "C" fn() -> *mut ScreenSaverInfo;
    type Query = unsafe extern "C" fn(Handle, c_ulong, *mut ScreenSaverInfo) -> c_int;
    type Free = unsafe extern "C" fn(*mut c_void) -> c_int;
    let (open_display, close_display, root, default_screen, free) = (
        sym!(x11, "XOpenDisplay", OpenDisplay),
        sym!(x11, "XCloseDisplay", CloseDisplay),
        sym!(x11, "XRootWindow", Root),
        sym!(x11, "XDefaultScreen", DefaultScreen),
        sym!(x11, "XFree", Free),
    );
    let (alloc, query) = (
        sym!(xss, "XScreenSaverAllocInfo", Alloc),
        sym!(xss, "XScreenSaverQueryInfo", Query),
    );
    let (Some(open_display), Some(close_display), Some(root), Some(default_screen), Some(free)) =
        (open_display, close_display, root, default_screen, free)
    else {
        return Err(err("libX11 lacks a required function"));
    };
    let (Some(alloc), Some(query)) = (alloc, query) else {
        return Err(err("libXss lacks a required function"));
    };
    // SAFETY: a null name opens `$DISPLAY`; every pointer below is checked before use and
    // the display, info block and libraries outlive the calls that use them.
    unsafe {
        let display = open_display(std::ptr::null());
        if display.is_null() {
            return Err(err("cannot open the X display"));
        }
        let info = alloc();
        let result = if info.is_null() {
            Err(err("out of memory"))
        } else {
            let window = root(display, default_screen(display));
            if query(display, window, info) != 0 {
                Ok(Duration::from_millis(idle_ms((*info).idle)))
            } else {
                Err(err("the X server has no MIT-SCREEN-SAVER extension"))
            }
        };
        if !info.is_null() {
            free(info.cast());
        }
        close_display(display);
        result
    }
}

/// Idle time from a session bus idle monitor: GNOME's `org.gnome.Mutter.IdleMonitor`
/// (milliseconds as `t`), else KDE's `org.freedesktop.ScreenSaver.GetSessionIdleTime`
/// (milliseconds as `u`).
///
/// # Errors
/// [`IdleError::Unavailable`] when no session bus or neither service answers.
pub fn idle_from_bus(connection: &Connection) -> Result<Duration, IdleError> {
    let timeout = Duration::from_secs(2);
    let attempts = [
        (
            "org.gnome.Mutter.IdleMonitor",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "org.gnome.Mutter.IdleMonitor",
            "GetIdletime",
        ),
        (
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "GetSessionIdleTime",
        ),
    ];
    for (dest, path, iface, member) in attempts {
        let Ok(reply) = connection.call_method(dest, path, iface, member, vec![], timeout) else {
            continue;
        };
        let millis = match reply.body.first() {
            Some(Value::U64(v)) => *v,
            Some(Value::U32(v)) => u64::from(*v),
            _ => continue,
        };
        return Ok(Duration::from_millis(millis));
    }
    Err(IdleError::Unavailable(
        "no idle monitor on the session bus".into(),
    ))
}

pub(super) fn idle_time() -> Result<Duration, IdleError> {
    let x11_error = match idle_from_x11() {
        Ok(d) => return Ok(d),
        Err(e) => e,
    };
    let Ok(bus) = Connection::session() else {
        return Err(x11_error);
    };
    idle_from_bus(&bus).map_err(|bus_error| {
        let (IdleError::Unavailable(a), IdleError::Unavailable(b)) = (x11_error, bus_error);
        IdleError::Unavailable(format!("{a}; {b}"))
    })
}
