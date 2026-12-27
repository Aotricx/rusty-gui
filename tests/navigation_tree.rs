//! Keyboard, touch and accessible folder navigation.
use rusty_gui::{
    AccessAction, AccessActionKind,
    input::{PointerInfo, PointerKind},
    platform::headless::HeadlessHost,
    prelude::*,
};

fn folders() -> NavigationTree {
    NavigationTree::new([
        NavigationNode::new("fav", "Pinned").with_destination("inbox"),
        NavigationNode::new("root", "Accounts").branch(true),
        NavigationNode::new("a/..", "Inbox")
            .with_destination("inbox")
            .at_depth(1)
            .with_unread(3),
        NavigationNode::new("x", "Private").at_depth(1).disabled(),
        NavigationNode::new("y", "Sent").at_depth(1),
        NavigationNode::new("z", "Archive"),
    ])
}

#[test]
fn aliases_open_one_destination_and_keyboard_skips_disabled_rows() {
    let mut h = HeadlessHost::new(folders(), Theme::default_dark(), 350, 400, 2., false);
    h.click_on("Pinned").unwrap();
    assert_eq!(
        h.widget.take_event(),
        Some(NavigationEvent::Open {
            key: "fav".into(),
            destination: "inbox".into()
        })
    );
    h.press_key(Key::Character('i'));
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_event(),
        Some(NavigationEvent::Open {
            key: "a/..".into(),
            destination: "inbox".into()
        })
    );
    h.press_key(Key::ArrowDown);
    assert_eq!(h.widget.focused_key(), Some("y"));
    h.press_key(Key::ArrowLeft);
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.focused_key(), Some("root"));
    assert_eq!(
        h.widget.take_event(),
        Some(NavigationEvent::Toggle("root".into(), false))
    );
    h.press_key(Key::ArrowRight);
    assert_eq!(
        h.widget.take_event(),
        Some(NavigationEvent::Toggle("root".into(), true))
    );
    let tree = h.accessibility_tree();
    let x = tree.find_by_name("Private").unwrap();
    assert_eq!((x.level, x.place), (Some(2), Some((2, 3))));
    assert!(
        !h.perform_accessibility_action(x.id, &AccessAction::Press)
            .handled
    );
    let item = tree.find_by_name("Sent").unwrap();
    h.perform_accessibility_action(item.id, &AccessAction::ShowMenu);
    assert_eq!(
        h.widget.take_event(),
        Some(NavigationEvent::Menu("y".into()))
    );
}

#[test]
fn disclosure_and_open_are_different_touch_targets() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(false, 560), (true, 320), (true, 390)] {
            let mut h = HeadlessHost::new(folders(), theme.clone(), width, 420, 2., compact);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:#?}");
            h.click_on("Accounts").unwrap();
            assert!(matches!(
                h.widget.take_event(),
                Some(NavigationEvent::Open { .. })
            ));
            h.widget.select("y");
            let tree = h.accessibility_tree();
            let row = tree.find_by_name("Accounts").unwrap();
            assert!(row.supports(AccessActionKind::Collapse));
            let pos = Point::new(row.bounds.x + row.bounds.height / 2., row.bounds.center().y);
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for ev in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(&ev, PointerInfo::new(5, PointerKind::Touch));
            }
            assert_eq!(
                h.widget.take_event(),
                Some(NavigationEvent::Toggle("root".into(), false))
            );
            assert_eq!(h.widget.focused_key(), Some("root"));
            assert!(h.accessibility_tree().find_by_name("Sent").is_none());
            assert!(h.audit().is_empty());
            h.perform_accessibility_action(row.id, &AccessAction::Expand);
            assert!(h.accessibility_tree().find_by_name("Sent").is_some());
        }
    }
}

#[test]
fn empty_refresh_loading_failure_and_a_large_directory() {
    let mut h = HeadlessHost::new(
        NavigationTree::new([]),
        Theme::default_light(),
        320,
        320,
        2.,
        true,
    );
    assert!(h.audit().is_empty());
    h.widget.set_nodes([
        NavigationNode::new("l", "Loading").disabled(),
        NavigationNode::new("f", "Failed to load. Retry"),
    ]);
    h.click_on("Failed to load. Retry").unwrap();
    assert!(matches!(
        h.widget.take_event(),
        Some(NavigationEvent::Open { .. })
    ));
    h.widget
        .set_nodes((0..100_000).map(|i| NavigationNode::new(i.to_string(), format!("Folder {i}"))));
    h.layout();
    h.press_key(Key::End);
    let tree = h.accessibility_tree();
    assert!(tree.iter().count() < 20);
    assert_eq!(
        tree.find_by_name("Folder 99999").unwrap().place,
        Some((100000, 100000))
    );
    h.widget
        .set_nodes([NavigationNode::new("99999", "雪".repeat(500)).with_unread(12345)]);
    assert_eq!(h.widget.focused_key(), Some("99999"));
    assert!(h.audit().is_empty());
}

#[test]
fn unread_refresh_keeps_the_folders_being_browsed_in_view() {
    let rows = |unread| {
        (0..50).map(move |i| {
            NavigationNode::new(i.to_string(), format!("Folder {i}")).with_unread(unread)
        })
    };
    let mut h = HeadlessHost::new(
        NavigationTree::new(rows(1)),
        Theme::default_light(),
        320,
        320,
        2.,
        true,
    );
    let start = h.layout();
    let pos = start.bounds.center();
    h.dispatch(&Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 530.,
        modifiers: Modifiers::default(),
    });
    let before = h.layout().children[0].clone();
    assert_ne!(before.id, start.children[0].id);
    h.widget.set_nodes(rows(2));
    let after = h.layout().children[0].clone();
    assert_eq!(after.id, before.id);
    assert_eq!(after.bounds.y, before.bounds.y);
}
