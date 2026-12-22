//! Where the window ends, for popups that open inside it.

use crate::Rect;
use std::cell::Cell;

thread_local! {
    static WINDOW: Cell<Option<Rect>> = const { Cell::new(None) };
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
