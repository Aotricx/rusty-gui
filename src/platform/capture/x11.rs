//! X11 capture with a runtime-loaded libX11, plus XRandR monitors and XComposite for
//! windows other windows cover. Nothing is linked: without the libraries every call returns
//! [`CaptureError::Unavailable`].

// SAFETY, for each `unsafe` block here without a reason of its own: a function of Xlib, looked up
// by its name with the signature of its header, is called with the open connection, on the thread
// that has it; out pointers point to live variables, and what Xlib hands over is copied before it
// is freed, once.

use super::{CaptureError, CaptureTarget, DisplayInfo, WindowInfo};
// The X error handler is process-wide, so it is shared with the clipboard: a failed request
// sets `X_ERROR` (a window closed, a pixmap is not named).
use crate::clipboard::x11::{X_ERROR, on_x_error};
use crate::geometry::{Rect, Size};
use crate::paint::Pixmap;
use crate::platform::synth::dl::Library;
use crate::platform::x11_scale;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;

type Handle = *mut c_void;
type Xid = c_ulong;

/// Prefix of `XImage` through its function table; the layout is fixed by Xlib's ABI.
#[repr(C)]
struct XImage {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *mut c_char,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    obdata: *mut c_char,
    create_image: *mut c_void,
    destroy_image: Option<unsafe extern "C" fn(*mut XImage) -> c_int>,
}

#[repr(C)]
struct MonitorInfo {
    name: Xid,
    primary: c_int,
    automatic: c_int,
    noutput: c_int,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    mwidth: c_int,
    mheight: c_int,
    outputs: *mut Xid,
}

macro_rules! table {
    ($table:ident, $names:expr, $what:literal; $($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        #[allow(non_snake_case)]
        struct $table {
            $($name: unsafe extern "C" fn($($arg),*) -> $ret,)+
            _library: Library,
        }
        impl $table {
            fn load() -> Option<Self> {
                let library = Library::open(&$names)?;
                Some(Self {
                    $($name: {
                        let name = concat!(stringify!($name), "\0");
                        library.symbol(CStr::from_bytes_with_nul(name.as_bytes()).ok()?)?
                    },)+
                    _library: library,
                })
            }
        }
    };
}

table! { Xlib, [c"libX11.so.6", c"libX11.so"], "libX11";
    XOpenDisplay(*const c_char) -> Handle;
    XCloseDisplay(Handle) -> c_int;
    XDefaultScreen(Handle) -> c_int;
    XRootWindow(Handle, c_int) -> Xid;
    XDisplayWidth(Handle, c_int) -> c_int;
    XDisplayHeight(Handle, c_int) -> c_int;
    XInternAtom(Handle, *const c_char, c_int) -> Xid;
    XGetAtomName(Handle, Xid) -> *mut c_char;
    XFree(*mut c_void) -> c_int;
    XSync(Handle, c_int) -> c_int;
    XSetErrorHandler(Option<unsafe extern "C" fn(Handle, *mut c_void) -> c_int>) -> *mut c_void;
    XGetImage(Handle, Xid, c_int, c_int, c_uint, c_uint, c_ulong, c_int) -> *mut XImage;
    XGetGeometry(Handle, Xid, *mut Xid, *mut c_int, *mut c_int, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_int;
    XTranslateCoordinates(Handle, Xid, Xid, c_int, c_int, *mut c_int, *mut c_int, *mut Xid) -> c_int;
    XGetWindowProperty(Handle, Xid, Xid, c_long, c_long, c_int, Xid, *mut Xid, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut c_uchar) -> c_int;
    XFreePixmap(Handle, Xid) -> c_int;
}

table! { Xrandr, [c"libXrandr.so.2", c"libXrandr.so"], "libXrandr";
    XRRGetMonitors(Handle, Xid, c_int, *mut c_int) -> *mut MonitorInfo;
    XRRFreeMonitors(*mut MonitorInfo) -> ();
}

table! { Xcomposite, [c"libXcomposite.so.1", c"libXcomposite.so"], "libXcomposite";
    XCompositeNameWindowPixmap(Handle, Xid) -> Xid;
}

struct Connection {
    x: Xlib,
    display: Handle,
    root: Xid,
}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe { (self.x.XCloseDisplay)(self.display) };
    }
}

