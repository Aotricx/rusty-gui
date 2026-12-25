//! Where the selection of the text that is being painted begins and ends, for the handles a finger
//! drags. Widgets report it while painting, which costs nothing unless a touch surface listens.
use crate::Rect;
use std::cell::Cell;

/// The two ends of a selection in window coordinates, each as the caret that would stand there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Marks {
    /// The end that stays when the selection grows.
    pub anchor: Rect,
    /// The end that moves.
    pub head: Rect,
    /// The part of the window the text shows in.
    pub clip: Rect,
    /// Whether text can be typed here.
    pub editable: bool,
}

impl Marks {
    /// Whether this is only a caret.
    pub fn collapsed(&self) -> bool {
        self.anchor == self.head
    }
    /// The same selection where its text moved by `d`.
    pub fn moved(self, d: crate::Point) -> Self {
        let to = |r: Rect| Rect::new(r.x + d.x, r.y + d.y, r.width, r.height);
        Self {
            anchor: to(self.anchor),
            head: to(self.head),
            clip: to(self.clip),
            ..self
        }
    }
    /// The ends in reading order, and whether the second is the head.
    pub fn ordered(&self) -> (Rect, Rect, bool) {
        let (a, h) = (self.anchor, self.head);
        if a.y + 0.5 < h.y || ((a.y - h.y).abs() <= 0.5 && a.x <= h.x) {
            (a, h, true)
        } else {
            (h, a, false)
        }
    }
}

thread_local! {
    static FOUND: Cell<Option<Option<Marks>>> = const { Cell::new(None) };
}

thread_local! {
    static FINGER: Cell<bool> = const { Cell::new(false) };
}

/// Whether the event that is handled now comes from a finger, however it is delivered.
pub(crate) fn finger() -> bool {
    FINGER.get()
}

/// Handles an event of a finger.
pub(crate) fn with_finger<R>(handle: impl FnOnce() -> R) -> R {
    let before = FINGER.replace(true);
    let result = handle();
    FINGER.set(before);
    result
}

/// Whether anybody asks, so that a widget can spare the work.
pub(crate) fn wanted() -> bool {
    FOUND.get().is_some()
}

/// Says where the selection of the focused text is. The last report of a frame counts.
pub(crate) fn report(marks: Marks) {
    if wanted() {
        FOUND.set(Some(Some(marks)));
    }
}

/// Runs `paint` and returns the selection that was reported in it.
pub(crate) fn collect<R>(paint: impl FnOnce() -> R) -> (R, Option<Marks>) {
    let before = FOUND.replace(Some(None));
    let result = paint();
    (result, FOUND.replace(before).flatten())
}

/// Runs `paint` for a part that keeps what it paints, and passes on what that part reported.
pub(crate) fn nested<R>(paint: impl FnOnce() -> R) -> (R, Option<Marks>) {
    if !wanted() {
        return (paint(), None);
    }
    let (result, marks) = collect(paint);
    if let Some(marks) = marks {
        report(marks);
    }
    (result, marks)
}
