//! Points and pixels on Windows.
//!
//! A window draws with as many pixels for a point as its screen has, and follows when it moves to
//! another screen or the person changes the setting. Everything that has a place on the desktop
//! counts with the factor of the main screen instead: Windows hands out one steady set of places
//! for that, in which screens with another factor neither overlap nor leave gaps. Panels live in
//! it too, so what a program computes from a screen fits on that screen.
//!
//! Which of the two counts belongs to the thread, and Windows sets it to that of the window whose
//! message it delivers. So code that asks for places says which one it means with [`Places`].
#![allow(clashing_extern_declarations)]

use crate::Point;
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
};

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn SetThreadDpiAwarenessContext(context: Handle) -> Handle;
    fn GetWindowDpiAwarenessContext(hwnd: Handle) -> Handle;
    fn GetDpiForWindow(hwnd: Handle) -> u32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: Handle, which: i32) -> i32;
}

/// Which places the calling thread counts with until this is dropped.
pub(crate) struct Places(Handle);

impl Places {
    fn set(context: Handle) -> Self {
        // The program must have said before that it draws for high resolution.
        scale();
        // SAFETY: a plain call. An unknown context answers null and changes nothing.
        Self(unsafe { SetThreadDpiAwarenessContext(context) })
    }

    /// Those of the desktop, in which [`scale`] counts.
    pub(crate) fn desktop() -> Self {
        // DPI_AWARENESS_CONTEXT_SYSTEM_AWARE
        Self::set(-2_isize as Handle)
    }

    /// Real pixels, for windows that follow their screen.
    pub(crate) fn screen() -> Self {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        Self::set(-4_isize as Handle)
    }

    /// Those `hwnd` counts with.
    pub(crate) fn of(hwnd: Handle) -> Self {
        // SAFETY: a plain call, null for a window that is gone.
        Self::set(unsafe { GetWindowDpiAwarenessContext(hwnd) })
    }
}

impl Drop for Places {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: what the thread had before.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// Pixels per point on the desktop, which is the factor of the main screen for the whole run. The
/// first call must come before the first window and before anything that asks for a place on the
/// screen. A choice the program made before stays.
pub(crate) fn scale() -> f32 {
    const LOGPIXELSX: i32 = 88;
    static SCALE: OnceLock<f32> = OnceLock::new();
    *SCALE.get_or_init(|| {
        // SAFETY: plain calls. The screen's context is given back.
        let dots = unsafe {
            SetProcessDPIAware();
            let screen = GetDC(null_mut());
            let dots = GetDeviceCaps(screen, LOGPIXELSX);
            ReleaseDC(null_mut(), screen);
            dots
        };
        super::zoom::window_scale(dots.max(0) as u32, 1., 1.)
    })
}

/// Settings > Accessibility > Text size in percent, 0 before it was read.
static TEXT_SIZE: AtomicU32 = AtomicU32::new(0);

/// Reads the text size again, as after the person changed a setting.
pub(crate) fn refresh_text_size() -> u32 {
    let set = super::win32::person_setting(r"Software\Microsoft\Accessibility", "TextScaleFactor");
    let percent = set.filter(|p| *p > 0).unwrap_or(100);
    TEXT_SIZE.store(percent, Ordering::Relaxed);
    percent
}

/// How large a window draws: what the program zooms, and the text size of the person.
pub(crate) fn zoom() -> f32 {
    let percent = match TEXT_SIZE.load(Ordering::Relaxed) {
        0 => refresh_text_size(),
        percent => percent,
    };
    super::zoom::with_text_size(super::zoom(), Some(percent))
}

/// Pixels per point before the application zooms, for the initial window size.
pub(crate) fn physical(hwnd: Handle) -> f32 {
    // SAFETY: a plain call, zero for a window that is gone.
    super::zoom::window_scale(unsafe { GetDpiForWindow(hwnd) }, scale(), 1.)
}

/// Drawing, input and UI Automation share this window's zoomed scale.
pub(crate) fn of(hwnd: Handle) -> f32 {
    // SAFETY: a plain call, zero for a window that is gone.
    factor(unsafe { GetDpiForWindow(hwnd) })
}

/// Drawing scale supplied by a change of monitor.
pub(crate) fn factor(dpi: u32) -> f32 {
    super::zoom::window_scale(dpi, scale(), zoom())
}

/// Whole pixels of a length or place on the desktop in points.
pub(crate) fn pixels(points: f32) -> i32 {
    (points * scale()).round() as i32
}

/// A place on the desktop in points.
pub(crate) fn point(x: i32, y: i32) -> Point {
    Point::new(x as f32 / scale(), y as f32 / scale())
}
