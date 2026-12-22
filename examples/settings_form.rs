//! Settings form: labels that name their controls, and menus that stay inside the window.
//!
//! Live window: `cargo run --release --example settings_form`.
//! Audited 2x PNG with the last menu open: `cargo run --example settings_form -- --snapshot
//! out.png [--light] [--compact]`. Add `--closed` for the form alone.

use std::{env, process};

use rusty_gui::AccessAction;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

const LANGUAGES: [&str; 18] = [
    "Čeština",
    "Dansk",
    "Deutsch",
    "English",
    "Español",
    "Français",
    "Hrvatski",
    "Italiano",
    "Magyar",
    "Nederlands",
    "Norsk",
    "Polski",
    "Português",
    "Română",
    "Slovenčina",
    "Suomi",
    "Svenska",
    "Türkçe",
];

fn heading(text: &str) -> Text {
    Text::new(text).weight(FontWeight::Bold).with_font_size(16.)
}

fn form() -> (impl Widget, WidgetId) {
    let mut language = PickList::new(LANGUAGES);
    language.set_selected(3);
    let id = language.id();
    let export = MenuButton::new(
        "Export",
        [
            MenuItem::action("json", "As JSON"),
            MenuItem::action("csv", "As a table"),
        ],
    );
    let column = Column::new()
        .with_gap(16.)
        .push(heading("Profile"))
        .push(
            FormRow::new("Display name", TextBox::new().with_value("Ada Lovelace"))
                .with_description("Shown to the people you share with."),
        )
        .push(
            FormRow::new("Working hours", Slider::new(0., 12., 8.))
                .with_description("Reminders stay quiet outside them."),
        )
        .push(heading("Data"))
        .push(
            FormRow::new("Keep a local copy", Switch::new("").with_checked(true))
                .with_description("Work without a connection. Takes more space on this device."),
        )
        .push(FormRow::new("Everything you made", export))
        .push(FormRow::new("Interface language", language))
        .push(FormRow::new("Send crash reports", Switch::new("")))
        .push(FormRow::new("Search index", Button::new("Rebuild")));
    // Padding inside the scroll area leaves room for focus rings and shadows at its edges.
    let page = Container::new(column).with_padding(Insets::all(24.));
    (Scrollable::new(page), id)
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = has("--compact");
    let (width, height) = if compact { (390, 700) } else { (600, 480) };
    let (form, language) = form();
    let result = if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let Some(path) = args.get(i + 1) else {
            eprintln!("Missing PNG path");
            process::exit(2)
        };
        let mut host = HeadlessHost::new(form, theme, width, height, 2., compact)
            .with_padding(Insets::all(0.));
        host.layout();
        if !has("--closed") {
            host.perform_accessibility_action(language, &AccessAction::Press);
            host.dispatch(&Event::Tick { dt_ms: 1000. });
        }
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("{findings:#?}");
            process::exit(1);
        }
        host.render_to_png(path)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        let mut config = WindowConfig::desktop("Settings", width, height, theme);
        config.compact = compact;
        run_window(config, form)
    };
    if let Err(e) = result {
        eprintln!("{e}");
        process::exit(1);
    }
}
