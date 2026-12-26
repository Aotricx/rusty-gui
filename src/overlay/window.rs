//! Where the window ends, for popups that open inside it.

use crate::{Insets, Rect};
use std::cell::Cell;

thread_local! {
    static WINDOW: Cell<Option<Rect>> = const { Cell::new(None) };
    static SAFE: Cell<Insets> = const { Cell::new(Insets::ZERO) };
    static KEYBOARD: Cell<f32> = const { Cell::new(0.) };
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

/// How much of each side of the window the system draws over: a status bar, a camera, the bar to
/// leave the app. Zero on a computer, and on a phone unless the app asked for all of the screen
/// with [`PortableHost::edge_to_edge`](crate::platform::portable::PortableHost::edge_to_edge).
///
/// Draw what lies behind up to the edge, and keep text and controls inside. A scroll area that
/// reaches the lower edge does that by itself.
#[must_use]
pub fn safe_area() -> Insets {
    SAFE.get()
}
pub(crate) fn set_safe_area(area: Insets) {
    SAFE.set(area);
}
/// The part of the window that the system does not draw over, where menus and popovers open.
pub(crate) fn popup_area() -> Option<Rect> {
    WINDOW.get().map(|window| window.inset(SAFE.get()))
}
/// How far the keyboard on the screen of a phone reaches over the app, counted from the end of the
/// [`safe_area`] without it. The window ends above the keyboard, so nothing has to keep clear of it.
/// What belongs to the lower edge of the screen, such as a [`TabBar`](crate::TabBar), makes itself
/// lower by as much, and so stays behind the keyboard.
#[must_use]
pub fn keyboard_height() -> f32 {
    KEYBOARD.get()
}
pub(crate) fn set_keyboard_height(height: f32) {
    KEYBOARD.set(height);
}
/// How much of the lower end of a scroll area at `bounds` the system draws over, so that its
/// content can scroll out from there.
pub(crate) fn covered_below(bounds: Rect) -> f32 {
    let bottom = SAFE.get().bottom;
    if bottom <= 0. {
        return 0.;
    }
    WINDOW.get().map_or(0., |window| {
        (bounds.bottom() - (window.bottom() - bottom)).clamp(0., bottom)
    })
}

/// The part of a scroll area at `bounds` that the system does not draw over. What gets the keyboard
/// is brought into view here.
pub(crate) fn uncovered(bounds: Rect) -> Rect {
    Rect {
        height: bounds.height - covered_below(bounds),
        ..bounds
    }
}

/// How high the content of a list or text at `bounds` counts that scrolls by itself, so that its
/// last line can leave the part the system draws over. Inside of a page that scrolls, one that shows
/// everything has nothing to scroll: the page does that.
pub(crate) fn scrolled_height(content: f32, bounds: Rect) -> f32 {
    if content > bounds.height || VISIBLE.get().is_none() {
        content + covered_below(bounds)
    } else {
        content
    }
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
