//! Independent commands on virtualized rows.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

#[test]
fn plain_lists_can_still_cross_threads() {
    fn transferable<T: Send + Sync>() {}
    transferable::<List>();
}

fn list() -> ActionList {
    let mut list = List::new(vec![
        ListRowItem::new("a", "Ada Lovelace").with_selected(true),
        ListRowItem::new("b", "Ada Lovelace")
            .with_description("A résumé → ".repeat(80))
            .with_meta("09:44")
            .with_badge("Draft"),
    ])
    .with_excerpts(true)
    .with_actions();
    list.set_unread("b", true);
    list.set_row_icon("b", IconName::File);
    list.set_row_actions(
        "b",
        [
            ListAction::new("keep", "Keep", IconName::Star),
            ListAction::new("remove", "Remove", IconName::Close).with_disabled(true),
            ListAction::new("archive", "Archive", IconName::Archive),
        ],
    );
    list
}
#[test]
fn buttons_are_independent_and_removed_rows_forget_them() {
    let mut h = HeadlessHost::new(list(), Theme::default_light(), 640, 320, 2., false);
    h.click_on("Keep").unwrap();
    assert_eq!(
        h.widget.take_row_action(),
        Some(("b".into(), "keep".into()))
    );
    h.click_on("Remove").unwrap();
    assert!(!h.widget.was_activated());
    assert_eq!(h.widget.selected_index(), Some(0));
    assert!(h.widget.take_row_action().is_none());
    let id = h.accessibility_tree().find_by_name("Archive").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(
        h.widget.take_row_action(),
        Some(("b".into(), "archive".into()))
    );
    h.widget.set_items(vec![]);
    h.layout();
    h.widget.set_items(vec![ListRowItem::new("b", "Ada")]);
    h.layout();
    assert!(h.accessibility_tree().find_by_name("Keep").is_none());
}
#[test]
fn tab_skips_disabled_and_arrows_return_to_the_row() {
    let mut h = HeadlessHost::new(list(), Theme::default_dark(), 640, 320, 2., false);
    h.click_on("Ada Lovelace").unwrap();
    h.widget.was_activated();
    for key in [Key::ArrowDown, Key::Tab, Key::Tab, Key::Enter] {
        assert!(h.press_key(key).handled);
    }
    assert_eq!(
        h.widget.take_row_action(),
        Some(("b".into(), "archive".into()))
    );
    assert!(!h.widget.was_activated());
    for key in [Key::ArrowUp, Key::Character(' ')] {
        h.press_key(key);
    }
    assert!(h.widget.was_activated());
    assert_eq!(h.widget.selected_index(), Some(0));
}
#[test]
fn refreshing_another_row_keeps_the_command_under_keyboard_focus() {
    let mut h = HeadlessHost::new(list(), Theme::default_dark(), 640, 320, 2., false);
    h.click_on("Ada Lovelace").unwrap();
    h.widget.was_activated();
    h.press_key(Key::ArrowDown);
    h.press_key(Key::Tab);
    h.widget
        .set_row_actions("a", [ListAction::new("pin", "Pin", IconName::Star)]);
    h.layout();
    assert!(h.press_key(Key::Enter).handled);
    assert_eq!(
        h.widget.take_row_action(),
        Some(("b".into(), "keep".into()))
    );
    assert!(!h.widget.was_activated());
}
#[test]
fn touch_menu_keeps_full_description_and_gap() {
    for t in [Theme::default_light(), Theme::default_dark()] {
        for (w, compact) in [(640, false), (320, true), (390, true)] {
            let mut h = HeadlessHost::new(list(), t.clone(), w, 400, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let row = tree
                .iter()
                .find(|n| {
                    n.description
                        .as_ref()
                        .is_some_and(|s| s.contains(&"A résumé → ".repeat(80)))
                })
                .unwrap();
            assert!(row.description.as_ref().unwrap().contains("Unread"));
            if !compact {
                continue;
            }
            let more = tree.find_by_name("More actions").unwrap().bounds;
            assert!(more.x - row.bounds.right() >= 8.);
            let pos = more.center();
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            for e in [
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
                h.dispatch_pointer(&e, PointerInfo::new(1, PointerKind::Touch));
            }
            h.widget
                .set_row_actions("a", [ListAction::new("pin", "Pin", IconName::Star)]);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.click_on("Archive").unwrap();
            assert_eq!(
                h.widget.take_row_action(),
                Some(("b".into(), "archive".into()))
            );
            assert_eq!(h.widget.selected_index(), Some(0));
        }
    }
}
#[test]
fn actions_at_end_of_long_list_are_reachable() {
    let mut l = List::new(
        (0..100_000)
            .map(|i| ListRowItem::new(i.to_string(), "Report"))
            .collect(),
    )
    .with_actions();
    l.set_row_actions("99999", [ListAction::new("keep", "Keep", IconName::Star)]);
    let mut h = HeadlessHost::new(l, Theme::default_dark(), 640, 200, 2., false);
    h.click_on("Report").unwrap();
    h.press_key(Key::End);
    assert!(h.layout().children.len() < 12);
    h.click_on("Keep").unwrap();
    assert_eq!(
        h.widget.take_row_action(),
        Some(("99999".into(), "keep".into()))
    );
}

#[test]
fn reader_presses_the_named_row_even_when_another_row_has_keyboard_focus() {
    let mut h = HeadlessHost::new(
        List::new(vec![
            ListRowItem::new("a", "First"),
            ListRowItem::new("b", "Second").with_selected(true),
        ]),
        Theme::default_light(),
        640,
        280,
        2.,
        false,
    );
    let id = h.accessibility_tree().find_by_name("First").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(h.widget.selected_index(), Some(0));
}
#[test]
fn old_action_cannot_trigger_the_same_label_on_a_different_row() {
    let mut l = List::new(vec![
        ListRowItem::new("a", "Draft"),
        ListRowItem::new("b", "Draft"),
    ])
    .with_actions();
    for key in ["a", "b"] {
        l.set_row_actions(
            key,
            [ListAction::new("archive", "Archive", IconName::Archive)],
        );
    }
    let mut h = HeadlessHost::new(l, Theme::default_dark(), 640, 280, 2., false);
    let id = h.accessibility_tree().find_by_name("Archive").unwrap().id;
    h.widget.set_items(vec![ListRowItem::new("b", "Draft")]);
    h.layout();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(h.widget.take_row_action().is_none());
}

#[test]
fn the_application_selects_a_row_that_was_opened_elsewhere() {
    let rows = (0..200).map(|i| ListRowItem::new(i.to_string(), format!("Row {i}")));
    let mut host = HeadlessHost::new(
        List::new(rows.collect()),
        Theme::default_dark(),
        320,
        300,
        1.,
        false,
    );
    host.layout();
    host.widget.set_selected_id(Some("150"));
    let tree = host.accessibility_tree();
    assert!(tree.find_by_name("Row 150").is_some());
    assert_eq!(host.widget.selected_index(), Some(150));
    assert!(!host.widget.was_activated());
    host.widget.set_selected_id(None);
    assert_eq!(host.widget.selected_index(), None);
}

#[test]
fn a_person_before_a_row_tells_who_is_there_without_repeating_the_name() {
    let mut list = List::new(vec![
        ListRowItem::new("a", "Ada Lovelace").with_meta("09:44"),
    ]);
    let face = Avatar::new("Ada Lovelace").with_status(AvatarStatus::Online);
    list.set_row_avatar("a", face);
    let mut host = HeadlessHost::new(list, Theme::default_dark(), 320, 200, 1., false);
    let tree = host.accessibility_tree();
    let row = tree.find_by_name("Ada Lovelace").unwrap();
    assert_eq!(row.description.as_deref(), Some("Online, 09:44"));
    assert!(host.audit().is_empty());
}

#[test]
fn two_faces_name_one_image_and_leave_the_row_in_charge() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut list = List::new(vec![ListRowItem::new("a", "Design")]);
            let pair = AvatarPair::new(Avatar::new("Ada"), Avatar::new("Grace"));
            list.set_row_avatar_pair("a", pair);
            let mut host = HeadlessHost::new(list, theme.clone(), 320, 160, 2., compact);
            let tree = host.accessibility_tree();
            let pair = tree.find_by_name("Ada and Grace").unwrap();
            assert!(pair.bounds.width > pair.bounds.height);
            assert!(host.audit().is_empty());
            host.click_on("Ada and Grace").unwrap();
            assert!(host.widget.was_activated());
            host.press_key(Key::Enter);
            assert!(host.widget.was_activated());
        }
    }
}

#[test]
fn refreshed_rows_keep_keyboard_focus_on_the_same_command_by_key() {
    let mut h = HeadlessHost::new(list(), Theme::default_dark(), 640, 320, 2., false);
    h.click_on("Ada Lovelace").unwrap();
    h.widget.was_activated();
    h.press_key(Key::ArrowDown);
    h.press_key(Key::Tab);
    h.widget.set_items(vec![
        ListRowItem::new("b", "Updated draft"),
        ListRowItem::new("a", "Other draft"),
    ]);
    h.widget.set_row_actions(
        "b",
        [
            ListAction::new("archive", "Archive", IconName::Archive),
            ListAction::new("keep", "Keep", IconName::Star),
        ],
    );
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_row_action(),
        Some(("b".into(), "keep".into()))
    );
    assert!(!h.widget.was_activated());
}
