//! The two windows in the first apps guide, driven without a display.
#[allow(dead_code)]
#[path = "../examples/greenhouse.rs"]
mod greenhouse;
#[allow(dead_code)]
#[path = "../examples/preferences.rs"]
mod preferences;

use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[test]
fn changing_appearance_needs_a_name_and_confirmation() -> Result<(), String> {
    for dark in [true, false] {
        for width in [320, 390, 640] {
            let mut host = HeadlessHost::new(
                preferences::page(dark),
                Theme::dark_if(dark),
                width,
                560,
                2.,
                width < 500,
            );
            assert_eq!(host.audit(), []);
            host.click_on("Palette")?;
            host.press_key(Key::ArrowDown);
            host.press_key(Key::Enter);
            host.click_on("Dark mode")?;
            host.click_on("Apply")?;
            assert!(!host.widget.is_dialog_open());
            host.type_text("Ada");
            host.press_key(Key::Enter);
            host.step_tick(250.);
            assert!(host.widget.is_dialog_open());
            assert_eq!(host.audit(), []);
            host.press_key(Key::Escape);
            host.step_tick(250.);
            assert_eq!(host.widget.theme().map(Theme::is_dark), Some(dark));
            host.click_on("Apply")?;
            host.step_tick(250.);
            host.click_on("Confirm")?;
            host.step_tick(250.);
            let applied = host.widget.theme().unwrap();
            assert_eq!(applied.is_dark(), !dark);
            assert!(applied.name.starts_with(rusty_gui::BUILTIN_PRESETS[1].name));
            assert_eq!(host.audit(), []);
        }
    }
    Ok(())
}

#[test]
fn a_live_reading_arrives_and_pause_holds_it() -> Result<(), String> {
    for dark in [true, false] {
        for width in [320, 390, 640] {
            let mut host = HeadlessHost::new(
                greenhouse::page(dark),
                Theme::dark_if(dark),
                width,
                560,
                2.,
                width < 500,
            );
            assert_eq!(host.audit(), []);
            host.click_on("Start")?;
            host.step_tick(1000.);
            assert!(host.accessibility_tree().find_by_name("10001").is_some());
            assert_eq!(host.audit(), []);
            host.click_on("Pause")?;
            host.step_tick(1000.);
            assert!(host.accessibility_tree().find_by_name("10002").is_none());
        }
    }
    Ok(())
}
