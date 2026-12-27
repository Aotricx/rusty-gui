//! Proposals for creating and rescheduling appointments.
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
use schedule::*;

fn slot(m: u16) -> TimeSlot {
    TimeSlot::new(date(), m)
}
fn event() -> DaySegment {
    DaySegment::new("a", date(), 540, 615)
        .unwrap()
        .with_title("Visit")
        .with_editable(true)
}
#[test]
fn reversed_selection_includes_both_slots_and_midnight_is_exclusive() {
    let mut g = TimeGesture::new(15);
    g.begin(slot(1437));
    g.update(slot(1402));
    assert_eq!(
        g.finish(),
        Some(ScheduleIntent::Create {
            start: slot(1395),
            end: TimeSlot::new(date().add_days(1), 0)
        })
    );
    assert_eq!(g.preview(), None);
    g.begin(slot(16));
    assert_eq!(
        g.finish(),
        Some(ScheduleIntent::Create {
            start: slot(15),
            end: slot(30)
        })
    );
}
#[test]
fn moving_retains_grab_offset_and_duration_across_midnight() {
    let mut g = TimeGesture::new(30);
    assert!(g.grab(&event(), slot(575), false));
    g.update(slot(1430));
    assert_eq!(
        g.finish(),
        Some(ScheduleIntent::Move {
            key: "a".into(),
            start: slot(1380),
            end: TimeSlot::new(date().add_days(1), 15)
        })
    );
    for state in [SegmentState::Pending, SegmentState::Cancelled] {
        assert!(!g.grab(&event().with_state(state), slot(570), false));
        assert_eq!(g.finish(), None)
    }
}
fn host() -> HeadlessHost<TimeGrid> {
    let mut grid = TimeGrid::new([date(), date().add_days(1)]).with_step(15);
    grid.set_segments(vec![event()]);
    grid.reveal(480);
    HeadlessHost::new(grid, Theme::default_dark(), 900, 640, 2., false)
}
fn pointer(h: &mut HeadlessHost<TimeGrid>, p: Point, down: bool) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&if down {
        Event::PointerDown {
            pos: p,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos: p,
            button,
            modifiers,
        }
    });
}
#[test]
fn drop_requires_continuing_permission_and_focus() {
    let mut h = host();
    let p = h
        .layout()
        .children
        .into_iter()
        .find(|x| x.label.starts_with("Visit"))
        .unwrap()
        .bounds
        .center();
    let q = Point::new(p.x + 450., p.y + 64.);
    for lost in [false, true] {
        pointer(&mut h, p, true);
        h.dispatch(&Event::PointerMove(q));
        assert!(matches!(
            h.widget.preview(),
            Some(ScheduleIntent::Move { .. })
        ));
        if lost {
            h.dispatch(&Event::FocusLost);
        } else {
            h.widget.set_segments(vec![event().with_editable(false)]);
        }
        pointer(&mut h, q, false);
        assert!(h.widget.preview().is_none() && h.widget.take_intent().is_none());
        h.widget.set_segments(vec![event()]);
        h.layout();
    }
}
#[test]
fn bottom_grip_resizes_and_keyboard_can_cancel_or_commit() {
    let mut h = host();
    let r = h
        .layout()
        .children
        .into_iter()
        .find(|x| x.label.starts_with("Visit"))
        .unwrap()
        .bounds;
    let p = Point::new(r.center().x, r.bottom() - 1.);
    pointer(&mut h, p, true);
    let q = Point::new(p.x, p.y + 32.);
    h.dispatch(&Event::PointerMove(q));
    pointer(&mut h, q, false);
    assert_eq!(
        h.widget.take_intent(),
        Some(ScheduleIntent::Resize {
            key: "a".into(),
            start: slot(540),
            end: slot(645)
        })
    );
    key(&mut h, Key::Character(' '));
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Escape);
    assert_eq!(h.widget.preview(), None);
    key(&mut h, Key::Character(' '));
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert!(matches!(
        h.widget.take_intent(),
        Some(ScheduleIntent::Create { .. })
    ));
    check(&mut h);
}
#[test]
fn touch_tap_proposes_a_single_slot() {
    let mut h = host();
    h.compact = true;
    h.layout();
    let p = h.widget.viewport().center();
    tap(&mut h, p, true);
    let Some(ScheduleIntent::Create { start, end }) = h.widget.take_intent() else {
        panic!()
    };
    assert_eq!(end.minute - start.minute, 15);
}

