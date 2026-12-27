//! Points and pixels on X11.
//!
//! X11 has no factor per screen. Desktops publish one for all of them: the settings daemon as
//! `Xft/DPI` and `Gdk/WindowScalingFactor`, others as `Xft.dpi` in the resource database, and a
//! person without a settings daemon may set `GDK_SCALE`.

use crate::Point;
use crate::platform::synth::dl::dynamic_api;
use std::ffi::{CString, c_char, c_int, c_long, c_uchar, c_ulong, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

type Display = *mut c_void;

dynamic_api! {
    struct Xlib in [c"libX11.so.6", c"libX11.so"] {
        XOpenDisplay: fn(*const c_char) -> Display;
        XCloseDisplay: fn(Display) -> c_int;
        XDefaultScreen: fn(Display) -> c_int;
        XDefaultRootWindow: fn(Display) -> c_ulong;
        XInternAtom: fn(Display, *const c_char, c_int) -> c_ulong;
        XGetSelectionOwner: fn(Display, c_ulong) -> c_ulong;
        XGrabServer: fn(Display) -> c_int;
        XUngrabServer: fn(Display) -> c_int;
        XGetWindowProperty: fn(Display, c_ulong, c_ulong, c_long, c_long, c_int, c_ulong, *mut c_ulong, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut c_uchar) -> c_int;
        XFree: fn(*mut c_void) -> c_int;
    }
}

/// The factor as bits, 0 before it was read.
static SCALE: AtomicU32 = AtomicU32::new(0);

/// Pixels per point, with the zoom the program asked for.
pub(crate) fn scale() -> f32 {
    let desktop = match SCALE.load(Ordering::Relaxed) {
        0 => read_again(),
        bits => f32::from_bits(bits),
    };
    desktop * super::zoom()
}

/// Reads the factor again, as after the person changed it.
pub(crate) fn refresh() -> f32 {
    read_again();
    scale()
}

fn read_again() -> f32 {
    let scale = read().unwrap_or(1.);
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
    scale
}

/// Whole pixels of the least width or height of a window.
pub(crate) fn least(points: f32) -> i32 {
    let zoom = super::zoom();
    (super::zoom::least(points, zoom) * scale() / zoom).round() as i32
}

/// Whole pixels of a length or place in points.
pub(crate) fn pixels(points: f32) -> i32 {
    (points * scale()).round() as i32
}

/// A place in points.
pub(crate) fn point(x: f32, y: f32) -> Point {
    let scale = scale();
    Point::new(x / scale, y / scale)
}

/// The text the desktop publishes for programs under `name`.
#[cfg(target_os = "linux")]
pub(crate) fn published(name: &[u8]) -> Option<String> {
    let [_, settings] = properties()?;
    crate::platform::motion::xsettings_text(&settings, name).map(str::to_owned)
}

fn read() -> Option<f32> {
    let [resources, settings] = properties()?;
    let wish = std::env::var("GDK_SCALE").ok();
    Some(decide(&resources, &settings, wish.as_deref()))
}

/// The bytes of the resource database and of the settings program, empty where there is none.
fn properties() -> Option<[Vec<u8>; 2]> {
    std::env::var_os("DISPLAY")?;
    let x = Xlib::load().ok()?;
    let property = |display: Display, window: c_ulong, name: &str| -> Option<Vec<u8>> {
        let name = CString::new(name).ok()?;
        let (mut kind, mut format, mut count, mut left) = (0, 0, 0, 0);
        let mut data: *mut c_uchar = null_mut();
        // SAFETY: Xlib fills the results. The bytes are copied before they are given back.
        unsafe {
            let atom = (x.XInternAtom)(display, name.as_ptr(), 0);
            // At most 256 KiB, counted in units of four bytes.
            let status = (x.XGetWindowProperty)(
                display,
                window,
                atom,
                0,
                65536,
                0,
                0,
                &mut kind,
                &mut format,
                &mut count,
                &mut left,
                &mut data,
            );
            if data.is_null() {
                return None;
            }
            let bytes = (status == 0 && format == 8)
                .then(|| std::slice::from_raw_parts(data, count as usize).to_vec());
            (x.XFree)(data.cast());
            bytes
        }
    };
    // SAFETY: the connection is opened, used and closed here.
    let (resources, settings) = unsafe {
        let display = (x.XOpenDisplay)(null());
        if display.is_null() {
            return None;
        }
        let resources = property(display, (x.XDefaultRootWindow)(display), "RESOURCE_MANAGER");
        let selection = CString::new(format!("_XSETTINGS_S{}", (x.XDefaultScreen)(display)));
        let settings = selection.ok().and_then(|name| {
            // The settings program must not go away between the question and the read.
            (x.XGrabServer)(display);
            let owner = (x.XGetSelectionOwner)(display, (x.XInternAtom)(display, name.as_ptr(), 0));
            let settings = (owner != 0).then(|| property(display, owner, "_XSETTINGS_SETTINGS"));
            (x.XUngrabServer)(display);
            settings.flatten()
        });
        (x.XCloseDisplay)(display);
        (resources, settings)
    };
    Some([resources, settings].map(Option::unwrap_or_default))
}

/// The factor these settings ask for. The daemon's word is newer than the resource database's.
fn decide(resources: &[u8], settings: &[u8], wish: Option<&str>) -> f32 {
    let setting = |name: &[u8]| crate::platform::motion::xsettings_integer(settings, name);
    let dots = setting(b"Xft/DPI")
        .filter(|dots| *dots > 0)
        .map(|dots| dots as f32 / 1024.)
        .or_else(|| {
            String::from_utf8_lossy(resources).lines().find_map(|line| {
                let value = line.strip_prefix("Xft.dpi:")?;
                value
                    .trim()
                    .parse()
                    .ok()
                    .filter(|dots: &f32| dots.is_finite())
            })
        })
        .unwrap_or(96.);
    let whole = setting(b"Gdk/WindowScalingFactor").unwrap_or(1) as f32;
    let wish = wish.and_then(|w| w.trim().parse().ok()).unwrap_or(1.);
    let scale = (dots / 96.).max(whole).max(wish);
    // Steps of 5 %, as desktops offer them. Slightly over 96 dots is a font setting of old and
    // not a wish for larger windows.
    if scale < 1.1 {
        1.
    } else {
        ((scale * 20.).round() / 20.).min(4.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An XSETTINGS property of whole numbers.
    fn settings(values: &[(&str, i32)]) -> Vec<u8> {
        let mut out = vec![0; 8];
        out.extend((values.len() as u32).to_le_bytes());
        for (name, value) in values {
            out.extend([0, 0]);
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
            out.resize(out.len().next_multiple_of(4) + 4, 0);
            out.extend(value.to_le_bytes());
        }
        out
    }

    #[test]
    fn the_factor_follows_what_the_desktop_publishes() {
        let gnome = settings(&[
            ("Gdk/WindowScalingFactor", 2),
            ("Gdk/UnscaledDPI", 98304),
            ("Xft/DPI", 196_608),
        ]);
        for (resources, settings, wish, scale) in [
            ("", &[][..], None, 1.),
            ("Xcursor.size:\t24\nXft.dpi:\t144\n", &[], None, 1.5),
            ("Xft.dpi: 102", &[], None, 1.),
            ("Xft.dpi: 120", &[], None, 1.25),
            ("Xft.dpi: many", &[], None, 1.),
            ("Xft.dpi: 96", &gnome, None, 2.),
            ("Xft.dpi: 96", &[], Some("2"), 2.),
            ("Xft.dpi: 9600", &[], None, 4.),
        ] {
            assert_eq!(
                decide(resources.as_bytes(), settings, wish),
                scale,
                "{resources}"
            );
        }
    }
}
