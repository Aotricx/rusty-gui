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
