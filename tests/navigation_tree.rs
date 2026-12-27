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

fn with_commands() -> NavigationTree {
    let commands = || {
        [
            MenuItem::action("rename", "Rename"),
            MenuItem::Separator,
            MenuItem::Action {
                id: "delete".into(),
                label: "Delete".into(),
                shortcut_hint: None,
                danger: true,
                disabled: false,
            },
        ]
    };
    NavigationTree::new([
        NavigationNode::new("in", "Inbox").with_unread(3),
        NavigationNode::new("a", "Suppliers")
            .with_unread(2)
            .with_menu(commands()),
        NavigationNode::new("b", "Press").with_menu(commands()),
    ])
}
/// The menu key, as every system sends it.
const MENU: Key = Key::Character('\u{f735}');
fn command(key: &str, action: &str) -> Option<NavigationEvent> {
    Some(NavigationEvent::Command {
        key: key.into(),
        action: action.into(),
    })
}
fn secondary_click(h: &mut HeadlessHost<NavigationTree>, name: &str) {
    let pos = h.accessibility_tree().find_by_name(name).unwrap().bounds;
    let pos = pos.center();
    let (button, modifiers) = (MouseButton::Right, Modifiers::default());
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::ContextMenu { pos });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
}

#[test]
fn a_row_shows_its_own_commands_and_says_which_was_chosen() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(with_commands(), theme.clone(), 340, 420, 2., compact);
            secondary_click(&mut h, "Suppliers, 2 unread");
            assert_eq!(h.widget.take_event(), None);
            assert!(h.audit().is_empty(), "{:#?}", h.audit());
            h.click_on("Rename").unwrap();
            assert_eq!(h.widget.take_event(), command("a", "rename"));
            assert!(h.accessibility_tree().find_by_name("Rename").is_none());

            // The same with keys. Escape leaves the folder as it is.
            h.press_key(Key::ArrowDown);
            h.press_key(MENU);
            assert!(h.audit().is_empty(), "{:#?}", h.audit());
            h.press_key(Key::Escape);
            assert_eq!(h.widget.take_event(), None);
            h.press_key(MENU);
            h.press_key(Key::End);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_event(), command("b", "delete"));
            assert_eq!(h.widget.focused_key(), Some("b"));

            // A row without a menu leaves it to the host, once for each click.
            secondary_click(&mut h, "Inbox, 3 unread");
            let menu = Some(NavigationEvent::Menu("in".into()));
            assert_eq!((h.widget.take_event(), h.widget.take_event()), (menu, None));
        }
    }
}

#[test]
fn the_button_of_a_row_opens_its_menu_and_not_the_folder() {
    let mut h = HeadlessHost::new(with_commands(), Theme::default_light(), 340, 420, 2., false);
    let row = h.accessibility_tree();
    let row = row.find_by_name("Suppliers, 2 unread").unwrap().bounds;
    let end = Point::new(row.right() - row.height / 2., row.center().y);
    h.dispatch(&Event::PointerMove(end));
    let (button, modifiers, pos) = (MouseButton::Left, Modifiers::default(), end);
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.take_event(), None);
    h.click_on("Delete").unwrap();
    assert_eq!(h.widget.take_event(), command("a", "delete"));
}

#[test]
fn a_menu_stays_through_a_refresh_and_goes_with_its_row() {
    let mut h = HeadlessHost::new(folders(), Theme::default_light(), 340, 420, 2., false);
    let row = |name| NavigationNode::new("a", name).with_menu([MenuItem::action("x", "Rename")]);
    h.widget.set_nodes([row("Press")]);
    h.layout();
    secondary_click(&mut h, "Press");
    h.widget.set_nodes([row("Press").with_unread(1)]);
    h.layout();
    assert!(h.accessibility_tree().find_by_name("Rename").is_some());
    h.widget.set_nodes([NavigationNode::new("b", "Private")]);
    h.layout();
    assert!(h.accessibility_tree().find_by_name("Rename").is_none());
}
