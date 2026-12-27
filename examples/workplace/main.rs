//! A whole workplace app made of the widgets of this library: chat, mail, a calendar, notes, files,
//! an assistant, search and settings. Everything lives in memory, and all people are made up.
//!
//! `cargo run --release --example workplace` opens it. `--snapshot mail out.png` draws one screen
//! without a window, `--light` in the light theme, `--compact` as on a phone, and
//! `--snapshot all folder` draws all of them, `--snapshot mail,files folder` those two.
#[path = "app.rs"]
mod app;
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn draw(screen: &str, light: bool, compact: bool, path: &str) -> Result<(), String> {
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = if compact { (390, 844) } else { (1320, 860) };
    let mut app = app::open(screen);
    app.root.set_theme(theme.clone());
    let mut host = HeadlessHost::new(app.root, theme, w, h, 2., compact).with_padding(Insets::ZERO);
    app::arrive(&mut host, screen);
    app::wait(&mut host, &app.busy);
    let findings = host.audit();
    if !findings.is_empty() {
        eprintln!("{screen}: {findings:#?}");
    }
    host.render_to_png(path)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let (light, compact) = (has("--light"), has("--compact"));
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let (Some(screen), Some(path)) = (args.get(i + 1), args.get(i + 2)) else {
            return Err("--snapshot needs a screen and a path".into());
        };
        if screen != "all" && !screen.contains(',') {
            return draw(screen, light, compact, path);
        }
        let kinds = [
            ("wide-dark", false, false),
            ("wide-light", false, true),
            ("phone-dark", true, false),
            ("phone-light", true, true),
        ];
        return std::thread::scope(|scope| {
            let all = kinds.map(|(kind, compact, light)| {
                scope.spawn(move || {
                    let asked =
                        |name: &str| screen == "all" || screen.split(',').any(|s| s == name);
                    let mut screens = app::SCREENS.iter().filter(|(name, _)| asked(name));
                    screens.try_for_each(|(screen, _)| {
                        draw(
                            screen,
                            light,
                            compact,
                            &format!("{path}/{screen}-{kind}.png"),
                        )
                    })
                })
            });
            all.into_iter().try_for_each(|kind| {
                kind.join()
                    .unwrap_or_else(|_| Err("a picture failed".into()))
            })
        });
    }
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let handle = rusty_gui::platform::WindowHandle::new();
    let mut root = app::live(handle.waker());
    root.set_theme(theme.clone());
    let mut config = WindowConfig::desktop("Workplace", 1320, 860, theme).with_handle(handle);
    config.compact = compact;
    run_window(config, root)
}
