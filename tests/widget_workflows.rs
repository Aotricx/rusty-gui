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
