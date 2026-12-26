//! How large everything is drawn, as a browser zooms a page.
//!
//! A program asks for it with [`set_zoom`]. Windows then have fewer points of more pixels each, so
//! text, controls and the space around them grow together and layouts answer as they do in a
//! smaller window. Points stay the unit everywhere else: no widget has to know.
//!
//! A text size set in the system comes on top in the same way: through the resolution that Linux
//! desktops publish, and through the setting under Accessibility on Windows.

use std::sync::atomic::{AtomicU32, Ordering};

/// The smallest and the largest zoom.
pub const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 0.5..=3.0;

/// The zoom as bits, 0 before anyone asked for one.
static ZOOM: AtomicU32 = AtomicU32::new(0);

/// How large everything is drawn. 1 is the size the system gives.
#[must_use]
pub fn zoom() -> f32 {
    match ZOOM.load(Ordering::Relaxed) {
        0 => 1.0,
        bits => f32::from_bits(bits),
    }
}

/// Draws everything `factor` times as large as the system gives, within [`ZOOM_RANGE`]. Open
/// windows keep their size on the screen and follow with their next frame, so ask for a repaint.
/// True when it changed. In a browser the page's own zoom does this, and the call has no effect.
pub fn set_zoom(factor: f32) -> bool {
    if !factor.is_finite() {
        return false;
    }
    let factor = factor.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
    let before = zoom();
    ZOOM.store(factor.to_bits(), Ordering::Relaxed);
    before != factor
}

/// The smallest size of a window that asked for `points`. It grows with the zoom, but never so far
/// that the window no longer fits on a small screen.
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn least(points: f32, zoom: f32) -> f32 {
    const FITS: f32 = 640.;
    (points * zoom).min(FITS).max(points)
}

/// Pixels per point for one Windows window. A missing DPI uses the desktop
/// factor. Neither the cached desktop scale nor a previous frame includes zoom here.
#[cfg(any(target_os = "windows", test))]
pub(super) fn window_scale(dpi: u32, desktop: f32, zoom: f32) -> f32 {
    let system = if dpi == 0 {
        desktop
    } else {
        (dpi as f32 / 96.).clamp(1., 5.)
    };
    system * zoom
}

/// The zoom of the program together with the text size of the system, which Windows gives in percent
/// and does not apply itself. Both at their most would leave no room for anything, so what the
/// program may ask for is the limit for both.
#[cfg(any(target_os = "windows", test))]
pub(super) fn with_text_size(zoom: f32, percent: Option<u32>) -> f32 {
    let text = percent.map_or(1., |p| p.clamp(100, 225) as f32 / 100.);
    (zoom * text).min(ZOOM_RANGE.end().max(zoom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_between_monitors_keeps_the_requested_zoom() {
        // A window at 200% moves from a 150% screen to a 100% one and back.
        for (dpi, expected) in [(144, 3.), (96, 2.), (144, 3.), (0, 2.5)] {
            assert_eq!(window_scale(dpi, 1.25, 2.), expected);
        }
    }

    #[test]
    fn a_text_size_set_in_the_system_enlarges_the_window_and_what_the_program_zooms() {
        for (zoom, percent, expected) in [
            (1., None, 1.),
            (1., Some(100), 1.),
            (1., Some(150), 1.5),
            (2., Some(125), 2.5),
            (2., Some(225), 3.),
            (0.8, Some(0), 0.8),
        ] {
            assert_eq!(
                with_text_size(zoom, percent),
                expected,
                "{zoom} {percent:?}"
            );
        }
    }

    #[test]
    fn the_least_size_grows_with_the_zoom_until_a_small_screen_is_full() {
        assert_eq!(least(300., 1.), 300.);
        assert_eq!(least(300., 2.), 600.);
        assert_eq!(least(400., 2.), 640.);
        assert_eq!(least(900., 2.), 900.);
    }
}
