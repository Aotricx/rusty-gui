//! Where the keyboard is drawn. A screen often keeps the focus of its controls to itself, so the
//! window only knows that the screen has the keyboard. The ring around the control says which one.
use crate::Rect;
use std::cell::Cell;

thread_local! {
    static RING: Cell<Option<Rect>> = const { Cell::new(None) };
}

/// Notes a ring that is being painted. The last one of a frame lies on top.
pub(crate) fn note(rect: Rect) {
    RING.set(Some(rect));
}

/// The ring `paint` drew last, in window coordinates.
pub(crate) fn of<R>(paint: impl FnOnce() -> R) -> (R, Option<Rect>) {
    let before = RING.take();
    let painted = paint();
    (painted, RING.replace(before))
}
