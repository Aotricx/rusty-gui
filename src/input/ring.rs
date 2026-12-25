//! Where the keyboard is drawn. A screen often keeps the focus of its controls to itself, so the
//! window only knows that the screen has the keyboard. The ring around the control says which one.
use crate::Rect;
use std::cell::Cell;

thread_local! {
    static RING: Cell<Option<Rect>> = const { Cell::new(None) };
    static ASKING: Cell<bool> = const { Cell::new(false) };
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

/// Like [`of`], for a painting that nobody sees and that is made only to find the ring.
pub(crate) fn ask(paint: impl FnOnce()) -> Option<Rect> {
    let before = ASKING.replace(true);
    let ((), ring) = of(paint);
    ASKING.set(before);
    ring
}

/// Whether this painting is one of [`ask`]. It leaves alone what was kept for the next frame.
pub(crate) fn asking() -> bool {
    ASKING.get()
}

/// Runs `paint` for a part that keeps what it paints, and passes on the ring drawn in that part.
/// Whoever draws it from there again has to [`note`] the ring again.
pub(crate) fn nested<R>(paint: impl FnOnce() -> R) -> (R, Option<Rect>) {
    let (result, ring) = of(paint);
    if let Some(ring) = ring {
        note(ring);
    }
    (result, ring)
}
