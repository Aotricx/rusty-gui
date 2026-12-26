// Uses the app as a person does, without a window.
use my_app::app;
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
use std::{cell::RefCell, rc::Rc};

#[test]
fn a_task_can_be_added_and_removed() {
    let saved = Rc::new(RefCell::new(String::new()));
    let last = saved.clone();
    let app = app(true, vec!["Bake bread".into()], move |name, text| {
        *last.borrow_mut() = format!("{name}: {text}");
        Ok(())
    });
    let mut host = HeadlessHost::new(app, Theme::default_dark(), 640, 560, 1.0, false);

    host.click_on("New task").unwrap();
    host.type_text("Call Ada");
    host.press_key(Key::Enter);
    assert_eq!(*saved.borrow(), "tasks: Bake bread\nCall Ada");

    host.click_on("Bake bread").unwrap();
    host.click_on("Remove").unwrap();
    host.click_on("Remove it").unwrap();
    assert_eq!(*saved.borrow(), "tasks: Call Ada");
}

/// Nothing overlaps or is cut off, targets are large enough and text can be read.
#[test]
fn it_is_sound_on_a_desktop_and_on_a_phone() {
    for dark in [true, false] {
        for width in [640, 390] {
            let app = app(dark, vec!["Bake bread".into()], |_, _| Ok(()));
            let mut host = HeadlessHost::new(app, Theme::default_dark(), width, 700, 2.0, false);
            assert_eq!(host.audit(), []);
            // host.render_to_png("app.png") shows what it looks like.
        }
    }
}
