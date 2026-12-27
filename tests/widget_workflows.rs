//! Input that crosses widget boundaries, or arrives while the displayed data changes.
use rusty_gui::{platform::headless::HeadlessHost, *};

fn cases(mut run: impl FnMut(Theme, bool)) {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            run(theme.clone(), compact);
        }
    }
}

#[test]
fn showing_one_saved_secret_does_not_reveal_its_replacement() {
    cases(|theme, compact| {
        let mut h = HeadlessHost::new(SecureInput::new("Key"), theme, 320, 96, 2., compact);
        h.widget.set_value("first");
        h.click_on("Show Key").unwrap();
        assert!(h.widget.is_revealed());
        h.widget.set_value("second");
        assert!(!h.widget.is_revealed());
        assert_eq!(h.widget.value(), "second");
        assert!(h.audit().is_empty());
    });
}

#[test]
fn pressing_the_open_menu_trigger_by_name_never_runs_a_command() {
    cases(|theme, compact| {
        let menu = shared(MenuButton::new(
            "Actions",
            [MenuItem::action("drop", "Remove")],
        ));
        let mut h = HeadlessHost::new(
            Column::new().push(menu.clone()),
            theme,
            320,
            260,
            2.,
            compact,
        );
        let trigger = menu.borrow().id();
        h.layout();
        h.perform_accessibility_action(trigger, &AccessAction::Press);
        assert!(menu.borrow().is_open());
        assert!(h.audit().is_empty());
        h.perform_accessibility_action(trigger, &AccessAction::Press);
        assert_eq!(menu.borrow_mut().take_activated(), None);
        assert!(!menu.borrow().is_open());
    });
}

#[test]
fn pressing_the_open_popover_trigger_by_name_leaves_its_contents_alone() {
    cases(|theme, compact| {
        let popup = shared(Popover::new(Button::new("Options"), Button::new("Remove")));
        let mut h = HeadlessHost::new(
            Column::new().push(popup.clone()),
            theme,
            320,
            260,
            2.,
            compact,
        );
        let trigger = popup.borrow().id();
        h.layout();
        h.perform_accessibility_action(trigger, &AccessAction::Press);
        assert!(popup.borrow().is_open());
        assert!(h.audit().is_empty());
        h.perform_accessibility_action(trigger, &AccessAction::Press);
        assert!(!popup.borrow_mut().content.was_clicked());
        assert!(!popup.borrow().is_open());
    });
}

#[test]
fn leaving_or_cancelling_a_composition_never_replays_it_on_the_next_click() {
    for (key, expected) in [(Key::Tab, "かな"), (Key::Escape, "")] {
        let first = shared(TextBox::new().with_label("First"));
        let next = shared(TextEditor::new().with_label("Next"));
        let form = Column::new().push(first.clone()).push(next.clone());
        let mut h = HeadlessHost::new(form, Theme::default_dark(), 320, 400, 2., false);
        h.click_on("First").unwrap();
        h.dispatch(&Event::Ime(ImeEvent::Start));
        h.dispatch(&Event::Ime(ImeEvent::Preedit {
            text: "かな".into(),
            selection: None,
            replacement: None,
        }));
        h.press_key(key);
        h.click_on("Next").unwrap();
        h.type_text("好");
        assert_eq!(first.borrow().value(), expected);
        assert_eq!(next.borrow().value(), "好");
    }
}

#[test]
fn refreshing_a_folder_cannot_redirect_a_press_to_another_file() {
    cases(|theme, compact| {
        let folder = FileNode::folder("Reports", vec![FileNode::file("May")]).with_expanded(true);
        let tree = FileTree::new(vec![folder]).with_explorer_style(true);
        let mut h = HeadlessHost::new(tree, theme, 320, 340, 2., compact);
        h.click_on("May").unwrap();
        assert_eq!(h.widget.take_opened().as_deref(), Some("Reports/May"));
        let pos = h.widget.row_bounds(1, &h.context()).center();
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        h.dispatch(&Event::PointerDown {
            button,
            pos,
            modifiers,
        });
        h.widget.set_children(
            "Reports",
            vec![FileNode::file("April"), FileNode::file("May")],
        );
        assert!(h.audit().is_empty());
        h.dispatch(&Event::PointerUp {
            button,
            pos,
            modifiers,
        });
        assert_eq!(h.widget.take_opened(), None);
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_opened().as_deref(), Some("Reports/May"));
    });
}

