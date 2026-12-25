//! Where the window ends, for popups that open inside it.

use crate::Rect;
use std::cell::Cell;

thread_local! {
    static WINDOW: Cell<Option<Rect>> = const { Cell::new(None) };
    static VISIBLE: Cell<Option<Rect>> = const { Cell::new(None) };
}

/// The window whose widgets are being laid out or are handling input, in window coordinates.
///
/// Popups flip and scroll to stay inside it when the application gave them no bounds of their
/// own. `None` outside a host, where a popup has all the room it wants.
#[must_use]
pub fn window_viewport() -> Option<Rect> {
    WINDOW.get()
}

/// Runs `body` with `window` as [`window_viewport`]. Every built-in host does this around layout
/// and input. Use it when driving widgets without a host.
pub fn with_window_viewport<R>(window: Rect, body: impl FnOnce() -> R) -> R {
    with(Some(window), body)
}

/// Runs `body` as if no host was at work, so popups take all the room they want.
pub(crate) fn without_window<R>(body: impl FnOnce() -> R) -> R {
    with(None, body)
}

fn with<R>(window: Option<Rect>, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<Rect>);
    impl Drop for Restore {
        fn drop(&mut self) {
            WINDOW.set(self.0);
        }
    }
    let _restore = Restore(WINDOW.replace(window));
    body()
}

/// The part of the window that shows the widgets being laid out or handling input: the window, or
/// what a scroll area around them leaves of it. `None` outside a host.
///
/// An animation whose bounds lie outside asks for no frames. A scroll area lays its content out
/// again when it moves, so the animation goes on as soon as it comes back.
#[must_use]
pub fn visible_area() -> Option<Rect> {
    match (VISIBLE.get(), WINDOW.get()) {
        (Some(area), Some(window)) => Some(area.intersection(&window).unwrap_or(Rect::ZERO)),
        (area, window) => area.or(window),
    }
}

/// Whether any of `bounds` can be seen. Always true outside a host.
pub(crate) fn is_visible(bounds: Rect) -> bool {
    visible_area().is_none_or(|area| area.intersection(&bounds).is_some())
}

/// Runs `body` with [`visible_area`] narrowed to `area`. A container that clips its content does
/// this around layout and input.
pub fn with_visible_area<R>(area: Rect, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<Rect>);
    impl Drop for Restore {
        fn drop(&mut self) {
            VISIBLE.set(self.0);
        }
    }
    let narrowed = match visible_area() {
        Some(outer) => outer.intersection(&area).unwrap_or(Rect::ZERO),
        None => area,
    };
    let _restore = Restore(VISIBLE.replace(Some(narrowed)));
    body()
}