impl Connection {
    fn open() -> Result<Self, CaptureError> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err(CaptureError::Unavailable(
                "no X11 display ($DISPLAY unset)".into(),
            ));
        }
        let x = Xlib::load().ok_or_else(|| {
            CaptureError::Unavailable("cannot load libX11.so.6; install the X11 runtime".into())
        })?;
        let display = unsafe { (x.XOpenDisplay)(null()) };
        if display.is_null() {
            return Err(CaptureError::Unavailable(
                "cannot open the X11 display".into(),
            ));
        }
        unsafe { (x.XSetErrorHandler)(Some(on_x_error)) };
        let root = unsafe { (x.XRootWindow)(display, (x.XDefaultScreen)(display)) };
        Ok(Self { x, display, root })
    }

    fn atom(&self, name: &str) -> Xid {
        let Ok(c) = CString::new(name) else { return 0 };
        unsafe { (self.x.XInternAtom)(self.display, c.as_ptr(), 0) }
    }

    /// Reads a property as raw 32-bit-long items (format 32) or bytes (format 8).
    fn property(&self, window: Xid, name: &str) -> Option<(Vec<u8>, c_int, c_ulong)> {
        let mut kind = 0;
        let mut format = 0;
        let mut items = 0;
        let mut after = 0;
        let mut data: *mut c_uchar = null_mut();
        X_ERROR.store(false, Ordering::SeqCst);
        let status = unsafe {
            (self.x.XGetWindowProperty)(
                self.display,
                window,
                self.atom(name),
                0,
                1 << 16,
                0,
                0, // AnyPropertyType
                &raw mut kind,
                &raw mut format,
                &raw mut items,
                &raw mut after,
                &raw mut data,
            )
        };
        if status != 0 || data.is_null() || X_ERROR.load(Ordering::SeqCst) {
            if !data.is_null() {
                unsafe { (self.x.XFree)(data.cast()) };
            }
            return None;
        }
        let width = match format {
            8 => 1,
            16 => 2,
            // Xlib stores format-32 items as C longs.
            32 => std::mem::size_of::<c_long>(),
            _ => 0,
        };
        // SAFETY: Xlib returned `items` items of `format` bits at `data`, which isn't null here.
        let bytes = unsafe { std::slice::from_raw_parts(data, items as usize * width) }.to_vec();
        unsafe { (self.x.XFree)(data.cast()) };
        (width > 0).then_some((bytes, format, items))
    }

    fn longs(&self, window: Xid, name: &str) -> Vec<u64> {
        match self.property(window, name) {
            Some((bytes, 32, _)) => bytes
                .chunks_exact(std::mem::size_of::<c_long>())
                .map(|c| {
                    let mut raw = [0_u8; 8];
                    raw[..c.len()].copy_from_slice(c);
                    u64::from_ne_bytes(raw)
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn text(&self, window: Xid, name: &str) -> String {
        match self.property(window, name) {
            Some((bytes, 8, _)) => String::from_utf8_lossy(&bytes)
                .trim_end_matches('\0')
                .to_string(),
            _ => String::new(),
        }
    }

    fn geometry(&self, window: Xid) -> Option<Rect> {
        let (mut root, mut x, mut y, mut w, mut h, mut border, mut depth) = (0, 0, 0, 0, 0, 0, 0);
        X_ERROR.store(false, Ordering::SeqCst);
        let ok = unsafe {
            (self.x.XGetGeometry)(
                self.display,
                window,
                &raw mut root,
                &raw mut x,
                &raw mut y,
                &raw mut w,
                &raw mut h,
                &raw mut border,
                &raw mut depth,
            )
        };
        if ok == 0 || X_ERROR.load(Ordering::SeqCst) {
            return None;
        }
        let (mut rx, mut ry, mut child) = (0, 0, 0);
        unsafe {
            (self.x.XTranslateCoordinates)(
                self.display,
                window,
                self.root,
                0,
                0,
                &raw mut rx,
                &raw mut ry,
                &raw mut child,
            );
        }
        Some(Rect::new(rx as f32, ry as f32, w as f32, h as f32))
    }

    /// Reads `area` of a drawable into an RGBA pixmap.
    fn image(&self, drawable: Xid, area: (i32, i32, u32, u32)) -> Result<Pixmap, CaptureError> {
        X_ERROR.store(false, Ordering::SeqCst);
        let image = unsafe {
            (self.x.XGetImage)(
                self.display,
                drawable,
                area.0,
                area.1,
                area.2,
                area.3,
                !0,
                2, // ZPixmap
            )
        };
        unsafe { (self.x.XSync)(self.display, 0) };
        if image.is_null() || X_ERROR.load(Ordering::SeqCst) {
            if !image.is_null() {
                destroy(image);
            }
            return Err(CaptureError::Failed("XGetImage failed".into()));
        }
        let result = convert(image);
        destroy(image);
        result
    }
}

fn destroy(image: *mut XImage) {
    // SAFETY: `image` came from XGetImage; its function table owns the matching destructor.
    unsafe {
        if let Some(f) = (*image).destroy_image {
            f(image);
        }
    }
}

fn shift_of(mask: c_ulong) -> (u32, u32) {
    if mask == 0 {
        return (0, 8);
    }
    let shift = mask.trailing_zeros();
    (shift, (mask >> shift).count_ones())
}

fn convert(image: *mut XImage) -> Result<Pixmap, CaptureError> {
    // SAFETY: a non-null XImage from XGetImage; `data` holds `height * bytes_per_line` bytes.
    let img = unsafe { &*image };
    let bytes_per_pixel = (img.bits_per_pixel / 8) as usize;
    if !(3..=4).contains(&bytes_per_pixel)
        || img.width <= 0
        || img.height <= 0
        || img.data.is_null()
    {
        return Err(CaptureError::Failed("unsupported X11 image format".into()));
    }
    let (w, h, stride) = (
        img.width as usize,
        img.height as usize,
        img.bytes_per_line as usize,
    );
    // SAFETY: an XImage holds `height * bytes_per_line` bytes, and it lives until the caller
    // destroys it.
    let data = unsafe { std::slice::from_raw_parts(img.data.cast::<u8>(), h * stride) };
    let channels = [
        shift_of(img.red_mask),
        shift_of(img.green_mask),
        shift_of(img.blue_mask),
    ];
    let mut out = Pixmap::with_physical_size(w as u32, h as u32, x11_scale::scale());
    if out.data.len() != w * h * 4 {
        return Err(CaptureError::Failed("the picture is too large".into()));
    }
    for y in 0..h {
        for x in 0..w {
            let at = y * stride + x * bytes_per_pixel;
            let mut raw = [0_u8; 4];
            raw[..bytes_per_pixel].copy_from_slice(&data[at..at + bytes_per_pixel]);
            let value = if img.byte_order == 0 {
                u32::from_le_bytes(raw)
            } else {
                u32::from_be_bytes(raw) >> (8 * (4 - bytes_per_pixel))
            };
            let o = (y * w + x) * 4;
            for (c, (shift, bits)) in channels.iter().enumerate() {
                let v = (value >> shift) & ((1_u32 << bits) - 1);
                out.data[o + c] = (v * 255 / ((1_u32 << bits) - 1)) as u8;
            }
            out.data[o + 3] = 255;
        }
    }
    Ok(out)
}

/// Pixels as points.
fn points(r: Rect) -> Rect {
    let (at, end) = (
        x11_scale::point(r.x, r.y),
        x11_scale::point(r.right(), r.bottom()),
    );
    Rect::new(at.x, at.y, end.x - at.x, end.y - at.y)
}

pub(super) fn displays() -> Result<Vec<DisplayInfo>, CaptureError> {
    let mut displays = monitors()?;
    for display in &mut displays {
        display.bounds = points(display.bounds);
        display.scale = x11_scale::scale();
    }
    Ok(displays)
}

/// The part of the screen at `bounds` beside its panels, in points.
pub(super) fn work_area(bounds: Rect) -> Rect {
    let Ok(c) = Connection::open() else {
        return bounds;
    };
    let desktop = c.longs(c.root, "_NET_CURRENT_DESKTOP");
    let desktop = desktop.first().copied().unwrap_or(0);
    // Mutter says it for each screen, the others once for all of them.
    let each = c.longs(c.root, &format!("_GTK_WORKAREAS_D{desktop}"));
    let all = c.longs(c.root, "_NET_WORKAREA");
    let all = all.chunks_exact(4).nth(desktop as usize).unwrap_or(&[]);
    let told = c.longs(c.root, "_NET_DESKTOP_GEOMETRY");
    let root = c.geometry(c.root).map_or(Size::ZERO, |root| root.size());
    let of = |values: &[u64]| areas(values, late(root, &told, values));
    beside_panels(bounds, &of(&each), &of(all))
}

/// Pixels for each unit `areas` are counted in, on a root window as large as `root`. After a
/// change of the scale, KWin tells the size of the desktop and its free area in the scale before
/// it, until the next change. Until the first change its size is in points and the area, which
/// then does not fit into it, in pixels. KWin 6.8 can also tell the new size with the old area.
/// That one is as wide or as high as the desktop was, unless panels stand on two sides.
fn late(root: Size, told: &[u64], areas: &[u64]) -> f32 {
    let far = |at: usize| {
        let ends = areas
            .chunks_exact(4)
            .map(|a| a[at].saturating_add(a[at + 2]));
        ends.max().unwrap_or(0) as f32
    };
    let (right, bottom) = (far(0), far(1));
    let told = told.first().copied().unwrap_or(0) as f32;
    if told <= 0. || root.width <= 0. || root.height <= 0. {
        1.
    } else if right <= told {
        root.width / told
    } else if right <= root.width && bottom <= root.height {
        1.
    } else {
        (root.width / right).min(root.height / bottom)
    }
}

/// Left, top, width and height of each area, as points.
fn areas(values: &[u64], ratio: f32) -> Vec<Rect> {
    values
        .chunks_exact(4)
        .map(|v| {
            let [x, y, w, h] = [v[0], v[1], v[2], v[3]].map(|v| v as i64 as f32 * ratio);
            points(Rect::new(x, y, w, h))
        })
        .collect()
}

/// `screen` without its panels, from the free area of each screen or else of all together.
fn beside_panels(screen: Rect, each: &[Rect], all: &[Rect]) -> Rect {
    let size = |r: &Rect| r.width * r.height;
    each.iter()
        .chain(all.iter().filter(|_| each.is_empty()))
        .filter_map(|area| screen.intersection(area))
        .max_by(|a, b| size(a).total_cmp(&size(b)))
        .unwrap_or(screen)
}

/// The screens, in pixels.
fn monitors() -> Result<Vec<DisplayInfo>, CaptureError> {
    let c = Connection::open()?;
    if let Some(randr) = Xrandr::load() {
        let mut count = 0;
        let monitors = unsafe { (randr.XRRGetMonitors)(c.display, c.root, 1, &raw mut count) };
        if !monitors.is_null() {
            // SAFETY: XRandR returned `count` monitors, freed below after the last use.
            let list = unsafe { std::slice::from_raw_parts(monitors, count.max(0) as usize) };
            let mut out: Vec<DisplayInfo> = list
                .iter()
                .enumerate()
                .map(|(n, m)| {
                    let name = unsafe { (c.x.XGetAtomName)(c.display, m.name) };
                    let label = if name.is_null() {
                        format!("Display {}", n + 1)
                    } else {
                        // SAFETY: a name of an atom ends with a zero byte. It is freed after the
                        // copy.
                        let s = unsafe { CStr::from_ptr(name) }
                            .to_string_lossy()
                            .into_owned();
                        unsafe { (c.x.XFree)(name.cast()) };
                        s
                    };
                    DisplayInfo {
                        id: n as u32 + 1,
                        name: label,
                        bounds: Rect::new(m.x as f32, m.y as f32, m.width as f32, m.height as f32),
                        scale: 1.0,
                        primary: m.primary != 0,
                    }
                })
                .collect();
            unsafe { (randr.XRRFreeMonitors)(monitors) };
            if !out.is_empty() {
                if !out.iter().any(|d| d.primary) {
                    out[0].primary = true;
                }
                out.sort_by_key(|d| !d.primary);
                return Ok(out);
            }
        }
    }
    let screen = unsafe { (c.x.XDefaultScreen)(c.display) };
    let (w, h) = unsafe {
        (
            (c.x.XDisplayWidth)(c.display, screen),
            (c.x.XDisplayHeight)(c.display, screen),
        )
    };
    Ok(vec![DisplayInfo {
        id: 1,
        name: "Screen".into(),
        bounds: Rect::new(0.0, 0.0, w as f32, h as f32),
        scale: 1.0,
        primary: true,
    }])
}

pub(super) fn windows() -> Result<Vec<WindowInfo>, CaptureError> {
    let c = Connection::open()?;
    let mut ids = c.longs(c.root, "_NET_CLIENT_LIST_STACKING");
    ids.reverse(); // bottom-to-top becomes front-to-back
    if ids.is_empty() {
        ids = c.longs(c.root, "_NET_CLIENT_LIST");
    }
    let hidden = c.atom("_NET_WM_STATE_HIDDEN");
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let bounds = points(c.geometry(id)?);
            let mut title = c.text(id, "_NET_WM_NAME");
            if title.is_empty() {
                title = c.text(id, "WM_NAME");
            }
            // WM_CLASS is "instance\0Class\0": the class names the application.
            let class = c.text(id, "WM_CLASS");
            let owner = class.rsplit('\0').next().unwrap_or("").to_string();
            let owner = if owner.is_empty() {
                class.split('\0').next().unwrap_or("").to_string()
            } else {
                owner
            };
            let state = c.longs(id, "_NET_WM_STATE");
            Some(WindowInfo {
                id,
                title,
                owner,
                owner_pid: c.longs(id, "_NET_WM_PID").first().copied().unwrap_or(0) as u32,
                bounds,
                layer: 0,
                on_screen: !state.contains(&hidden),
            })
        })
        .collect())
}

