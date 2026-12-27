//! Stable keyed results and field-owned focus.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};
fn person(key: &str) -> Suggestion {
    Suggestion::new(key, "Ada Lovelace")
        .with_detail(format!("{key}@example.com"))
        .with_icon(IconName::File)
        .with_status("Guest")
}
fn people() -> Vec<SuggestionGroup> {
    vec![
        SuggestionGroup::new(
            "Recent",
            vec![person("first"), person("away").with_disabled(true)],
        ),
        SuggestionGroup::new("Directory", vec![person("last")]),
    ]
}
#[test]
fn preserve_key_while_reordering_and_clear_on_removal() {
    let mut l = SuggestionList::new(vec![]);
    l.set_groups(people());
    assert!(l.handle_key(Key::ArrowDown));
    assert_eq!(l.active_key(), Some("first"));
    assert!(l.handle_key(Key::ArrowDown));
    assert_eq!(l.active_key(), Some("last"));
    l.set_rows(vec![person("last"), person("first")]);
    assert!(l.handle_key(Key::Enter));
    assert_eq!(l.take_choice().as_deref(), Some("last"));
    assert!(l.take_choice().is_none());
    l.set_rows(vec![person("first")]);
    assert_eq!(l.active_key(), None);
    assert!(!l.handle_key(Key::Enter));
    assert!(!l.handle_key(Key::Tab));
}
#[test]
fn navigation_skips_disabled_and_headings() {
    for wrap in [true, false] {
        let mut l = SuggestionList::new(vec![])
            .with_wrap(wrap)
            .with_tab_accept(true);
        l.set_groups(people());
        l.handle_key(Key::End);
        l.handle_key(Key::ArrowDown);
        assert_eq!(l.active_key(), Some(if wrap { "first" } else { "last" }));
        l.handle_key(Key::Home);
        l.handle_key(Key::ArrowUp);
        assert!(l.handle_key(Key::Tab));
        assert_eq!(
            l.take_choice().as_deref(),
            Some(if wrap { "last" } else { "first" })
        );
    }
}
#[test]
fn late_replies_cannot_reopen_old_results() {
    let mut l = SuggestionList::new(vec![]);
    let old = l.begin_query();
    let current = l.begin_query();
    assert!(!l.supply(old, people()));
    assert!(l.supply(current, people()));
    l.dismiss();
    assert!(!l.supply(current, people()));
    assert!(!l.handle_key(Key::Home));
}
#[test]
fn reader_and_touch_choose_one_key_without_taking_focus() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, width) in [(false, 640), (true, 320), (true, 390)] {
            let mut l = SuggestionList::new(vec![]);
            l.set_groups(people());
            let mut h = HeadlessHost::new(l, theme.clone(), width, 440, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            assert_eq!(
                tree.find_by_name("Recent").unwrap().access_role,
                AccessRole::Heading(2)
            );
            let row = tree
                .iter()
                .find(|n| {
                    n.description
                        .as_ref()
                        .is_some_and(|s| s.contains("last@example.com"))
                })
                .unwrap();
            if compact {
                let (pos, button, modifiers) =
                    (row.bounds.center(), MouseButton::Left, Modifiers::default());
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
                    assert!(
                        !h.dispatch_pointer(&e, PointerInfo::new(4, PointerKind::Touch))
                            .request_focus
                    );
                }
            } else {
                h.perform_accessibility_action(row.id, &AccessAction::Press);
            }
            assert_eq!(h.widget.take_choice().as_deref(), Some("last"));
            h.click_on("Ada Lovelace").unwrap();
            assert_eq!(h.widget.take_choice().as_deref(), Some("first"));
        }
    }
}
#[test]
fn reveal_on_long_refresh() {
    let mut l = SuggestionList::new(vec![person("end")]);
    assert!(l.set_active_key("end"));
    let mut rows: Vec<_> = (0..99_999)
        .map(|i| Suggestion::new(i.to_string(), "Other"))
        .collect();
    rows.push(Suggestion::new("end", "É".repeat(300)));
    l.set_rows(rows);
    let mut h = HeadlessHost::new(l, Theme::default_dark(), 320, 116, 2., true);
    assert!(h.layout().children.len() < 6);
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name(&"É".repeat(300)).unwrap().bounds.bottom() <= 116.);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}

#[test]
fn search_marks_each_word_and_shows_a_late_hit_without_changing_the_choice() {
    use rusty_gui::scene::Primitive;
    let detail = format!("{}near Straße and İstanbul", "Earlier notes. ".repeat(20));
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, width) in [(false, 640), (true, 320)] {
            let mut list = SuggestionList::new(vec![]);
            list.set_query("istanbul  STRASSE");
            let token = list.begin_query();
            list.supply(
                token,
                vec![SuggestionGroup::new(
                    "",
                    vec![Suggestion::new("note", "İstanbul Straße İstanbul").with_detail(&detail)],
                )],
            );
            let mut h = HeadlessHost::new(list, theme.clone(), width, 160, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let row = tree.find_by_name("İstanbul Straße İstanbul").unwrap();
            assert_eq!(row.description.as_deref(), Some(detail.as_str()));
            let scene = h.record_scene();
            let mut marks = Vec::new();
            let mut snippet = String::new();
            for cmd in &scene.commands {
                match &cmd.primitive {
                    Primitive::Line(l) => marks.push(l.a.y),
                    Primitive::TextRun(run) if run.text.starts_with('…') => {
                        snippet = run.text.clone()
                    }
                    _ => {}
                }
            }
            assert!(snippet.contains("near Straße and İstanbul"), "{snippet:?}");
            let title = h.layout().children[0].children[0].bounds;
            assert_eq!(marks.iter().filter(|&&y| y < title.bottom()).count(), 3);
            assert_eq!(marks.iter().filter(|&&y| y > title.bottom()).count(), 2);
            h.widget.set_query("");
            let plain = h.record_scene();
            assert!(plain.commands.iter().any(
                |c| matches!(&c.primitive, Primitive::TextRun(t) if t.text.starts_with("Earlier"))
            ));
            assert!(
                !plain
                    .commands
                    .iter()
                    .any(|c| matches!(c.primitive, Primitive::Line(_)))
            );
            h.perform_accessibility_action(row.id, &AccessAction::Press);
            assert_eq!(h.widget.take_choice().as_deref(), Some("note"));
        }
    }
}
