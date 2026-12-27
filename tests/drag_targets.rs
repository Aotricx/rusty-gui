//! Moves across changing destinations.
use rusty_gui::{AccessAction, audit_tree, prelude::*};

fn mouse(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    }
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    }
}
fn target(i: u32) -> DragTarget<u32> {
    DragTarget::new(
        i,
        format!("Folder {i}"),
        Rect::new(8., 8. + 52. * i as f32, 280., 44.),
    )
}
fn tick(dt_ms: f32) -> Event {
    Event::Tick { dt_ms }
}

#[test]
fn a_folder_opens_once_then_the_refreshed_view_decides_where_to_drop() {
    let mut d = DragTargets::new().with_dwell_ms(300.);
    d.set_targets([target(1).folder(), target(2)]);
    let start = Point::new(20., 20.);
    let over = Point::new(20., 80.);
    assert!(d.begin([10, 11], &mouse(start, true)).handled);
    d.event(&Event::PointerMove(Point::new(21., 22.)));
    assert_eq!(d.preview(), None);
    assert!(d.event(&Event::PointerMove(over)).request_tick);
    assert_eq!(d.preview(), Some((over, 2)));
    d.event(&tick(250.));
    d.event(&Event::PointerMove(start));
    d.event(&Event::PointerMove(over));
    d.event(&tick(250.));
    d.set_targets([target(1).folder()]);
    assert_eq!(d.take_open(), None);
    assert!(!d.event(&tick(50.)).request_tick);
    assert_eq!(d.take_open(), Some(1));
    d.event(&tick(400.));
    assert_eq!(d.take_open(), None);
    d.set_targets([]);
    assert_eq!(d.highlight(), None);
    d.set_targets([target(1).disabled(), target(2)]);
    assert_eq!(d.highlight(), None);
    let crumb = Point::new(20., 120.);
    d.event(&Event::PointerMove(crumb));
    assert_eq!(d.highlight(), Some(&2));
    d.event(&mouse(crumb, false));
    d.event(&mouse(crumb, false));
    assert_eq!(d.take_move(), Some((vec![10, 11], 2)));
    assert_eq!(d.take_move(), None);
}

#[test]
fn only_the_captured_finger_can_finish_and_stale_targets_never_receive_moves() {
    let mut d = DragTargets::new();
    let touch = |id, phase, y| Event::Touch {
        id,
        phase,
        pos: Point::new(20., y),
    };
    for stop in [
        key(Key::Escape),
        Event::FocusLost,
        touch(3, TouchPhase::Cancelled, 80.),
        tick(1.),
    ] {
        d.set_targets([target(1)]);
        d.begin([9], &touch(3, TouchPhase::Started, 10.));
        d.event(&touch(3, TouchPhase::Moved, 80.));
        d.event(&touch(4, TouchPhase::Ended, 80.));
        assert_eq!(d.highlight(), Some(&1));
        d.event(&stop);
        d.set_targets([]);
        d.event(&touch(3, TouchPhase::Ended, 80.));
        assert_eq!(d.take_move(), None);
        assert!(!d.active());
    }
    d.set_targets([target(1)]);
    d.begin([9], &touch(3, TouchPhase::Started, 10.));
    d.event(&touch(3, TouchPhase::Moved, 80.));
    d.event(&touch(3, TouchPhase::Ended, 80.));
    assert_eq!(d.take_move(), Some((vec![9], 1)));
}

#[test]
fn keyboard_and_assistive_moves_share_the_visible_destinations() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let ctx = UiContext {
                theme: &theme,
                compact,
                focused: None,
                focus_visible: true,
                scale_factor: 2.,
            };
            let mut d = DragTargets::new();
            let name = "Café → ".repeat(80);
            let long = || DragTarget::new(7, &name, Rect::new(8., 8., 280., 44.));
            d.set_targets([long(), target(1).disabled(), target(2)]);
            d.command([5]);
            let r = Rect::new(0., 0., 320., 180.);
            let root = LayoutNode::new(WidgetId::next(), "Move", WidgetRole::Container, r)
                .with_children(d.nodes(&ctx));
            assert!(audit_tree(&root, r, compact).is_empty());
            assert_eq!(root.children[0].label, name);
            d.event(&key(Key::ArrowDown));
            d.event(&key(Key::Enter));
            assert_eq!(d.take_move(), Some((vec![5], 2)));
            d.command([5]);
            d.set_targets([long()]);
            assert!(d.action(root.children[0].id, &AccessAction::Press).handled);
            assert_eq!(d.take_move(), Some((vec![5], 7)));
            d.command([]);
            assert!(!d.active());
        }
    }
}

#[test]
fn a_large_list_need_only_register_the_rows_in_view() {
    let rows = 0..100_000u32;
    let mut d = DragTargets::new();
    for offset in [0, 50_000, 99_996] {
        d.set_targets(rows.clone().skip(offset).take(4).enumerate().map(|(i, k)| {
            DragTarget::new(k, k.to_string(), Rect::new(0., i as f32 * 52., 300., 44.))
        }));
        d.command([100_001]);
        d.event(&key(Key::End));
        d.event(&key(Key::Enter));
        assert_eq!(d.take_move(), Some((vec![100_001], offset as u32 + 3)));
    }
}

#[path = "../examples/gallery/drag_targets.rs"]
mod demo;

#[test]
fn the_window_routes_a_finger_into_a_subfolder_and_announces_the_move() {
    use rusty_gui::platform::headless::HeadlessHost;
    let mut h = HeadlessHost::new(demo::sample(), Theme::default_light(), 320, 320, 2., true);
    let touch = |phase, pos| Event::Touch { id: 8, phase, pos };
    let nodes = h.layout().children;
    h.dispatch(&touch(TouchPhase::Started, nodes[0].bounds.center()));
    h.dispatch(&touch(TouchPhase::Moved, nodes[1].bounds.center()));
    h.dispatch(&tick(610.));
    assert!(
        h.accessibility_tree()
            .find_by_name("Move to Sketches")
            .is_some()
    );
    h.dispatch(&touch(TouchPhase::Ended, nodes[2].bounds.center()));
    assert!(
        h.accessibility_tree()
            .find_by_name("Moved to Sketches")
            .is_some()
    );
    assert!(h.audit().is_empty());
}

#[test]
fn a_refresh_never_redirects_a_keyboard_move_to_another_folder() {
    let mut d = DragTargets::new();
    for targets in [vec![target(1)], vec![target(1), target(2).disabled()]] {
        d.set_targets([target(1), target(2)]);
        d.command([9]);
        d.event(&key(Key::End));
        assert_eq!(d.highlight(), Some(&2));
        d.set_targets(targets);
        d.event(&key(Key::Enter));
        assert_eq!(d.take_move(), None);
        d.event(&key(Key::Home));
        d.event(&key(Key::Enter));
        assert_eq!(d.take_move(), Some((vec![9], 1)));
    }
}
