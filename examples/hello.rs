//! The shortest useful application: a few controls, and what happens when a person uses them.
//!
//! Open the window:
//!   cargo run --example hello
//!
//! Or save a checked picture of it at twice the size, which works without a display:
//!   cargo run --example hello -- --snapshot .private/evidence/hello-dark.png
//!   cargo run --example hello -- --snapshot .private/evidence/hello-light.png --light

use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

/// The whole window. `shared` keeps a hold on a control that the page takes in.
pub(crate) fn hello(dark: bool) -> WindowRoot<Column> {
    let name = shared(TextBox::new().with_placeholder("Ada Lovelace"));
    let lights = shared(Switch::new("").with_checked(dark));
    let greet = shared(Button::new("Say hello").with_variant(ButtonVariant::Primary));
    let status = shared(Text::new("Type your name and press Enter."));

    let title = Text::new("Hello, rusty-gui").with_scale(1.5);
    let page = Column::new()
        .push(title.weight(FontWeight::SemiBold))
        .push(FormRow::new("Your name", name.clone()))
        .push(FormRow::new("Dark", lights.clone()))
        .push(greet.clone())
        .push(status.clone());

    // Runs after every event: ask the controls what happened, and change what should change.
    WindowRoot::new(page)
        .with_theme(theme(dark))
        .on_event(move |screen, _| {
            if greet.borrow_mut().was_clicked() | name.borrow_mut().was_submitted() {
                let words = match name.borrow().value().trim() {
                    "" => "Please type a name first.".into(),
                    name => format!("Hello, {name}!"),
                };
                status.borrow_mut().set_text(words);
            }
            let dark = lights.borrow().is_checked();
            if screen.theme().map(|theme| theme.mode == ThemeMode::Dark) != Some(dark) {
                screen.set_theme(theme(dark));
            }
        })
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let dark = !args.iter().any(|arg| arg == "--light");
    let Some(at) = args.iter().position(|arg| arg == "--snapshot") else {
        let config = WindowConfig::desktop("Hello", 600, 320, theme(dark));
        return run_window(config, hello(dark));
    };
    let file = args.get(at + 1).ok_or("--snapshot needs a file name")?;
    let mut host = HeadlessHost::new(hello(dark), theme(dark), 600, 320, 2.0, false);
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    let saved = host.render_to_png(file);
    saved.map(|_| ()).map_err(|e| e.to_string())
}
