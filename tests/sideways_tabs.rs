//! Sideways page navigation with real host touch recognition.
use rusty_gui::{platform::headless::HeadlessHost, *};

fn host(mut theme: Theme, compact: bool, reduced: bool) -> HeadlessHost<Tabs> {
    theme.motion.reduced = reduced;
    let tabs = Tabs::new(
        [
            "A",
            "Reading list",
            "Revisions",
            "Fonts",
            "Team members",
            "Attachments",
            "Past reviews",
            "Notes",
            "Reminders",
            "More settings",
        ]
        .map(|n| TabItem::new(n, n))
        .to_vec(),
    )
    .with_sideways_scroll();
    HeadlessHost::new(tabs, theme, 280, 44, 2., compact).with_padding(Insets::all(0.))
}
fn visible(h: &mut HeadlessHost<Tabs>, i: usize) {
    let root = h.layout();
    let b = root.children[i].bounds;
    assert!(
        b.x >= root.bounds.x - 0.01 && b.right() <= root.bounds.right() + 0.01,
        "{b:?}"
    );
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}
fn wheel(h: &mut HeadlessHost<Tabs>, dx: f32, dy: f32) -> bool {
    h.dispatch(&Event::Scroll {
        pos: Point::new(100., 20.),
        delta_x: dx,
        delta_y: dy,
        modifiers: Modifiers::default(),
    })
    .handled
}
#[test]
fn one_row_reveals_the_chosen_page_on_resize_focus_and_navigation() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = host(theme.clone(), compact, compact);
            let area = h
                .widget
                .measure(Constraints::loose(Size::new(280., 500.)), &h.context());
            assert_eq!(area.height, h.context().control_height());
            let root = h.layout();
            assert!(
                root.children
                    .iter()
                    .all(|n| n.bounds.y == root.bounds.y && (!compact || n.bounds.width >= 44.))
            );
            assert!(root.children[0].bounds.width < root.children[1].bounds.width);
            assert_eq!(root.children.len(), 10);
            assert!(h.widget.set_selected("Team members"));
            visible(&mut h, 4);
            let strip = h.layout().bounds;
            assert!(h.widget.tab_bounds(5).x < strip.right() - h.theme.spacing.s5);
            assert!(h.widget.set_selected("More settings"));
            visible(&mut h, 9);
            assert!(!h.widget.take_changed());
            h.width = 210;
            visible(&mut h, 9);
            h.click_on("More settings").unwrap();
            for (key, i) in [
                (Key::ArrowRight, 0),
                (Key::End, 9),
                (Key::ArrowLeft, 8),
                (Key::Home, 0),
            ] {
                h.press_key(key);
                visible(&mut h, i);
                assert!(h.widget.take_changed());
            }
            assert!(wheel(&mut h, 135., 0.));
            assert!(h.widget.tab_bounds(0).right() <= 0.);
            assert_eq!(h.widget.selected(), Some("A"));
            assert!(!h.widget.take_changed());
            let id = root.children[9].id;
            assert!(
                h.perform_accessibility_action(id, &AccessAction::Focus)
                    .handled
            );
            visible(&mut h, 9);
            assert!(
                h.perform_accessibility_action(id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(h.widget.selected(), Some("More settings"));
            assert!(!h.is_tick_armed());
        }
    }
}
#[test]
fn finger_swipe_coasts_only_when_motion_is_enabled_and_never_opens_a_page() {
    for reduced in [false, true] {
        let mut h = host(Theme::default_light(), true, reduced);
        h.layout();
        for (phase, x) in [
            (TouchPhase::Started, 240.),
            (TouchPhase::Moved, 185.),
            (TouchPhase::Moved, 148.),
            (TouchPhase::Ended, 145.),
        ] {
            h.dispatch(&Event::Touch {
                id: 1,
                phase,
                pos: Point::new(x, 22.),
            });
            if phase != TouchPhase::Ended {
                h.dispatch(&Event::Tick { dt_ms: 16. });
            }
        }
        let after = h.layout().children[0].bounds.x;
        assert!(after < -45., "{after}");
        h.dispatch(&Event::Tick { dt_ms: 32. });
        let coast = h.layout().children[0].bounds.x;
        assert_eq!(coast < after, !reduced, "{after} and {coast}");
        for _ in 0..180 {
            if h.step_tick(16.).is_none() {
                break;
            }
        }
        assert!(!h.is_tick_armed());
        assert_eq!(h.widget.selected(), Some("A"));
        assert!(!wheel(&mut h, 0., 36.));
    }
}
#[test]
fn mouse_wheel_moves_tabs_while_short_and_empty_strips_leave_it_to_the_page() {
    let mut h = host(Theme::default_light(), false, false);
    h.layout();
    assert!(wheel(&mut h, 0., 80.));
    assert_eq!(h.layout().children[0].bounds.x, -80.);
    for items in [vec![], vec![TabItem::new("home", "Home")]] {
        h.widget = Tabs::new(items)
            .with_variant(TabsVariant::Pill)
            .with_sideways_scroll();
        h.layout();
        assert!(!wheel(&mut h, 50., 0.));
        assert!(h.audit().is_empty());
    }
}
#[test]
fn pressing_a_tab_after_scrolling_keeps_it_under_the_finger_until_release() {
    let mut h = host(Theme::default_dark(), true, false);
    h.layout();
    assert!(wheel(&mut h, 5000., 0.));
    let pos = h.layout().children[9].bounds.center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    let held = h.layout().children[9].bounds;
    assert!(held.contains_half_open(pos));
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.selected(), Some("More settings"));
}

#[test]
fn portable_readers_can_focus_and_activate_a_distant_tab_after_resize() {
    for beyond in [false, true] {
        let mut h = platform::portable::PortableHost::new(
            host(Theme::default_dark(), true, true).widget,
            Theme::default_dark(),
        );
        h.access_beyond(beyond);
        for height in [100., 60., 100.] {
            h.resize(280., height, 2., true);
            h.frame();
        }
        let tree = ipc::parse_json(std::str::from_utf8(h.access()).unwrap()).unwrap();
        let tabs = tree
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n.get("role").and_then(|v| v.as_str()) == Some("Tab"))
            .collect::<Vec<_>>();
        assert_eq!(tabs.len(), 10);
        let last = tabs
            .iter()
            .find(|n| n.get("label").and_then(|v| v.as_str()) == Some("More settings"))
            .unwrap();
        assert_eq!(last.get("off").and_then(|v| v.as_bool()), Some(true));
        let id = last.get("id").unwrap().as_f64().unwrap() as f32;
        assert_ne!(h.event(21, 0., 0., id, 0., 0) & 1, 0);
        h.frame();
        assert_eq!(h.host.widget.selected(), Some("A"));
        visible(&mut h.host, 9);
        assert_ne!(h.event(16, 0., 0., id, 0., 0) & 1, 0);
        h.frame();
        assert_eq!(h.host.widget.selected(), Some("More settings"));
    }
}
