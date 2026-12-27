//! Folders, a list and what was chosen: beside each other in a wide window, one after the other on
//! a phone.
use rusty_gui::{
    AccessAction, AccessActionKind, BackPhase, platform::headless::HeadlessHost, prelude::*,
};

type Host = HeadlessHost<WindowRoot<Shared<PageColumns>>>;

fn mailbox(width: u32, compact: bool, theme: Theme) -> (Host, Shared<PageColumns>) {
    let list = |names: &[&str]| {
        List::new(
            names
                .iter()
                .map(|n| ListRowItem::new(*n, *n))
                .collect::<Vec<_>>(),
        )
    };
    let columns = shared(
        PageColumns::new()
            .column(
                PageColumn::new("Folders", list(&["Inbox", "Sent"])).with_width(180., 200., 280.),
            )
            .column(
                PageColumn::new("Inbox", list(&["The bell", "Lamps"]))
                    .with_width(260., 300., 420.)
                    .with_tools(IconButton::new(IconName::Edit, "Write")),
            )
            .column(
                PageColumn::new(
                    "The bell",
                    Column::new().push(TextBox::new().with_label("Answer").with_value("Hi")),
                )
                .with_width(320., 320., 900.),
            ),
    );
    columns.borrow_mut().show(1);
    let root = WindowRoot::new(columns.clone()).with_margin(0.);
    let mut host =
        HeadlessHost::new(root, theme, width, 640, 1., compact).with_padding(Insets::all(0.));
    settle(&mut host);
    (host, columns)
}
fn settle(host: &mut Host) {
    host.layout();
    for _ in 0..40 {
        host.dispatch(&Event::Tick { dt_ms: 16. });
        host.layout();
    }
}
fn there(host: &mut Host, name: &str) -> bool {
    let tree = host.accessibility_tree();
    tree.find_by_name(name).is_some()
}

#[test]
fn as_many_pages_stand_side_by_side_as_the_window_has_room_for() {
    for (width, compact, seen) in [(1200, false, 0..3), (700, false, 1..3), (390, true, 1..2)] {
        let (_, columns) = mailbox(width, compact, Theme::default_dark());
        assert_eq!(columns.borrow().visible(), seen, "{width}");
    }
}

#[test]
fn on_a_phone_the_next_page_comes_over_the_list_and_the_arrow_leads_back() {
    let (mut host, columns) = mailbox(390, true, Theme::default_dark());
    columns.borrow_mut().show(2);
    settle(&mut host);
    assert!(there(&mut host, "Hi") || there(&mut host, "The bell"));
    assert!(!there(&mut host, "Write"));
    host.click_on("Back").unwrap();
    settle(&mut host);
    assert_eq!(columns.borrow_mut().take_change(), Some(1));
    assert!(there(&mut host, "Write"));
    host.click_on("Back").unwrap();
    settle(&mut host);
    assert!(there(&mut host, "Sent"));
    assert!(!there(&mut host, "Back"));
}

#[test]
fn the_back_gesture_pulls_the_page_along_and_can_be_given_up() {
    let (mut host, columns) = mailbox(390, true, Theme::default_dark());
    columns.borrow_mut().show(2);
    settle(&mut host);
    let id = columns.id();
    let say = |host: &mut Host, phase| {
        host.perform_accessibility_action(id, &AccessAction::Back(phase));
        host.layout();
    };
    let tree = host.accessibility_tree();
    let page = tree.iter().find(|n| n.id == id).unwrap();
    assert!(page.actions.contains(&AccessActionKind::Back));
    say(&mut host, BackPhase::Moved(0.5));
    let x = host
        .accessibility_tree()
        .find_by_name("Back")
        .unwrap()
        .bounds
        .x;
    assert!(x > 150., "{x}");
    say(&mut host, BackPhase::Cancelled);
    settle(&mut host);
    assert_eq!(columns.borrow().shown(), 2);
    say(&mut host, BackPhase::Done);
    settle(&mut host);
    assert_eq!(columns.borrow().shown(), 1);
}

#[test]
fn a_line_between_two_pages_is_dragged_or_moved_with_the_arrows() {
    let (mut host, columns) = mailbox(1200, false, Theme::default_dark());
    let drag = |host: &mut Host, from: f32, to: f32| {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let at = |x| Point::new(x, 300.);
        host.dispatch(&Event::PointerDown {
            pos: at(from),
            button,
            modifiers,
        });
        host.dispatch(&Event::PointerMove(at(to)));
        host.dispatch(&Event::PointerUp {
            pos: at(to),
            button,
            modifiers,
        });
        host.layout();
    };
    drag(&mut host, 200., 250.);
    assert_eq!(columns.borrow().width(0), Some(250.));
    // Never wider than allowed, and the others keep their room.
    drag(&mut host, 250., 900.);
    assert_eq!(columns.borrow().width(0), Some(280.));
    for _ in 0..12 {
        let line = host.accessibility_tree();
        if line
            .focused()
            .is_some_and(|n| n.label.starts_with("Resize"))
        {
            break;
        }
        host.press_key(Key::Tab);
    }
    host.press_key(Key::ArrowLeft);
    assert_eq!(columns.borrow().width(0), Some(264.));
}

