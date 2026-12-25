//! A small app for a phone: chats, a film, pictures and settings. It shows how the parts for a finger
//! go together, and `mobile/` makes it an app
//! for iPhone and Android with `RUSTY_GUI_APP=phone` (see `portable_phone.rs`).
//!
//! In a window of the size of a phone:
//!   cargo run --release --example phone
//!
//! As a picture:
//!   cargo run --example phone -- --page chat --snapshot .private/evidence/phone-dark.png [--light]
#[path = "phone/app.rs"]
pub(crate) mod app;
#[path = "phone/chats.rs"]
mod chats;
#[path = "phone/icon.rs"]
#[allow(dead_code)]
mod icon;
#[path = "phone/parts.rs"]
mod parts;
#[path = "phone/places.rs"]
mod places;
#[path = "media_player/sample.rs"]
mod sample;
#[path = "phone/shell.rs"]
mod shell;
#[path = "gallery/sound.rs"]
#[allow(dead_code)]
mod sound;

use app::PhoneApp;
use rusty_gui::{platform::headless::HeadlessHost, prelude::*, theme::ThemeMode};

pub(crate) fn theme(mode: ThemeMode, text: f32) -> Theme {
    let theme = match mode {
        ThemeMode::Dark => Theme::default_dark(),
        ThemeMode::Light => Theme::default_light(),
    };
    theme.with_text_scale(text)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut page, mut look, mut path) = (String::new(), ThemeMode::Dark, None);
    let (mut size, mut text, mut icon) = ((390, 844), 1., None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => look = ThemeMode::Light,
            "--tablet" => size = (1100, 820),
            "--landscape" => size = (844, 390),
            "--large-text" => text = 1.5,
            "--icon" => icon = Some(args.next().ok_or("Missing name")? == "gallery"),
            "--page" => page = args.next().ok_or("Missing page")?,
            "--snapshot" => path = Some(args.next().ok_or("Missing PNG path")?),
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    let theme = theme(look, text);
    if let (Some(gallery), Some(path)) = (icon, &path) {
        for (end, side, part) in [("", 1024, 0.58), ("-android", 432, 0.38)] {
            let icon = icon::Icon::new(gallery, part);
            let mut host = HeadlessHost::new(icon, theme.clone(), side, side, 1., false)
                .with_padding(Insets::all(0.));
            host.render_to_png(path.replace(".png", &format!("{end}.png")))?;
        }
        return Ok(());
    }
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
