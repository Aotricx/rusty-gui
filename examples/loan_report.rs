//! A library report. Run live or with --snapshot FILE [--light] [--phone].
#[path = "gallery/loan_report.rs"]
mod report;
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn save(theme: Theme, width: u32, path: &str) -> Result<(), String> {
    let compact = width == 320;
    let pad = if compact {
        theme.spacing.s3
    } else {
        theme.spacing.s6
    };
    let mut h = HeadlessHost::new(
        report::new(MemoryClipboard::new()),
        theme,
        width,
        400,
        2.,
        compact,
    )
    .with_padding(Insets::all(pad));
    let limits = Constraints::loose(Size::new(width as f32 - 2. * pad, f32::INFINITY));
    h.height = (h.widget.measure(limits, &h.context()).height + 2. * pad).ceil() as u32;
    let issues = h.audit();
    if !issues.is_empty() {
        return Err(format!("{issues:?}"));
    }
    h.render_to_png(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let flag = |s: &str| args.iter().any(|a| a == s);
    if flag("--matrix") {
        for (name, theme) in [
            ("dark", Theme::default_dark()),
            ("light", Theme::default_light()),
        ] {
            for width in [320, 720] {
                save(
                    theme.clone(),
                    width,
                    &format!(".private/evidence/loan-report-{name}-{width}.png"),
                )?;
            }
        }
        return Ok(());
    }
    let theme = if flag("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let width = if flag("--phone") { 320 } else { 720 };
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        return save(theme, width, args.get(i + 1).ok_or("Missing file name")?);
    }
    run_window(
        WindowConfig::desktop("Library loans", width, 820, theme),
        Scrollable::new(report::new(SystemClipboard::new())),
    )
}
