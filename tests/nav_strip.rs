//! Controlled navigation and placement.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn item(k: &str) -> NavItem {
    NavItem::new(k, k, IconName::Folder)
}
fn host() -> HeadlessHost<NavStrip> {
    HeadlessHost::new(
        NavStrip::new(["One", "Two", "Three"].map(item)),
        Theme::default_dark(),
        320,
        80,
        2.,
        false,
    )
    .with_padding(Insets::all(0.))
}
fn pointer(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
        Event::PointerDown {
            button,
            pos,
            modifiers,
        }
    } else {
        Event::PointerUp {
            button,
            pos,
            modifiers,
        }
    }
}
#[test]
fn a_drag_only_proposes_a_relative_move_and_activation_is_controlled() {
    let mut h = host();
    h.widget.set_selected("Two");
    let r = h.layout();
    let a = r.children[0].bounds.center();
    let mut b = r.children[2].bounds.center();
    b.x += 5.;
    h.dispatch(&pointer(a, true));
    h.dispatch(&Event::PointerMove(Point::new(a.x + 1., a.y)));
    h.dispatch(&pointer(a, false));
    assert_eq!(
        h.widget.take_action(),
        Some(NavIntent::Activate("One".into()))
    );
    assert_eq!(h.widget.selected(), Some("Two"));
    h.dispatch(&pointer(a, true));
    h.dispatch(&Event::PointerMove(b));
    h.dispatch(&pointer(b, false));
    assert_eq!(
        h.widget.take_action(),
        Some(NavIntent::Move {
            key: "One".into(),
            anchor: "Three".into(),
            after: true
        })
    );
    assert_eq!(h.widget.take_action(), None);
    h.widget.set_items(["Three", "One"].map(item));
    h.layout();
    h.widget.set_items(["One", "Three", "Two"].map(item));
    assert_eq!(h.widget.selected(), Some("Two"));
    h.widget.set_axis(Axis::Vertical);
    h.height = 320;
    h.width = 80;
    let nodes = h.layout().children;
    assert!(nodes[2].bounds.y > nodes[0].bounds.y);
    assert_eq!(nodes[2].label, "Two");
    assert!(h.audit().is_empty());
}

#[test]
fn keyboard_and_assistive_actions_can_reorder_and_request_the_placement_menu() {
    let mut h = host();
    let id = h.layout().children[1].id;
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert_eq!(
        h.widget.take_action(),
        Some(NavIntent::Activate("Two".into()))
    );
    assert!(
        h.perform_accessibility_action(id, &AccessAction::ShowMenu)
            .handled
    );
    assert!(matches!(h.widget.take_action(),Some(NavIntent::Context{key,..}) if key=="Two"));
    h.focused = Some(h.widget.id());
    h.press_key(Key::Home);
    h.press_key(Key::ArrowRight);
    h.dispatch(&Event::KeyDown {
        key: Key::ArrowLeft,
        modifiers: Modifiers {
            alt: true,
            ..Default::default()
        },
        keypad: false,
    });
    assert_eq!(
        h.widget.take_action(),
        Some(NavIntent::Move {
            key: "Two".into(),
            anchor: "One".into(),
            after: false
        })
    );
    h.press_key(Key::MENU);
    assert!(matches!(h.widget.take_action(),Some(NavIntent::Context{key,..}) if key=="Two"));
}
#[test]
fn touch_drag_can_be_cancelled_or_dropped_before_an_item() {
    let mut h = host();
    h.compact = true;
    let nodes = h.layout().children;
    let a = nodes[2].bounds.center();
    let mut b = nodes[0].bounds.center();
    b.x -= 4.;
    let touch = |phase, pos| Event::Touch { id: 4, phase, pos };
    for cancel in [true, false] {
        h.dispatch(&touch(TouchPhase::Started, a));
        h.dispatch(&touch(TouchPhase::Moved, b));
        if cancel {
            h.press_key(Key::Escape);
        }
        h.dispatch(&touch(TouchPhase::Ended, b));
        assert_eq!(
            h.widget.take_action(),
            (!cancel).then(|| NavIntent::Move {
                key: "Three".into(),
                anchor: "One".into(),
                after: false
            })
        );
    }
}
#[test]
fn empty_and_large_strips_expose_only_visible_items_with_full_names() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(NavStrip::new([]), theme.clone(), 320, 100, 2., compact);
            h.layout();
            assert!(h.audit().is_empty());
            let name = "Café → ".repeat(100);
            h.widget.set_items((0..100_000).map(|i| {
                NavItem::new(
                    i.to_string(),
                    if i == 99_999 { &name } else { "Place" },
                    IconName::File,
                )
                .with_count(1234)
            }));
            h.widget.set_selected("99999");
            let layout = h.layout();
            assert!(layout.children.len() < 10);
            assert!(h.accessibility_tree().find_by_name(&name).is_some());
            assert!(h.audit().is_empty());
            h.focused = Some(h.widget.id());
            h.press_key(Key::Home);
            h.press_key(Key::Enter);
            assert_eq!(
                h.widget.take_action(),
                Some(NavIntent::Activate("0".into()))
            );
            h.press_key(Key::End);
            assert!(h.accessibility_tree().find_by_name(&name).is_some());
            h.widget.set_axis(Axis::Vertical);
            h.width = 110;
            h.height = 390;
            assert!(h.accessibility_tree().find_by_name(&name).is_some());
            assert!(h.audit().is_empty());
        }
    }
}

