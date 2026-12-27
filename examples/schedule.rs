//! Run with --snapshot FILE, --light or --compact. Use --tour for all four combinations.
#[path = "gallery/schedule.rs"]
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
fn show(
    view: &str,
    light: bool,
    compact: bool,
    path: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = if compact { (390, 740) } else { (1120, 880) };
    let (w, h) = if view == "time" {
        (if compact { 320 } else { 420 }, 330)
    } else {
        (w, h)
    };
    let (w, h) = if view == "guests" {
        if compact { (390, 440) } else { (690, 260) }
    } else {
        (w, h)
    };
    let widget: Box<dyn Widget> = match view {
        "guests" => Box::new(schedule::guests()),
        "time" => Box::new(schedule::time()),
        "week" | "drag" => Box::new(schedule::grid()),
        _ => Box::new(schedule::month()),
    };
    if let Some(file) = path {
        let mut host =
            HeadlessHost::new(widget, theme, w, h, 2., compact).with_padding(Insets::ZERO);
        if view == "guests" {
            host.padding = Insets::all(host.theme.spacing.s4);
            host.layout();
            host.press_key(Key::Tab);
            host.press_key(Key::ArrowRight);
        }
        if view == "time" {
            host.padding = Insets::all(host.theme.spacing.s4);
            host.focused = Some(host.widget.id());
            host.press_key(Key::ArrowDown);
        }
        if view == "drag" {
            host.layout();
            host.press_key(Key::Tab);
            host.press_key(Key::ArrowUp);
            host.press_key(Key::Character(' '));
            host.press_key(Key::ArrowUp);
        }
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        host.render_to_png(file)?;
    } else {
        let mut config = WindowConfig::desktop("Schedule", w, h, theme);
        config.compact = compact;
        run_window(config, widget)?;
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let has = |arg: &str| args.iter().any(|a| a == arg);
    if has("--tour") {
        for (theme, light) in [("light", true), ("dark", false)] {
            for (size, compact) in [("phone", true), ("wide", false)] {
                for view in ["month", "week", "drag", "time", "guests"] {
                    if has("--details") && !matches!(view, "drag" | "time" | "guests") {
                        continue;
                    }
                    show(
                        view,
                        light,
                        compact,
                        Some(&format!(".private/evidence/{view}-{theme}-{size}.png")),
                    )?;
                }
            }
        }
        Ok(())
    } else {
        show(
            if has("--guests") {
                "guests"
            } else if has("--time") {
                "time"
            } else if has("--drag") {
                "drag"
            } else if has("--week") {
                "week"
            } else {
                "month"
            },
            has("--light"),
            has("--compact"),
            args.windows(2)
                .find(|p| p[0] == "--snapshot")
                .map(|p| p[1].as_str()),
        )
    }
}
