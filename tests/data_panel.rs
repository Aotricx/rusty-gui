//! Only the host decides what an event means.
use rusty_gui::{ipc::JsonValue, platform::headless::HeadlessHost, *};

#[test]
fn a_bad_part_does_not_suppress_its_neighbours_or_issue_a_command() {
    let theme = Theme::default_light();
    let source = r#"[
        {"type":"text","label":"é →　\ufeff\u202e"},
        {"type":"input","id":"name","label":"Name","hint":"Ask \u202egpj.exe"},
        {"type":"picture","key":"https://example.com","label":"Unavailable"},
        {"type":"open","url":"https://example.com"},
        {"type":"svg","label":"Damaged","source":"?"},
        {"type":"button","id":"keep","label":"Keep"},
        {"type":"button","id":"keep","label":"Other"}
    ]"#;
    let (mut panel, view) =
        DataPanel::read(source, &theme, &Default::default(), &Default::default());
    assert_eq!(panel.skipped(), 4);
    let mut host = HeadlessHost::new(view, theme, 390, 640, 2., true);
    host.layout();
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("<U+202E>"))
    );
    let mut words = vec![];
    fn all(node: &LayoutNode, words: &mut Vec<String>) {
        words.push(node.label.to_string());
        node.children.iter().for_each(|n| all(n, words));
    }
    all(&host.layout(), &mut words);
    assert!(words.iter().any(|w| w.contains("Ask <U+202E>gpj.exe")));
    assert!(!words.iter().any(|w| w.contains('\u{202e}')));
    assert!(host.accessibility_tree().find_by_name("Other").is_none());
    assert_eq!(panel.take_action(), None);
    host.click_on("Keep").unwrap();
    assert_eq!(panel.take_action().as_deref(), Some("keep"));
    assert_eq!(panel.take_action(), None);
}

#[test]
fn outside_descriptions_have_a_finite_work_budget() {
    for source in [
        "[".repeat(1 << 20),
        "[]".into(),
        format!(
            "{}{}",
            r#"[{"type":"column","children":"#.repeat(20),
            "[]".to_owned() + &"}]".repeat(20)
        ),
    ] {
        let (panel, _) = DataPanel::read(
            &source,
            &Theme::default_dark(),
            &Default::default(),
            &Default::default(),
        );
        assert!(panel.skipped() > 0);
    }
}

#[test]
fn fields_are_keyboard_operable_and_fit_phones() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for density in [Density::Compact, Density::Comfortable] {
            for (compact, w) in [(true, 320), (true, 390), (false, 800)] {
                let theme = ThemeSelection {
                    mode,
                    density,
                    ..Default::default()
                }
                .build_theme();
                let (mut panel, view) = DataPanel::read(
                    r#"[
                    {"type":"grid","children":[{"type":"input","label":"Room","id":"room"},{"type":"switch","label":"Light","id":"light"}]},
                    {"type":"button","label":"Apply","id":"apply"}
                ]"#,
                    &theme,
                    &Default::default(),
                    &Default::default(),
                );
                let mut host = HeadlessHost::new(view, theme, w, 640, 2., compact);
                host.layout();
                host.click_on("Room").unwrap();
                host.type_text("East");
                host.press_key(Key::Tab);
                host.press_key(Key::Character(' '));
                host.press_key(Key::Tab);
                host.press_key(Key::Enter);
                assert_eq!(panel.take_action().as_deref(), Some("apply"));
                let values = panel.values();
                assert_eq!(values["room"].as_str(), Some("East"));
                assert_eq!(values["light"], JsonValue::Bool(true));
                panel.set_error("room", "That room is full.");
                host.layout();
                assert!(
                    host.accessibility_tree()
                        .find_by_name("That room is full.")
                        .is_some()
                );
                assert!(host.audit().is_empty(), "{:?}", host.audit());
            }
        }
    }
}

