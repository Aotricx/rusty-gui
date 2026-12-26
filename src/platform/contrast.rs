//! Whether the person asked the system for more contrast or less transparency.

use std::sync::atomic::{AtomicBool, Ordering};

/// What the page around a program in a browser said.
static PAGE: AtomicBool = AtomicBool::new(false);

/// Whether the person asked the system for more contrast: "Increase contrast" on a Mac, a contrast
/// theme on Windows, "High contrast" on a Linux desktop, and the browser's own answer on the web.
/// [`crate::Theme::with_more_contrast`] is the look for it.
///
/// On Linux this asks another program and can take a moment.
#[must_use]
pub fn more_contrast() -> bool {
    #[cfg(target_os = "macos")]
    let system = super::macos::increase_contrast();
    #[cfg(target_os = "windows")]
    let system = super::windows::high_contrast();
    #[cfg(target_os = "linux")]
    let system = super::appearance::prefers_contrast();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let system = false;
    system || PAGE.load(Ordering::Relaxed)
}

/// Takes the answer of the page around the program.
#[doc(hidden)]
pub fn page_asks_for_contrast(on: bool) {
    PAGE.store(on, Ordering::Relaxed);
}

static SOLID: AtomicBool = AtomicBool::new(false);

/// Whether the person prefers solid panels. Reads Reduce Transparency on macOS,
/// Transparency effects on Windows, and prefers-reduced-transparency in a browser.
/// Other systems default to transparent surfaces being allowed.
#[must_use]
pub fn reduced_transparency() -> bool {
    #[cfg(target_os = "macos")]
    let system = super::macos::reduce_transparency();
    #[cfg(target_os = "windows")]
    let system = super::windows::reduce_transparency();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let system = false;
    system || SOLID.load(Ordering::Relaxed)
}

/// Takes the transparency preference of the page around the program.
#[doc(hidden)]
pub fn page_asks_for_reduced_transparency(on: bool) {
    SOLID.store(on, Ordering::Relaxed);
}
