//! Choosing a set of stable rows without opening documents.
use rusty_gui::{
    AccessValue, AccessibilityChange, LivePoliteness, accessibility::diff_trees,
    platform::headless::HeadlessHost, prelude::*,
};

type Host = HeadlessHost<List>;
fn primary() -> Modifiers {
    Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    }
}
fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Default::default()
    }
}
fn rows() -> Vec<ListRowItem> {
    ["Ada", "Grace", "Disabled", "Katherine", "Dorothy"]
        .into_iter()
        .map(|name| ListRowItem::new(name, name).with_disabled(name == "Disabled"))
        .collect()
}
fn host(theme: Theme, compact: bool) -> Host {
    Host::new(
        List::new(rows()).with_multiple(true).with_label("People"),
        theme,
        if compact { 320 } else { 620 },
        430,
        2.,
        compact,
    )
}
fn key(h: &mut Host, key: Key, modifiers: Modifiers) {
    assert!(
        h.dispatch(&Event::KeyDown {
            key,
            keypad: false,
            modifiers
        })
        .handled
    );
}
fn press(h: &mut Host, name: &str, modifiers: Modifiers, hold: bool) {
    let pos = h
        .accessibility_tree()
        .find_by_name(name)
        .unwrap()
        .bounds
        .center();
    let button = MouseButton::Left;
    let touch = PointerInfo::new(7, PointerKind::Touch);
    let down = Event::PointerDown {
        pos,
        button,
        modifiers,
    };
    let up = Event::PointerUp {
        pos,
        button,
        modifiers,
    };
    if h.compact {
        h.dispatch_pointer(&down, touch);
        if hold {
            assert!(h.dispatch_pointer(&Event::LongPress { pos }, touch).handled);
        }
        h.dispatch_pointer(&up, touch);
    } else {
        h.dispatch(&down);
        h.dispatch(&up);
    }
}
#[test]
fn toggle_range_reverse_and_return_to_one() {
    let mut h = host(Theme::default_dark(), false);
    press(&mut h, "Ada", Modifiers::default(), false);
    assert!(h.widget.was_activated());
    press(&mut h, "Grace", primary(), false);
    assert_eq!(h.widget.selected_ids(), ["Ada", "Grace"]);
    press(&mut h, "Dorothy", shift(), false);
    assert_eq!(h.widget.selected_ids(), ["Grace", "Katherine", "Dorothy"]);
    key(&mut h, Key::ArrowUp, shift());
    assert_eq!(h.widget.selected_ids(), ["Grace", "Katherine"]);
    key(&mut h, Key::ArrowUp, shift());
    assert_eq!(h.widget.selected_ids(), ["Grace"]);
    key(&mut h, Key::Character('a'), primary());
    assert_eq!(
        h.widget.selected_ids(),
        ["Ada", "Grace", "Katherine", "Dorothy"]
    );
    assert!(h.widget.take_selection_changed());
    key(&mut h, Key::Character('a'), primary());
    assert!(!h.widget.take_selection_changed());
    h.press_key(Key::Escape);
    assert_eq!(h.widget.selected_ids(), ["Grace"]);
    assert!(h.widget.take_selection_changed());
    assert!(!h.widget.was_activated());
    assert!(!h.press_key(Key::Escape).handled);
}
#[test]
fn primary_arrows_and_space_choose_separate_rows_without_opening() {
    let mut h = host(Theme::default_dark(), false);
    press(&mut h, "Ada", Modifiers::default(), false);
    assert!(h.widget.was_activated());
    assert!(h.widget.take_selection_changed());
    key(&mut h, Key::ArrowDown, primary());
    key(&mut h, Key::ArrowDown, primary());
    assert_eq!(h.widget.selected_ids(), ["Ada"]);
    assert!(!h.widget.take_selection_changed());
    key(&mut h, Key::Character(' '), primary());
    assert_eq!(h.widget.selected_ids(), ["Ada", "Katherine"]);
    assert!(h.widget.take_selection_changed());
    key(&mut h, Key::ArrowUp, primary());
    key(&mut h, Key::ArrowUp, primary());
    assert!(!h.widget.take_selection_changed());
    key(&mut h, Key::Character(' '), primary());
    assert_eq!(h.widget.selected_ids(), ["Katherine"]);
    assert!(h.widget.take_selection_changed());
    assert!(!h.widget.was_activated());
}
#[test]
fn selection_follows_ids_and_programmatic_choice_replaces_the_set() {
    let mut h = host(Theme::default_light(), false);
    h.widget.set_selected_id(Some("Grace"));
    h.focused = Some(h.widget.id());
    key(&mut h, Key::ArrowDown, shift());
    let mut items = rows();
    items.reverse();
    h.widget.set_items(items);
    assert_eq!(h.widget.selected_ids(), ["Katherine", "Grace"]);
    h.widget.take_selection_changed();
    h.widget.set_items(rows()[..2].to_vec());
    assert_eq!(h.widget.selected_ids(), ["Grace"]);
    assert!(h.widget.take_selection_changed());
    h.widget.set_selected_id(Some("Ada"));
    assert_eq!(h.widget.selected_ids(), ["Ada"]);
    h.widget.clear_selection();
    assert!(h.widget.selected_ids().is_empty());
    h.widget.set_items(vec![]);
    assert!(h.audit().is_empty());
}
#[test]
fn hold_then_toggle_and_announce_the_count() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = host(theme.clone(), compact);
            let before = h.accessibility_tree();
            press(
                &mut h,
                "Ada",
                if compact {
                    Modifiers::default()
                } else {
                    primary()
                },
                compact,
            );
            press(
                &mut h,
                "Katherine",
                if compact {
                    Default::default()
                } else {
                    primary()
                },
                false,
            );
            assert_eq!(h.widget.selected_ids(), ["Ada", "Katherine"]);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let list = tree.find_by_name("People").unwrap();
            assert_eq!(list.value, Some(AccessValue::Text("2 selected".into())));
            assert!(diff_trees(&before,&tree).iter().any(|change|matches!(change,
                AccessibilityChange::Announcement{text,politeness:LivePoliteness::Polite,..} if text=="2 selected"
            )));
            assert_eq!(
                tree.find_by_name("Katherine").unwrap().states.selected,
                Some(true)
            );
            press(
                &mut h,
                "Ada",
                if compact {
                    Default::default()
                } else {
                    primary()
                },
                false,
            );
            assert_eq!(h.widget.selected_ids(), ["Katherine"]);
            assert!(!h.widget.was_activated());
            if compact {
                press(&mut h, "Katherine", Default::default(), false);
                assert!(h.widget.selected_ids().is_empty());
                press(&mut h, "Grace", Default::default(), false);
                assert!(h.widget.was_activated());
            }
        }
    }
}
#[test]
fn select_all_includes_offscreen_rows() {
    let mut h = host(Theme::default_light(), true);
    h.widget.set_items(
        (0..100_000)
            .map(|i| ListRowItem::new(i.to_string(), "Résumé ".repeat(12)))
            .collect(),
    );
    h.focused = Some(h.widget.id());
    h.layout();
    key(&mut h, Key::Character('A'), primary());
    assert_eq!(h.widget.selected_ids().len(), 100_000);
    assert!(h.layout().children.len() < 15);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}