#[test]
fn panel_readings_are_labelled_and_a_broken_table_is_left_out() {
    let source = r#"[
        {"type":"badge","label":"Arrived","tone":"success"},
        {"type":"badge","label":"Delayed","tone":"warning"},
        {"type":"badge","label":"Closed","tone":"danger"},
        {"type":"badge","label":"Scheduled","tone":"info"},
        {"type":"progress","label":"Arrivals","value":0.25},
        {"type":"table","label":"Traffic","columns":["Route","Boats"],"rows":[["North\u202e","2"]]},
        {"type":"table","label":"Bad","columns":["Route"],"rows":[["North","extra"]]},
        {"type":"progress","label":"Wrong","value":-1},
        {"type":"code","label":"Route data","language":"json","source":"{\"route\":\"north\"}"}
    ]"#;
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(true, 320), (false, 800)] {
            let (panel, view) =
                DataPanel::read(source, &theme, &Default::default(), &Default::default());
            assert_eq!(panel.skipped(), 2);
            let mut host = HeadlessHost::new(view, theme.clone(), width, 900, 2., compact);
            host.layout();
            let tree = host.accessibility_tree();
            for label in ["Arrivals", "Traffic", "Copy"] {
                assert!(tree.find_by_name(label).is_some(), "{label}");
            }
            assert!(tree.iter().any(|n| n.label.contains("North<U+202E>")));
            assert!(host.audit().is_empty(), "{:?}", host.audit());
        }
    }
}

#[test]
fn panel_buttons_and_addresses_have_separate_events() {
    let theme = Theme::default_light();
    let (mut panel, view) = DataPanel::read(
        r#"[
        {"type":"button","id":"save","label":"Save","style":"main"},
        {"type":"button","id":"later","label":"Later","style":"plain"},
        {"type":"button","id":"erase","label":"Erase","style":"danger","disabled":true},
        {"type":"button","id":"bad","label":"Bad","disabled":"false"},
        {"type":"link","id":"help","label":"Read more","url":"https://example.com/harbour/guide?location=east"},
        {"type":"link","id":"local","label":"Local","url":"file:///folder"},
        {"type":"link","id":"hidden","label":"Hidden","url":"https://example.com/\u202e"}
    ]"#,
        &theme,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(panel.skipped(), 3);
    let mut host = HeadlessHost::new(view, theme, 320, 620, 2., true);
    host.layout();
    host.click_on("Save").unwrap();
    assert_eq!(panel.take_action().as_deref(), Some("save"));
    let _ = host.click_on("Erase");
    assert_eq!(panel.take_action(), None);
    assert_eq!(panel.take_link(), None);
    let url = "https://example.com/harbour/guide?location=east";
    assert!(host.accessibility_tree().find_by_name(url).is_some());
    host.click_on("Read more").unwrap();
    assert_eq!(panel.take_action(), None);
    assert_eq!(panel.take_link().as_deref(), Some(url));
    assert_eq!(panel.take_link(), None);
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn panel_edits_follow_the_same_field_across_a_refresh() {
    let theme = Theme::default_dark();
    let (mut panel, view) = DataPanel::read(
        r#"[
        {"type":"input","label":"Title","id":"title"},
        {"type":"multiline","label":"Notes","id":"body"},
        {"type":"button","label":"Send","id":"send"}
    ]"#,
        &theme,
        &Default::default(),
        &Default::default(),
    );
    let mut host = HeadlessHost::new(view, theme.clone(), 340, 720, 2., true);
    host.layout();
    host.click_on("Title").unwrap();
    host.type_text("Morning");
    host.click_on("Notes").unwrap();
    let top = |host: &mut HeadlessHost<Column>| {
        host.accessibility_tree()
            .find_by_name("Send")
            .unwrap()
            .bounds
            .y
    };
    let start = top(&mut host);
    for word in ["One", "Two", "Three", "Four"] {
        host.type_text(word);
        host.press_key(Key::Enter);
    }
    assert!(top(&mut host) > start);
    let view = panel.reread(
        r#"[
        {"type":"multiline","label":"Message","id":"body","value":"Updated"},
        {"type":"input","label":"Subject","id":"title"},
        {"type":"input","label":"Another","id":"other"}
    ]"#,
        &theme,
        &Default::default(),
        &Default::default(),
    );
    let mut host = HeadlessHost::new(view, theme.clone(), 340, 720, 2., true);
    host.layout();
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    let values = panel.values();
    assert_eq!(values["body"].as_str(), Some("One\nTwo\nThree\nFour\n"));
    assert_eq!(values["title"].as_str(), Some("Morning"));
    assert_eq!(values["other"].as_str(), Some(""));
    let _ = panel.reread(
        r#"[{"type":"number","label":"Count","id":"title","value":"2"}]"#,
        &theme,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(panel.values()["title"].as_str(), Some("2"));
}