#[test]
fn a_range_preset_cannot_select_a_day_outside_the_limits() {
    cases(|theme, compact| {
        let day = |d| SimpleDate::new(2026, 5, d).unwrap();
        let picker = DateRangePicker::new()
            .with_today(day(14))
            .with_limits(Some(day(10)), Some(day(20)))
            .with_presets([
                ("Last week", DateRange::new(day(8), day(14))),
                ("Next week", DateRange::new(day(15), day(21))),
                ("Today", DateRange::new(day(14), day(14))),
            ]);
        let mut h = HeadlessHost::new(picker, theme, 390, 600, 2., compact);
        h.click_on("Last week").unwrap();
        let tree = h.accessibility_tree();
        let preset = tree.find_by_name("Next week").unwrap();
        h.perform_accessibility_action(preset.id, &AccessAction::Press);
        assert_eq!(h.widget.range(), None);
        assert!(preset.states.disabled);
        h.click_on("Today").unwrap();
        assert_eq!(h.widget.range(), Some(DateRange::new(day(14), day(14))));
        assert!(h.audit().is_empty());
    });
}

#[test]
fn backspace_in_a_masked_field_erases_one_whole_character() {
    let mut h = HeadlessHost::new(
        SecureInput::new("Key"),
        Theme::default_dark(),
        320,
        96,
        2.,
        false,
    );
    h.focused = Some(h.widget.id());
    h.type_text("Ae\u{301}👩‍💻");
    h.press_key(Key::Backspace);
    assert_eq!(h.widget.value(), "Ae\u{301}");
    h.press_key(Key::Backspace);
    assert_eq!(h.widget.value(), "A");
}

#[test]
fn shift_page_keys_move_by_year_and_keep_the_day_when_possible() {
    let mut h = HeadlessHost::new(
        DatePicker::new(),
        Theme::default_light(),
        390,
        520,
        2.,
        false,
    );
    h.widget.set_date(SimpleDate::new(2024, 2, 29).unwrap());
    h.click_on("Show calendar").unwrap();
    for (key, year) in [(Key::PageDown, 2025), (Key::PageUp, 2024)] {
        h.dispatch(&Event::KeyDown {
            key,
            modifiers: Modifiers {
                shift: true,
                ..Default::default()
            },
            keypad: false,
        });
        assert_eq!(h.widget.cursor(), SimpleDate::new(year, 2, 28).unwrap());
    }
    h.press_key(Key::Enter);
    assert_eq!(h.widget.date(), SimpleDate::new(2024, 2, 28));
}

#[test]
fn every_day_stays_readable_at_double_text_size_on_a_phone() {
    for width in [320, 390] {
        let theme = Theme::default_dark().with_text_scale(2.);
        let mut h = HeadlessHost::new(DatePicker::new(), theme, width, 720, 2., true);
        h.widget.set_date(SimpleDate::new(2025, 2, 1).unwrap());
        h.click_on("Show calendar").unwrap();
        let range = DateRangePicker::new().with_today(SimpleDate::new(2025, 2, 1).unwrap());
        let mut range = HeadlessHost::new(range, h.theme.clone(), width, 720, 2., true)
            .with_padding(Insets::all(h.theme.spacing.s3));
        for calendar in [h.record_scene(), range.record_scene()] {
            let labels: Vec<_> = calendar
                .commands
                .iter()
                .filter_map(|command| match &command.primitive {
                    scene::Primitive::TextRun(run) => Some(run.text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(!labels.iter().any(|text| text.contains('…')), "{labels:?}");
            for day in 1..=28 {
                assert!(
                    labels.contains(&day.to_string().as_str()),
                    "missing day {day} at width {width}"
                );
            }
        }
        assert!(range.audit().is_empty());
        assert!(h.audit().is_empty());
    }
}
