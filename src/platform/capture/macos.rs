//! macOS capture through CoreGraphics images and the window server's window list.

// SAFETY, for each `unsafe` block here without a reason of its own: a C function of a system
// framework is called with the signature of its header; references are checked for null first and
// released once, when they came from a `Create` or `Copy` function; out pointers and buffers are
// live, with their own length.

use super::{CaptureError, CaptureTarget, DisplayInfo, WindowInfo};
use crate::geometry::Rect;
use crate::paint::Pixmap;
use std::ffi::{CString, c_char, c_void};

type CfRef = *mut c_void;

use crate::platform::macos::{NSPoint as CgPoint, NSRect as CgRect, NSSize as CgSize};

/// `CGRectNull`: the window image covers the window's own bounds.
const RECT_NULL: CgRect = CgRect {
    origin: CgPoint {
        x: f64::INFINITY,
        y: f64::INFINITY,
    },
    size: CgSize {
        width: 0.0,
        height: 0.0,
    },
};

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

type DisplayImage = unsafe extern "C" fn(u32) -> CfRef;
type WindowImage = unsafe extern "C" fn(CgRect, u32, u32, u32) -> CfRef;

/// A function looked up when first needed. Both capture calls are deprecated: a strong
/// link to one that a later macOS removes would stop the whole app from launching.
fn lookup(name: &std::ffi::CStr) -> Result<*mut c_void, CaptureError> {
    // `RTLD_DEFAULT`: CoreGraphics is linked, so its symbols are searchable.
    let default = -2isize as *mut c_void;
    // SAFETY: a NUL-terminated name.
    let symbol = unsafe { dlsym(default, name.as_ptr()) };
    if symbol.is_null() {
        Err(CaptureError::Failed(format!(
            "this macOS has no {}",
            name.to_string_lossy()
        )))
    } else {
        Ok(symbol)
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CfRef);
    fn CFArrayGetCount(array: CfRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
    fn CFDictionaryGetValue(dict: CfRef, key: CfRef) -> CfRef;
    fn CFStringCreateWithCString(alloc: CfRef, text: *const c_char, encoding: u32) -> CfRef;
    fn CFStringGetCString(s: CfRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFNumberGetValue(number: CfRef, kind: isize, out: *mut c_void) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGGetActiveDisplayList(max: u32, out: *mut u32, count: *mut u32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(id: u32) -> CgRect;
    fn CGDisplayCopyDisplayMode(id: u32) -> CfRef;
    fn CGDisplayModeGetPixelWidth(mode: CfRef) -> usize;
    fn CGDisplayModeRelease(mode: CfRef);
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CfRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CfRef, rect: *mut CgRect) -> bool;
    fn CGImageGetWidth(image: CfRef) -> usize;
    fn CGImageGetHeight(image: CfRef) -> usize;
    fn CGColorSpaceCreateDeviceRGB() -> CfRef;
    fn CGColorSpaceRelease(space: CfRef);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row_bytes: usize,
        space: CfRef,
        info: u32,
    ) -> CfRef;
    fn CGContextDrawImage(ctx: CfRef, rect: CgRect, image: CfRef);
    fn CGContextRelease(ctx: CfRef);
}

const UTF8: u32 = 0x0800_0100;
const NUMBER_SINT64: isize = 4;
const NUMBER_FLOAT64: isize = 6;
/// `kCGImageAlphaPremultipliedLast`.
const RGBA_PREMULTIPLIED: u32 = 1;

pub(super) fn permitted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub(super) fn request() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

struct Owned(CfRef);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn key(name: &str) -> Owned {
    let text = CString::new(name).unwrap_or_default();
    Owned(unsafe { CFStringCreateWithCString(std::ptr::null_mut(), text.as_ptr(), UTF8) })
}

fn string_of(value: CfRef) -> String {
    if value.is_null() {
        return String::new();
    }
    let mut buf = vec![0 as c_char; 1024];
    let ok = unsafe { CFStringGetCString(value, buf.as_mut_ptr(), buf.len() as isize, UTF8) };
    if ok == 0 {
        return String::new();
    }
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn int_of(value: CfRef) -> Option<i64> {
    if value.is_null() {
        return None;
    }
    let mut out = 0_i64;
    let ok = unsafe { CFNumberGetValue(value, NUMBER_SINT64, (&raw mut out).cast()) };
    (ok != 0).then_some(out)
}

fn float_of(value: CfRef) -> Option<f64> {
    if value.is_null() {
        return None;
    }
    let mut out = 0_f64;
    let ok = unsafe { CFNumberGetValue(value, NUMBER_FLOAT64, (&raw mut out).cast()) };
    (ok != 0).then_some(out)
}

fn to_rect(r: CgRect) -> Rect {
    Rect::new(
        r.origin.x as f32,
        r.origin.y as f32,
        r.size.width as f32,
        r.size.height as f32,
    )
}

fn display_ids() -> Vec<u32> {
    let mut count = 0_u32;
    unsafe { CGGetActiveDisplayList(0, std::ptr::null_mut(), &raw mut count) };
    let mut ids = vec![0_u32; count as usize];
    let ok = unsafe { CGGetActiveDisplayList(count, ids.as_mut_ptr(), &raw mut count) };
    if ok != 0 {
        return Vec::new();
    }
    ids.truncate(count as usize);
    ids
}

pub(super) fn displays() -> Result<Vec<DisplayInfo>, CaptureError> {
    let main = unsafe { CGMainDisplayID() };
    let mut out: Vec<DisplayInfo> = display_ids()
        .into_iter()
        .enumerate()
        .map(|(n, id)| {
            let bounds = unsafe { CGDisplayBounds(id) };
            let mode = unsafe { CGDisplayCopyDisplayMode(id) };
            let pixels = if mode.is_null() {
                bounds.size.width
            } else {
                let w = unsafe { CGDisplayModeGetPixelWidth(mode) } as f64;
                unsafe { CGDisplayModeRelease(mode) };
                w
            };
            DisplayInfo {
                id,
                name: format!("Display {}", n + 1),
                bounds: to_rect(bounds),
                scale: if bounds.size.width > 0.0 {
                    (pixels / bounds.size.width) as f32
                } else {
                    1.0
                },
                primary: id == main,
            }
        })
        .collect();
    out.sort_by_key(|d| !d.primary);
    if out.is_empty() {
        return Err(CaptureError::Unavailable("no active displays".into()));
    }
    Ok(out)
}

/// The part of the screen at `bounds` beside the Dock and the menu bar. AppKit answers on the main
/// thread only; elsewhere it is the whole screen.
pub(super) fn work_area(bounds: Rect) -> Rect {
    use crate::platform::macos::{cls, msg_id, msg_rect, msg_void, pthread_main_np, sel};
    if unsafe { pthread_main_np() } == 0 {
        return bounds;
    }
    // SAFETY: on the main thread, with classes and selectors of every macOS and a pool of our own.
    let screens: Vec<(CgRect, CgRect)> = unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let list = msg_id(cls("NSScreen"), sel("screens"));
        let found = crate::platform::macos_native::objects(list)
            .map(|s| (msg_rect(s, sel("frame")), msg_rect(s, sel("visibleFrame"))))
            .collect();
        msg_void(pool, sel("drain"));
        found
    };
    // AppKit counts up from the bottom of the first screen.
    let Some(floor) = screens.first().map(|(frame, _)| frame.size.height) else {
        return bounds;
    };
    let down = |mut r: CgRect| {
        r.origin.y = floor - r.origin.y - r.size.height;
        to_rect(r)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1.;
    screens
        .into_iter()
        .map(|(frame, free)| (down(frame), down(free)))
        .find(|(f, _)| {
            near(f.x, bounds.x)
                && near(f.y, bounds.y)
                && near(f.width, bounds.width)
                && near(f.height, bounds.height)
        })
        .and_then(|(_, free)| free.intersection(&bounds))
        .unwrap_or(bounds)
}

pub(super) fn windows() -> Result<Vec<WindowInfo>, CaptureError> {
    // OnScreenOnly | ExcludeDesktopElements, front to back.
    let list = Owned(unsafe { CGWindowListCopyWindowInfo((1 << 0) | (1 << 4), 0) });
    if list.0.is_null() {
        return Err(CaptureError::Unavailable("no window list".into()));
    }
    let (number, owner, pid, name, bounds, layer, onscreen) = (
        key("kCGWindowNumber"),
        key("kCGWindowOwnerName"),
        key("kCGWindowOwnerPID"),
        key("kCGWindowName"),
        key("kCGWindowBounds"),
        key("kCGWindowLayer"),
        key("kCGWindowIsOnscreen"),
    );
    let count = unsafe { CFArrayGetCount(list.0) };
    let mut out = Vec::new();
    for i in 0..count {
        let dict = unsafe { CFArrayGetValueAtIndex(list.0, i) };
        let get = |k: &Owned| unsafe { CFDictionaryGetValue(dict, k.0) };
        let Some(id) = int_of(get(&number)) else {
            continue;
        };
        let mut rect = RECT_NULL;
        let b = get(&bounds);
        if b.is_null() || !unsafe { CGRectMakeWithDictionaryRepresentation(b, &raw mut rect) } {
            continue;
        }
        out.push(WindowInfo {
            id: id as u64,
            title: string_of(get(&name)),
            owner: string_of(get(&owner)),
            owner_pid: int_of(get(&pid)).unwrap_or(0) as u32,
            bounds: to_rect(rect),
            layer: int_of(get(&layer)).unwrap_or(0) as i32,
            // Absent for windows the list reports only because they are on screen.
            on_screen: float_of(get(&onscreen)).is_none_or(|v| v != 0.0),
        });
    }
    Ok(out)
}

/// Draws a CGImage into an RGBA pixmap, un-premultiplying alpha.
fn pixmap_of(image: CfRef, scale: f32) -> Result<Pixmap, CaptureError> {
    let (w, h) = unsafe { (CGImageGetWidth(image), CGImageGetHeight(image)) };
    if w == 0 || h == 0 {
        return Err(CaptureError::Failed("empty image".into()));
    }
    let mut data = vec![0_u8; w * h * 4];
    unsafe {
        let space = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space,
            RGBA_PREMULTIPLIED,
        );
        CGColorSpaceRelease(space);
        if ctx.is_null() {
            return Err(CaptureError::Failed("no bitmap context".into()));
        }
        CGContextDrawImage(
            ctx,
            CgRect {
                origin: CgPoint { x: 0.0, y: 0.0 },
                size: CgSize {
                    width: w as f64,
                    height: h as f64,
                },
            },
            image,
        );
        CGContextRelease(ctx);
    }
    for px in data.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let mut pixmap = Pixmap::with_physical_size(w as u32, h as u32, scale);
    if pixmap.data.len() != data.len() {
        return Err(CaptureError::Failed("the picture is too large".into()));
    }
    pixmap.data = data;
    Ok(pixmap)
}

fn image_result(image: CfRef, scale: f32) -> Result<Pixmap, CaptureError> {
    if image.is_null() {
        return Err(CaptureError::Failed(
            "the window server returned no image".into(),
        ));
    }
    let owned = Owned(image);
    let result = pixmap_of(image, scale);
    drop(owned);
    result
}

pub(super) fn capture(target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    // Without permission the window server can return an image that silently lacks other
    // applications' windows, so ask before capturing.
    if !permitted() {
        return Err(CaptureError::PermissionDenied);
    }
    match target {
        CaptureTarget::Display(id) => {
            let info = displays()?
                .into_iter()
                .find(|d| d.id == *id)
                .ok_or(CaptureError::NotFound)?;
            let symbol = lookup(c"CGDisplayCreateImage")?;
            // SAFETY: the symbol is CoreGraphics' function of this signature.
            let create = unsafe { std::mem::transmute::<*mut c_void, DisplayImage>(symbol) };
            // SAFETY: a display id from the active list.
            image_result(unsafe { create(info.id) }, info.scale)
        }
        CaptureTarget::Window(id) => {
            let info = windows()?
                .into_iter()
                .find(|w| w.id == *id)
                .ok_or(CaptureError::NotFound)?;
            // IncludingWindow (8), BoundsIgnoreFraming (1): the window alone, without shadow.
            let symbol = lookup(c"CGWindowListCreateImage")?;
            // SAFETY: the symbol is CoreGraphics' function of this signature.
            let create = unsafe { std::mem::transmute::<*mut c_void, WindowImage>(symbol) };
            // SAFETY: plain values.
            let image = unsafe { create(RECT_NULL, 1 << 3, *id as u32, 1) };
            let width = if image.is_null() {
                0
            } else {
                unsafe { CGImageGetWidth(image) }
            };
            let scale = if info.bounds.width > 0.0 && width > 0 {
                width as f32 / info.bounds.width
            } else {
                1.0
            };
            image_result(image, scale)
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
    fn the_capture_functions_are_found_at_run_time() {
        assert!(lookup(c"CGDisplayCreateImage").is_ok());
        assert!(lookup(c"CGWindowListCreateImage").is_ok());
        assert!(lookup(c"CGNoSuchFunction").is_err());
    }
}