#[test]
fn the_keyboard_goes_through_all_pages_and_not_into_the_ones_away() {
    let (mut host, _) = mailbox(1200, false, Theme::default_dark());
    let mut seen = vec![];
    for _ in 0..7 {
        host.press_key(Key::Tab);
        let tree = host.accessibility_tree();
        seen.push(tree.focused().map_or(String::new(), |n| n.label.clone()));
    }
    assert!(seen.contains(&"Write".into()), "{seen:?}");
    assert!(seen.iter().any(|s| s.starts_with("Resize")), "{seen:?}");
    let (mut host, _) = mailbox(390, true, Theme::default_dark());
    let mut seen = vec![];
    for _ in 0..4 {
        host.press_key(Key::Tab);
        let tree = host.accessibility_tree();
        seen.push(tree.focused().map_or(String::new(), |n| n.label.clone()));
    }
    assert_eq!(seen[0], "Back", "{seen:?}");
    assert!(
        !seen.iter().any(|s| s.contains("Resize") || s == "Sent"),
        "{seen:?}"
    );
}

#[test]
fn a_page_taken_away_comes_back() {
    let (mut host, columns) = mailbox(1200, false, Theme::default_dark());
    columns.borrow_mut().set_hidden(0, true);
    host.layout();
    assert!(!there(&mut host, "Sent"));
    columns.borrow_mut().set_hidden(0, false);
    host.layout();
    assert!(there(&mut host, "Sent"));
}

#[test]
fn every_width_is_clean_in_both_themes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [
            (1200, false),
            (700, false),
            (320, true),
            (390, true),
            (900, true),
        ] {
            let (mut host, columns) = mailbox(width, compact, theme.clone());
            for page in 0..3 {
                columns.borrow_mut().show(page);
                settle(&mut host);
                let findings = host.audit();
                assert!(findings.is_empty(), "{width} {page}: {findings:#?}");
            }
        }
    }
}

#[test]
fn a_page_taken_away_leaves_no_line_to_drag_beside_the_one_that_is_left() {
    let (mut host, columns) = mailbox(390, true, Theme::default_dark());
    columns.borrow_mut().set_hidden(2, true);
    columns.borrow_mut().show(1);
    host.layout();
    let tree = host.accessibility_tree();
    assert!(!tree.iter().any(|n| n.label.starts_with("Resize")));
    assert!(host.audit().is_empty());
}

#[test]
fn what_stands_in_place_of_a_title_gets_its_own_line_when_there_is_no_room() {
    for (scale, below) in [(1., false), (2., true)] {
        let tools = Row::new()
            .push(IconButton::new(IconName::Trash, "Delete"))
            .push(IconButton::new(IconName::Edit, "Write"));
        let columns = shared(
            PageColumns::new()
                .column(PageColumn::new("Notes", Text::new("Tides")).with_width(200., 200., 300.))
                .column(
                    PageColumn::new("Note", Column::new().push(Button::new("Below")))
                        .with_width(320., 320., 900.)
                        .with_header(TextBox::new().with_label("Search"))
                        .with_tools(tools),
                ),
        );
        columns.borrow_mut().show(1);
        let theme = Theme::default_dark().with_text_scale(scale);
        let mut host = HeadlessHost::new(
            WindowRoot::new(columns).with_margin(0.),
            theme,
            360,
            640,
            1.,
            true,
        )
        .with_padding(Insets::ZERO);
        settle(&mut host);
        assert!(host.audit().is_empty(), "{scale}: {:?}", host.audit());
        let tree = host.accessibility_tree();
        let place = |name: &str| tree.find_by_name(name).unwrap().bounds;
        let search = place("Search");
        assert_eq!(search.y >= place("Back").bottom(), below, "{scale}");
        assert!(search.width > 80. && place("Below").y >= search.bottom());
        host.click_on("Search").unwrap();
        host.type_text("moon");
        let tree = host.accessibility_tree();
        let value = tree.find_by_name("Search").unwrap().value.clone();
        assert!(format!("{value:?}").contains("moon"));
    }
}
