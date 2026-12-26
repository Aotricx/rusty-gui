//! Where the keyboard is drawn. A screen often keeps the focus of its controls to itself, so the
//! window only knows that the screen has the keyboard. The ring around the control says which one.
use crate::{
    Canvas, Event, EventResponse, Key, Modifiers, Rect, Size, UiContext, Widget,
    scene::SceneBuilder,
};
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

/// The ring that `widget` draws in a window of `size` when it has the keyboard.
pub(crate) fn within(widget: &dyn Widget, size: Size, ctx: &UiContext<'_>) -> Option<Rect> {
    let ctx = UiContext {
        focused: Some(widget.id()),
        focus_visible: true,
        ..*ctx
    };
    ask(|| {
        let mut scene = SceneBuilder::new();
        let scale = ctx.scale_factor;
        let mut canvas = Canvas::record_scaled(&mut scene, size.width, size.height, scale);
        widget.paint(&mut canvas, &ctx);
    })
}

/// The first of `len` children after `from` that `takes` the keyboard, or the last one before it.
/// All containers go through their children with Tab this way.
pub(crate) fn next(
    len: usize,
    from: Option<usize>,
    back: bool,
    mut takes: impl FnMut(usize) -> bool,
) -> Option<usize> {
    if back {
        (0..from.unwrap_or(len)).rev().find(|&i| takes(i))
    } else {
        (from.map_or(0, |i| i + 1)..len).find(|&i| takes(i))
    }
}

/// Gives the keyboard to `widget`, which holds controls and lies at `at`, because Tab came to it.
/// One that shows no focus itself gets the key, to choose its first or last control. Returns whether
/// the keyboard can be seen in it afterwards. If not, Tab has to go on.
pub(crate) fn enter(widget: &mut dyn Widget, at: Rect, back: bool, ctx: &UiContext<'_>) -> bool {
    let own = UiContext {
        focused: Some(widget.id()),
        ..*ctx
    };
    if within(widget, Size::new(at.right(), at.bottom()), ctx).is_some()
        || widget.ime_cursor_rect(&own).is_some()
    {
        return true;
    }
    let response = hand_on(widget, back, ctx);
    response.handled && !response.release_focus
}

/// Gives `widget` the keyboard and the key it came with, to choose its first or last control.
pub(crate) fn hand_on(widget: &mut dyn Widget, back: bool, ctx: &UiContext<'_>) -> EventResponse {
    let ctx = UiContext {
        focused: Some(widget.id()),
        ..*ctx
    };
    let tab = Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers {
            shift: back,
            ..Modifiers::default()
        },
    };
    widget.handle_event(&tab, &ctx)
}
