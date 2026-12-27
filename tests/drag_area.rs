//! Mails dragged onto folders.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*, widgets::ActionList};

type Area = Shared<DragArea>;
fn mails(compact: bool) -> (HeadlessHost<WindowRoot<Area>>, Area, Shared<ActionList>) {
    let rows = ["Offer", "Opening hours", "Bell"];
    let list = rows.map(|name| ListRowItem::new(name, name));
    let list = shared(
        List::new(list.to_vec())
            .with_label("Mails")
            .with_multiple(true)
            .with_actions(),
    );
    let tree = shared(NavigationTree::new([
        NavigationNode::new("archive", "Archive"),
        NavigationNode::new("projects", "Projects").branch(false),
    ]));
    let side = Sizing::shrink().with_width(Length::Fixed(200.));
    let both = Row::new()
        .push_sized(tree.clone(), side)
        .push_sized(list.clone(), Sizing::fill());
    let rows = list.clone();
    let area = shared(DragArea::new(
        both,
        move |at| rows.borrow().ids_at(at),
        move || tree.borrow().drag_targets(),
    ));
    let root = WindowRoot::new(area.clone()).with_margin(0.);
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 640, 400, 1., compact)
        .with_padding(Insets::ZERO);
    host.layout();
    (host, area, list)
}
fn middle(host: &mut HeadlessHost<WindowRoot<Area>>, name: &str) -> Point {
    let tree = host.accessibility_tree();
    tree.find_by_name(name).unwrap().bounds.center()
}
fn mouse(pos: Point, down: bool, modifiers: Modifiers) -> Event {
    let button = MouseButton::Left;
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
const PLAIN: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};

#[test]
fn chosen_rows_go_into_the_folder_together_and_none_opens() {
    let (mut host, area, list) = mails(false);
    let (first, second) = (
        middle(&mut host, "Offer"),
        middle(&mut host, "Opening hours"),
    );
    host.dispatch(&mouse(first, true, PLAIN));
    host.dispatch(&mouse(first, false, PLAIN));
    assert!(list.borrow_mut().was_activated());
    let more = Modifiers {
        shift: true,
        ..PLAIN
    };
    host.dispatch(&mouse(second, true, more));
    host.dispatch(&mouse(second, false, more));
    let folder = middle(&mut host, "Archive");
    host.dispatch(&mouse(first, true, PLAIN));
    host.dispatch(&Event::PointerMove(folder));
    assert!(area.borrow().is_moving());
    host.layout();
    host.dispatch(&mouse(folder, false, PLAIN));
    let keys = vec!["Offer".to_owned(), "Opening hours".to_owned()];
    assert_eq!(
        area.borrow_mut().take_move(),
        Some((keys, "archive".to_owned()))
    );
    assert!(!list.borrow_mut().was_activated());
    assert!(!area.borrow().is_moving());
}

#[test]
fn a_closed_folder_opens_under_a_drag_and_escape_ends_it() {
    let (mut host, area, _) = mails(false);
    let (row, folder) = (middle(&mut host, "Bell"), middle(&mut host, "Projects"));
    host.dispatch(&mouse(row, true, PLAIN));
    host.dispatch(&Event::PointerMove(folder));
    host.dispatch(&Event::Tick { dt_ms: 700. });
    assert_eq!(area.borrow_mut().take_open().as_deref(), Some("projects"));
    host.press_key(Key::Escape);
    host.dispatch(&mouse(folder, false, PLAIN));
    assert_eq!(area.borrow_mut().take_move(), None);
}

#[test]
fn the_keyboard_chooses_a_folder_and_goes_back_to_the_list() {
    for compact in [false, true] {
        let (mut host, area, list) = mails(compact);
        host.press_key(Key::Tab);
        host.press_key(Key::Tab);
        host.press_key(Key::ArrowDown);
        assert_eq!(list.borrow().selected_ids().len(), 1, "keys reach the list");
        area.borrow_mut().start_move(["Bell".to_owned()]);
        host.layout();
        let found = host.audit();
        assert!(found.is_empty(), "{found:#?}");
        host.press_key(Key::ArrowDown);
        host.press_key(Key::Enter);
        let moved = area.borrow_mut().take_move().unwrap();
        assert_eq!(moved.1, "projects");
        assert!(host.accessibility_tree().find_by_name("Offer").is_some());
    }
}