#[test]
fn dragging_over_more_scrolls_without_changing_the_source() {
    let mut h = host();
    h.widget
        .set_items((0..20).map(|i| item(&format!("Place {i}"))));
    let root = h.layout();
    let start = root.children[1].bounds.center();
    let more = root.children[root.children.len() - 1].bounds.center();
    h.dispatch(&pointer(start, true));
    assert!(h.dispatch(&Event::PointerMove(more)).request_tick);
    h.dispatch(&Event::Tick { dt_ms: 200. });
    let page = h.layout();
    assert_eq!(page.children[1].label, "Place 1");
    let end = page.children[2].bounds.center();
    h.dispatch(&Event::PointerMove(end));
    h.dispatch(&pointer(end, false));
    assert_eq!(
        h.widget.take_action(),
        Some(NavIntent::Move {
            key: "Place 0".into(),
            anchor: "Place 2".into(),
            after: true
        })
    );
    assert!(!h.widget.wants_tick());
}

#[test]
fn holding_a_place_on_touch_requests_its_menu_without_activating() {
    let mut h = host();
    h.compact = true;
    let pos = h.layout().children[0].bounds.center();
    let event = |phase| Event::Touch { id: 1, phase, pos };
    assert!(h.dispatch(&event(TouchPhase::Started)).request_tick);
    h.dispatch(&Event::Tick { dt_ms: 510. });
    assert!(matches!(h.widget.take_action(),Some(NavIntent::Context{key,..}) if key=="One"));
    h.dispatch(&event(TouchPhase::Ended));
    assert_eq!(h.widget.take_action(), None);
}

#[test]
fn new_activity_does_not_cancel_a_drag_between_destinations() {
    let mut h = host();
    let slots = h.layout().children;
    let start = slots[0].bounds.center();
    let end = slots[2].bounds.center();
    h.dispatch(&pointer(start, true));
    h.dispatch(&Event::PointerMove(end));
    h.widget
        .set_items([item("One"), item("Two").with_dot(), item("Three")]);
    h.layout();
    h.dispatch(&pointer(end, false));
    assert!(
        matches!(h.widget.take_action(), Some(NavIntent::Move {key, anchor, ..}) if key == "One" && anchor == "Three")
    );
}

#[test]
fn wheel_at_the_end_of_the_strip_reaches_the_page() {
    let mut h = host();
    h.widget.set_items((0..30).map(|i| item(&i.to_string())));
    let pos = h.layout().children[1].bounds.center();
    let scroll = |delta_y| Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y,
        modifiers: Modifiers::default(),
    };
    assert!(!h.dispatch(&scroll(-90.)).handled);
    assert!(h.dispatch(&scroll(90.)).handled);
    h.widget.set_selected("29");
    h.layout();
    assert!(!h.dispatch(&scroll(90.)).handled);
}