#[test]
fn row_commands_do_not_change_a_batch_selection() {
    let mut list = List::new(rows()).with_multiple(true).with_actions();
    list.set_row_actions(
        "Ada",
        [
            ListAction::new("keep", "Keep", IconName::Star),
            ListAction::new("archive", "Archive", IconName::Archive),
        ],
    );
    let mut h = HeadlessHost::new(list, Theme::default_light(), 320, 420, 2., true);
    let pos = h
        .accessibility_tree()
        .find_by_name("Grace")
        .unwrap()
        .bounds
        .center();
    h.dispatch(&Event::LongPress { pos });
    h.click_on("Dorothy").unwrap();
    h.widget.take_selection_changed();
    h.click_on("More actions").unwrap();
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    h.click_on("Keep").unwrap();
    assert_eq!(
        h.widget.take_row_action(),
        Some(("Ada".into(), "keep".into()))
    );
    assert!(!h.widget.take_selection_changed());
    assert_eq!(h.widget.selected_ids(), ["Grace", "Dorothy"]);
    assert!(!h.widget.was_activated());
}

#[test]
fn reaching_the_end_and_appending_a_page_keeps_the_reader_in_place() {
    let mut h = host(Theme::default_light(), true);
    h.height = 170;
    h.layout();
    assert!(!h.widget.at_end());
    h.click_on("Ada").unwrap();
    h.press_key(Key::End);
    h.layout();
    assert!(h.widget.at_end());
    let mut next = rows();
    next.extend(["Evelyn", "Florence", "Betty"].map(|name| ListRowItem::new(name, name)));
    h.widget.set_items(next);
    h.layout();
    assert!(!h.widget.at_end());
    assert!(h.accessibility_tree().find_by_name("Dorothy").is_some());
}
