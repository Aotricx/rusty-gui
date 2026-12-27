//! Live catalogs with duplicate identifiers and provider-specific commands.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn team() -> ModelGroup {
    ModelGroup::new(
        "team",
        "Team",
        vec![ModelOption::new("mini", "Swift", "Team")],
    )
    .with_note("mini", "Fast replies")
}
fn local() -> ModelGroup {
    ModelGroup::new(
        "local",
        "On device",
        vec![ModelOption::new("mini", "Swift", "On device")],
    )
    .with_custom("Enter model ID")
}
fn host(groups: Vec<ModelGroup>, theme: Theme, compact: bool) -> HeadlessHost<ModelSelector> {
    let mut selector = ModelSelector::new(vec![]);
    selector.set_groups(groups);
    let mut h = HeadlessHost::new(
        selector,
        theme,
        if compact { 320 } else { 640 },
        480,
        2.,
        compact,
    )
    .with_padding(Insets {
        left: 16.,
        right: 16.,
        bottom: 16.,
        top: 414.,
    });
    h.click_on("Model").unwrap();
    h
}
#[test]
fn late_provider_obeys_all_search_words_and_keeps_duplicate_ids_distinct() {
    let mut h = host(vec![team()], Theme::default_light(), false);
    h.type_text("mini SWI device");
    assert!(h.widget.visible_models().is_empty());
    h.widget.set_groups(vec![team(), local()]);
    h.layout();
    assert_eq!(h.widget.query(), "mini SWI device");
    assert_eq!(h.widget.visible_models(), vec!["Swift"]);
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_choice(),
        Some(ModelChoice::Pick {
            provider: "local".into(),
            id: "mini".into()
        })
    );
    assert!(h.widget.select_route("team", "mini"));
    h.click_on("Model").unwrap();
    h.type_text("FAST team mi");
    assert_eq!(h.widget.visible_models(), vec!["Swift"]);
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_choice(),
        Some(ModelChoice::Pick {
            provider: "team".into(),
            id: "mini".into()
        })
    );
    assert!(!h.widget.take_changed());
}
#[test]
fn reselect_and_custom_are_explicit_and_manual_id_survives_refresh() {
    let mut h = host(vec![team(), local()], Theme::default_dark(), false);
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_choice(),
        Some(ModelChoice::Pick {
            provider: "team".into(),
            id: "mini".into()
        })
    );
    assert!(!h.widget.take_changed());
    h.click_on("Model").unwrap();
    h.click_on("Enter model ID").unwrap();
    assert_eq!(
        h.widget.take_choice(),
        Some(ModelChoice::Custom {
            provider: "local".into()
        })
    );
    let group = || {
        ModelGroup::new(
            "local",
            "On device",
            vec![ModelOption::new("mine", "Personal", "On device")],
        )
    };
    h.widget.set_groups(vec![team(), group()]);
    assert!(h.widget.select_route("local", "mine"));
    h.widget.set_groups(vec![group(), team()]);
    assert_eq!(h.widget.selected().unwrap().id, "mine");
}
#[test]
fn headings_status_and_actions_fit_above_trigger() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut h = host(
                vec![
                    ModelGroup::new("a", "Cloud", vec![]).with_loading(true),
                    ModelGroup::new("b", "Lab", vec![]),
                    local(),
                ],
                theme.clone(),
                compact,
            );
            let popup = h.widget.overlay_bounds().unwrap();
            assert!(popup.bottom() <= 414.);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            assert!(tree.iter().any(|n| n.label.contains("Loading")));
            assert!(tree.iter().any(|n| n.label.contains("No models")));
            let item = tree.find_by_name("Swift").unwrap();
            if compact {
                let (pos, button, modifiers) = (
                    item.bounds.center(),
                    MouseButton::Left,
                    Modifiers::default(),
                );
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
            } else {
                h.perform_accessibility_action(item.id, &AccessAction::Press);
            }
            assert_eq!(
                h.widget.take_choice(),
                Some(ModelChoice::Pick {
                    provider: "local".into(),
                    id: "mini".into()
                })
            );
        }
    }
}
#[test]
fn end_reveals_a_long_name_in_a_large_catalog() {
    let rows = (0..100_000)
        .map(|i| {
            ModelOption::new(
                &i.to_string(),
                if i == 99_999 {
                    "The final option with a very long descriptive name at the end of the list"
                } else {
                    "Other"
                },
                "Lab",
            )
        })
        .collect();
    let mut h = host(
        vec![ModelGroup::new("lab", "Lab", rows)],
        Theme::default_light(),
        true,
    );
    h.press_key(Key::End);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    assert!(
        h.accessibility_tree()
            .iter()
            .any(|n| n.label.starts_with("The final"))
    );
    h.press_key(Key::Enter);
    assert_eq!(h.widget.selected().unwrap().id, "99999");
}

#[test]
fn short_popup_flips_and_a_refresh_cancels_an_in_progress_press() {
    let mut selector = ModelSelector::new(vec![]);
    selector.set_groups(vec![team(), local()]);
    let mut h = HeadlessHost::new(selector, Theme::default_dark(), 320, 248, 2., true)
        .with_padding(Insets {
            top: 196.,
            bottom: 8.,
            left: 16.,
            right: 16.,
        });
    h.click_on("Model").unwrap();
    let popup = h.widget.overlay_bounds().unwrap();
    assert!(popup.bottom() <= 196. && popup.y >= 0., "{popup:?}");
    let pos = h
        .accessibility_tree()
        .find_by_name("Swift")
        .unwrap()
        .bounds
        .center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.widget.set_groups(vec![local(), team()]);
    h.layout();
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.take_choice(), None);
    h.press_key(Key::End);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.take_choice(),
        Some(ModelChoice::Pick {
            provider: "team".into(),
            id: "mini".into()
        })
    );
}