#[test]
fn panel_pictures_stay_local_and_can_be_enlarged() {
    use std::{collections::BTreeMap, sync::Arc};
    let source = r#"[
        {"type":"picture","key":"map","label":"Bay map","caption":"Eastern shore\u202e"},
        {"type":"picture","key":"missing","label":"Unapproved"}
    ]"#;
    let mut panel = DataPanel::default();
    let theme = Theme::default_dark();
    for (state, expected) in [
        (ImageState::Loading, "Loading picture…"),
        (ImageState::Unavailable, "Picture unavailable"),
    ] {
        let view = panel.reread_with_states(
            source,
            &theme,
            &BTreeMap::from([("map".into(), state)]),
            &Default::default(),
        );
        assert_eq!(panel.skipped(), 1);
        let mut host = HeadlessHost::new(view, theme.clone(), 320, 680, 2., true);
        host.layout();
        let tree = host.accessibility_tree();
        assert!(tree.find_by_name(expected).is_some());
        assert!(tree.find_by_name("Unapproved").is_none());
        assert!(tree.find_by_name("Eastern shore<U+202E>").is_some());
        assert!(host.audit().is_empty());
    }
    let pixels = Arc::new(scene::ImageData::new(800, 600, vec![255; 800 * 600 * 4]).unwrap());
    let view = panel.reread(
        source,
        &theme,
        &BTreeMap::from([("map".into(), pixels)]),
        &Default::default(),
    );
    let mut host = HeadlessHost::new(view, theme, 320, 680, 2., true);
    host.layout();
    host.click_on("Bay map").unwrap();
    let mode = |h: &mut HeadlessHost<Column>| {
        h.accessibility_tree()
            .find_by_name("Bay map")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .display()
            .to_string()
    };
    assert_eq!(mode(&mut host), "Actual pixels");
    host.press_key(Key::Enter);
    assert_eq!(mode(&mut host), "Fit");
    assert_eq!(panel.take_action(), None);
}

#[test]
fn panel_secrets_require_an_explicit_host_read_even_while_revealed() {
    let source = r#"[{"type":"secret","id":"key","label":"Access key"}]"#;
    let theme = Theme::default_light();
    let (mut panel, view) =
        DataPanel::read(source, &theme, &Default::default(), &Default::default());
    assert_eq!(panel.skipped(), 0);
    let mut host = HeadlessHost::new(view, theme.clone(), 320, 420, 2., true);
    host.layout();
    host.click_on("Access key").unwrap();
    host.type_text("example-entry");
    host.click_on("Show Access key").unwrap();
    let tree = host.accessibility_tree();
    assert!(tree.find_by_name("Hide Access key").is_some());
    assert!(!tree.iter().any(|n| {
        n.label.contains("example-entry")
            || n.value
                .as_ref()
                .is_some_and(|v| v.display().contains("example-entry"))
    }));
    assert!(panel.values().is_empty());
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    let view = panel.reread(source, &theme, &Default::default(), &Default::default());
    let mut host = HeadlessHost::new(view, theme.clone(), 320, 420, 2., true);
    host.layout();
    assert!(
        host.accessibility_tree()
            .find_by_name("Show Access key")
            .is_some()
    );
    assert!(panel.consume_secret("key", |s| assert!(s == "example-entry")));
    assert!(!panel.consume_secret("key", |_| panic!("already consumed")));
    host.click_on("Access key").unwrap();
    host.type_text("temporary");
    let _ = panel.reread(
        r#"[{"type":"input","id":"key","label":"Name"}]"#,
        &theme,
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(panel.values()["key"].as_str(), Some(""));
}
