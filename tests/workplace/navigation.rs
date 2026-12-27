use super::*;

#[test]
fn moving_a_place_by_mouse_or_keys_keeps_shortcuts_and_survives_a_refresh() {
    let (mut host, store) = wide("home");
    let place = |host: &mut HeadlessHost<Root>, name: &str| {
        host.accessibility_tree()
            .find_by_name(name)
            .unwrap()
            .bounds
            .center()
    };
    let start = place(&mut host, "Mail");
    let before = place(&mut host, "Home");
    let end = Point::new(before.x, before.y - 5.);
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    host.dispatch(&Event::PointerDown {
        pos: start,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerMove(end));
    host.dispatch(&Event::PointerUp {
        pos: end,
        button,
        modifiers,
    });
    settle(&mut host);
    assert!(place(&mut host, "Mail").y < place(&mut host, "Home").y);
    host.press_key(Key::Home);
    host.dispatch(&Event::KeyDown {
        key: Key::ArrowDown,
        modifiers: Modifiers {
            alt: true,
            ..modifiers
        },
        keypad: false,
    });
    store.borrow_mut().set_online(false);
    settle(&mut host);
    let y = place(&mut host, "Mail").y;
    assert!(place(&mut host, "Home").y < y && y < place(&mut host, "Chat").y);
    host.dispatch(&Event::KeyDown {
        key: Key::Character('3'),
        modifiers: Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            meta: cfg!(target_os = "macos"),
            ..modifiers
        },
        keypad: false,
    });
    settle(&mut host);
    assert!(there(&mut host, "Conversations"));
}

#[test]
fn the_rail_can_stay_on_the_right() {
    let (mut host, _) = wide("settings");
    press(&mut host, "Navigation");
    press(&mut host, "Rail on the right");
    press(&mut host, "Mail");
    assert!(
        host.accessibility_tree()
            .find_by_name("Your account")
            .unwrap()
            .bounds
            .x
            > 1200.
    );
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn choosing_a_phone_place_keeps_every_destination_reachable() {
    let (mut host, _) = start("navigation", Theme::default_light(), true);
    press(&mut host, "First place");
    press(&mut host, "Notes");
    press(&mut host, "Second place");
    press(&mut host, "Notes");
    press(&mut host, "Back");
    let tree = host.accessibility_tree();
    assert!(
        tree.find_by_name("Chat").unwrap().bounds.x < tree.find_by_name("Notes").unwrap().bounds.x
    );
    assert!(there(&mut host, "Notes"));
    press(&mut host, "More");
    assert!(there(&mut host, "Home"));
    press(&mut host, "Home");
    assert!(there(&mut host, "Changed files"));
    press(&mut host, "Notes");
    assert!(there(&mut host, "New note"));
}
