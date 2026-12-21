//! Horizontal swipes decide only on release. Vertical pans remain unclaimed.
use rusty_gui::prelude::*;

fn mouse(pos: Point, down: bool) -> Event {
    if down {
        Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
    } else {
        Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
    }
}
fn card() -> Rect {
    Rect::new(0., 0., 360., 240.)
}
#[test]
fn release_decides_once_and_reversal_can_disarm() {
    let mut swipe = Swipe::new();
    let start = Point::new(180., 100.);
    let end = Point::new(300., 100.);
    assert_eq!(
        swipe.event(&mouse(start, true), card()),
        SwipeEvent::Ignored
    );
    assert_eq!(
        swipe.event(&Event::PointerMove(Point::new(184., 103.)), card()),
        SwipeEvent::Ignored
    );
    assert_eq!(
        swipe.event(&Event::PointerMove(end), card()),
        SwipeEvent::Dragging
    );
    assert_eq!(swipe.offset(), 120.);
    assert_eq!(swipe.armed(), Some(SwipeDirection::Right));
    assert_eq!(
        swipe.event(&mouse(start, false), card()),
        SwipeEvent::Cancelled
    );
    assert_eq!(swipe.offset(), 0.);
    assert_eq!(
        swipe.event(&mouse(start, true), card()),
        SwipeEvent::Ignored
    );
    assert_eq!(
        swipe.event(&mouse(end, false), card()),
        SwipeEvent::Committed(SwipeDirection::Right)
    );
    assert_eq!(swipe.event(&mouse(end, false), card()), SwipeEvent::Ignored);
}
#[test]
fn vertical_pan_boundary_and_focus_loss_never_commit() {
    let mut swipe = Swipe::new();
    let end = Point::new(0., 110.);
    for start in [Point::new(360., 100.), Point::new(180., 240.)] {
        swipe.event(&mouse(start, true), card());
        assert_eq!(swipe.event(&mouse(end, false), card()), SwipeEvent::Ignored);
    }
    let start = Point::new(180., 100.);
    swipe.event(&mouse(start, true), card());
    assert_eq!(
        swipe.event(&Event::PointerMove(Point::new(170., 140.)), card()),
        SwipeEvent::Ignored
    );
    assert_eq!(swipe.event(&mouse(end, false), card()), SwipeEvent::Ignored);
    swipe.event(&mouse(start, true), card());
    swipe.event(&Event::PointerMove(end), card());
    assert_eq!(
        swipe.event(&Event::FocusLost, card()),
        SwipeEvent::Cancelled
    );
    assert_eq!(swipe.event(&mouse(end, false), card()), SwipeEvent::Ignored);
}
#[test]
fn touch_is_single_contact_and_obeys_cancellation() {
    let mut swipe = Swipe::new();
    let touch = |id, phase, x| Event::Touch {
        id,
        phase,
        pos: Point::new(x, 120.),
    };
    for cancel in [
        touch(3, TouchPhase::Cancelled, 40.),
        touch(4, TouchPhase::Started, 120.),
    ] {
        swipe.event(&touch(3, TouchPhase::Started, 180.), card());
        swipe.event(&touch(3, TouchPhase::Moved, 40.), card());
        assert_eq!(swipe.event(&cancel, card()), SwipeEvent::Cancelled);
        assert_eq!(
            swipe.event(&touch(3, TouchPhase::Ended, 40.), card()),
            SwipeEvent::Ignored
        );
    }
    swipe.event(&touch(3, TouchPhase::Started, 180.), card());
    assert_eq!(
        swipe.event(&touch(3, TouchPhase::Ended, 40.), card()),
        SwipeEvent::Committed(SwipeDirection::Left)
    );
}
#[test]
fn upward_swipes_opt_in_without_stealing_downward_pans() {
    let start = Point::new(180., 120.);
    let end = Point::new(181., 10.);
    let mut swipe = Swipe::new().with_up(true);
    swipe.event(&mouse(start, true), card());
    assert_eq!(
        swipe.event(&Event::PointerMove(end), card()),
        SwipeEvent::Dragging
    );
    assert_eq!(swipe.offset_y(), -110.);
    assert_eq!(swipe.armed(), Some(SwipeDirection::Up));
    assert_eq!(
        swipe.event(&mouse(end, false), card()),
        SwipeEvent::Committed(SwipeDirection::Up)
    );
    swipe.event(&mouse(end, true), card());
    assert_eq!(
        swipe.event(&mouse(start, false), card()),
        SwipeEvent::Ignored
    );
    let mut normal = Swipe::new();
    normal.event(&mouse(start, true), card());
    assert_eq!(
        normal.event(&mouse(end, false), card()),
        SwipeEvent::Ignored
    );
}