pub(super) fn capture(target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    let c = Connection::open()?;
    match target {
        CaptureTarget::Display(id) => {
            let d = monitors()?
                .into_iter()
                .find(|d| d.id == *id)
                .ok_or(CaptureError::NotFound)?;
            c.image(
                c.root,
                (
                    d.bounds.x as i32,
                    d.bounds.y as i32,
                    d.bounds.width as u32,
                    d.bounds.height as u32,
                ),
            )
        }
        CaptureTarget::Window(id) => {
            let bounds = c.geometry(*id).ok_or(CaptureError::NotFound)?;
            let area = (
                0,
                0,
                bounds.width.max(1.0) as u32,
                bounds.height.max(1.0) as u32,
            );
            // A named composite pixmap holds the window's own contents even when covered.
            if let Some(comp) = Xcomposite::load() {
                X_ERROR.store(false, Ordering::SeqCst);
                let pixmap = unsafe { (comp.XCompositeNameWindowPixmap)(c.display, *id) };
                unsafe { (c.x.XSync)(c.display, 0) };
                if pixmap != 0 && !X_ERROR.load(Ordering::SeqCst) {
                    let shot = c.image(pixmap, area);
                    unsafe { (c.x.XFreePixmap)(c.display, pixmap) };
                    if shot.is_ok() {
                        return shot;
                    }
                }
            }
            c.image(*id, area)
        }
        _ => Err(CaptureError::Failed(
            "compose screens through capture_with".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_are_left_out_of_the_screen_they_are_on() {
        let left = Rect::new(0., 0., 1920., 1200.);
        let right = Rect::new(1920., 0., 1280., 1024.);
        let each = [
            Rect::new(0., 32., 1920., 1168.),
            Rect::new(1920., 0., 1280., 1024.),
        ];
        assert_eq!(beside_panels(left, &each, &[left]), each[0]);
        assert_eq!(beside_panels(right, &each, &[left]), right);
        let all = [Rect::new(0., 0., 3200., 1154.)];
        assert_eq!(beside_panels(left, &[], &all).height, 1154.);
        assert_eq!(beside_panels(right, &[], &all), right);
        assert_eq!(beside_panels(right, &[], &[]), right);
    }

    #[test]
    fn the_free_area_is_right_after_a_change_of_the_scale() {
        // The size and free area Plasma tells for a screen of 1920 x 1200 with a panel of 46.
        let free = |told: [u64; 2], area: [u64; 4]| {
            areas(&area, late(Size::new(1920., 1200.), &told, &area))[0]
                .bottom()
                .round()
        };
        let all = areas(&[0, 0, 1920, 1154], 1.)[0].bottom().round();
        assert_eq!(
            free([1920, 1200], [0, 0, 3840, 2308]),
            all,
            "6.8, 200 to 100 %"
        );
        assert_eq!(free([1920, 1200], [0, 0, 1920, 1154]), all, "never changed");
        assert_eq!(free([2880, 1800], [0, 0, 2880, 1731]), all, "150 to 100 %");
        assert_eq!(free([1536, 960], [0, 0, 1536, 923]), all, "100 to 125 %");
        assert_eq!(
            free([1829, 1143], [0, 0, 1920, 1154]),
            all,
            "105 % at the start"
        );
    }

    #[test]
    fn the_screens_can_be_asked_for_again_and_again() {
        // Needs a display, such as Xvfb. The first answer used to end the program.
        for _ in 0..3 {
            let Ok(screens) = displays() else { return };
            assert!(screens.iter().any(|s| s.primary && s.bounds.width > 0.));
        }
    }
}