#[test]
fn keyboard_move_and_resize_follow_the_focused_occurrence() {
    let mut h = host();
    let id = h
        .layout()
        .children
        .into_iter()
        .find(|c| c.label.starts_with("Visit"))
        .unwrap()
        .id;
    for ch in ['m', 'r'] {
        h.perform_accessibility_action(id, &AccessAction::Focus);
        key(&mut h, Key::Character(ch));
        key(&mut h, Key::ArrowDown);
        key(&mut h, Key::Enter);
        let change = h.widget.take_intent().unwrap();
        assert_eq!(
            change.interval(),
            (slot(if ch == 'm' { 555 } else { 540 }), slot(630))
        );
    }
}
#[test]
fn held_finger_creates_backwards_and_can_be_cancelled() {
    let mut h = host();
    h.compact = true;
    h.layout();
    let p = h.widget.viewport().center();
    let q = Point::new(p.x, p.y - 52.);
    for cancel in [true, false] {
        h.dispatch(&Event::Touch {
            id: 1,
            phase: TouchPhase::Started,
            pos: p,
        });
        h.dispatch(&Event::Tick { dt_ms: 550. });
        h.dispatch(&Event::Touch {
            id: 1,
            phase: TouchPhase::Moved,
            pos: q,
        });
        assert!(h.widget.preview().is_some());
        h.dispatch(&Event::Touch {
            id: 1,
            phase: if cancel {
                TouchPhase::Cancelled
            } else {
                TouchPhase::Ended
            },
            pos: q,
        });
        assert!(h.widget.preview().is_none());
        let intent = h.widget.take_intent();
        if cancel {
            assert!(intent.is_none())
        } else {
            let (a, b) = intent.unwrap().interval();
            assert_eq!(b.minute - a.minute, 45);
        }
    }
}
#[test]
fn moving_the_tail_of_an_overnight_visit_preserves_the_whole_visit() {
    let mut h = host();
    h.widget.set_segments(vec![
        DaySegment::new("a", date(), 1410, 1440)
            .unwrap()
            .with_editable(true),
        DaySegment::new("a", date().add_days(1), 0, 60)
            .unwrap()
            .with_title("Tail")
            .with_editable(true),
    ]);
    h.widget.reveal(0);
    let id = h
        .layout()
        .children
        .into_iter()
        .find(|n| n.label.starts_with("Tail"))
        .unwrap()
        .id;
    h.perform_accessibility_action(id, &AccessAction::Focus);
    key(&mut h, Key::Character('m'));
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_intent().unwrap().interval(),
        (slot(1425), TimeSlot::new(date().add_days(1), 75))
    );
}

#[test]
fn assistive_actions_announce_and_create_at_the_current_time() {
    let mut h = host();
    let cursor = h
        .layout()
        .children
        .into_iter()
        .find(|r| r.label.starts_with("New event"))
        .unwrap();
    assert!(cursor.label.contains(&locale::current().minutes(480)));
    assert!(
        h.perform_accessibility_action(cursor.id, &AccessAction::Increment)
            .handled
    );
    h.layout();
    assert!(
        h.perform_accessibility_action(cursor.id, &AccessAction::Press)
            .handled
    );
    assert_eq!(
        h.widget.take_intent(),
        Some(ScheduleIntent::Create {
            start: slot(495),
            end: slot(510)
        })
    );
}

#[test]
fn off_grid_appointments_snap_the_new_start_and_keep_the_exact_duration() {
    let row = DaySegment::new("a", date(), 547, 602)
        .unwrap()
        .with_editable(true);
    let mut gesture = TimeGesture::new(15);
    assert!(gesture.grab(&row, slot(548), false));
    gesture.update(slot(612));
    assert_eq!(gesture.finish().unwrap().interval(), (slot(600), slot(655)));
}

#[test]
fn keyboard_resize_can_finish_at_midnight() {
    let mut h = host();
    h.widget.set_segments(vec![
        DaySegment::new("late", date(), 1380, 1425)
            .unwrap()
            .with_title("Late")
            .with_editable(true),
    ]);
    h.widget.reveal(1380);
    let id = h
        .layout()
        .children
        .into_iter()
        .find(|c| c.label.starts_with("Late"))
        .unwrap()
        .id;
    h.perform_accessibility_action(id, &AccessAction::Focus);
    key(&mut h, Key::Character('r'));
    key(&mut h, Key::ArrowDown);
    assert_eq!(
        h.widget.preview().unwrap().interval().1,
        TimeSlot::new(date().add_days(1), 0)
    );
    key(&mut h, Key::ArrowUp);
    assert_eq!(h.widget.preview().unwrap().interval().1, slot(1425));
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_intent().unwrap().interval(),
        (slot(1380), TimeSlot::new(date().add_days(1), 0))
    );
    check(&mut h);
}
