//! Points and pixels on Windows.
//!
//! The app says once that it draws for high resolution itself. Before, Windows stretched its
//! windows and all text was soft. The factor is the one of the main screen for the whole run:
//! Windows adapts the windows on a screen with another one.
#![allow(clashing_extern_declarations)]

use crate::Point;
use std::{ffi::c_void, ptr::null_mut, sync::OnceLock};

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn GetDC(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, dc: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: *mut c_void, which: i32) -> i32;
}

/// Pixels per point, with the zoom the program asked for. The first call must come before the first window and before anything that
/// asks for a place on the screen. A choice the program made before stays.
pub(crate) fn scale() -> f32 {
    const LOGPIXELSX: i32 = 88;
    static SCALE: OnceLock<f32> = OnceLock::new();
    let screen = *SCALE.get_or_init(|| {
        // SAFETY: plain calls. The screen's context is given back.
        let dots = unsafe {
            SetProcessDPIAware();
            let screen = GetDC(null_mut());
            let dots = GetDeviceCaps(screen, LOGPIXELSX);
            ReleaseDC(null_mut(), screen);
            dots
        };
        (dots as f32 / 96.).clamp(1., 4.)
    });
    screen * super::zoom()
}

/// Whole pixels of a length or place in points.
pub(crate) fn pixels(points: f32) -> i32 {
    (points * scale()).round() as i32
}

/// A place in points.
pub(crate) fn point(x: i32, y: i32) -> Point {
    Point::new(x as f32 / scale(), y as f32 / scale())
}
