//! A small app for a phone: chats, a film, pictures and settings. It shows how the parts for a finger
//! go together, and it is what an iPhone, an Android phone and a tablet get from `mobile/`.
//!
//! In a window of the size of a phone:
//!   cargo run --release --example phone
//!
//! As a picture:
//!   cargo run --example phone -- --page chat --snapshot .private/evidence/phone-dark.png [--light]
#[path = "phone/app.rs"]
mod app;
#[path = "phone/chats.rs"]
mod chats;
#[path = "phone/parts.rs"]
mod parts;
#[path = "phone/places.rs"]
mod places;
#[path = "media_player/sample.rs"]
mod sample;
#[path = "gallery/sound.rs"]
#[allow(dead_code)]
mod sound;

use app::PhoneApp;
use rusty_gui::{platform::headless::HeadlessHost, prelude::*, theme::ThemeMode};

#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
rusty_gui::export_portable!(PhoneApp, create);
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
fn create(
    dark: bool,
    _reduced: bool,
    route: &str,
) -> rusty_gui::platform::portable::PortableHost<PhoneApp> {
    let mut app = PhoneApp::new(true);
    app.visit(route);
    rusty_gui::platform::portable::PortableHost::new(app, theme(mode(dark), 1.))
        .edge_to_edge()
        .on_save(PhoneApp::save, PhoneApp::restore)
        .on_appearance(|_, now| theme(mode(now.dark), now.text_scale))
}

#[allow(dead_code)]
fn mode(dark: bool) -> ThemeMode {
    if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}
fn theme(mode: ThemeMode, text: f32) -> Theme {
    let theme = match mode {
        ThemeMode::Dark => Theme::default_dark(),
        ThemeMode::Light => Theme::default_light(),
    };
    theme.with_text_scale(text)
}

#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut page, mut look, mut path) = (String::new(), ThemeMode::Dark, None);
    let (mut size, mut text) = ((390, 844), 1.);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => look = ThemeMode::Light,
            "--tablet" => size = (1100, 820),
            "--large-text" => text = 1.5,
            "--page" => page = args.next().ok_or("Missing page")?,
            "--snapshot" => path = Some(args.next().ok_or("Missing PNG path")?),
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    let theme = theme(look, text);
    let mut app = PhoneApp::new(path.is_none());
    app.visit(&page);
    let Some(path) = path else {
        let window = WindowConfig::desktop("Pocket", size.0, size.1, theme);
        return Ok(run_window(window, app)?);
    };
    let mut host =
        HeadlessHost::new(app, theme, size.0, size.1, 2., true).with_padding(Insets::all(0.));
    for _ in 0..60 {
        host.dispatch(&Event::Tick { dt_ms: 16. });
    }
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    host.render_to_png(path)?;
    Ok(())
}
