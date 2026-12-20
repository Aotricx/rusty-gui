//! Project threads. Open with Enter or a click and fold groups with Left.
use rusty_gui::{platform::headless::HeadlessHost, *};

/// Two projects featuring a running task, an open thread and unread results.
pub fn sample() -> ThreadSidebar {
    ThreadSidebar::new(vec![
        ThreadGroup::new(
            "atlas",
            "Atlas",
            vec![
                ThreadEntry::new("map", "Refine map controls", ActivityState::Working)
                    .with_files(3),
                ThreadEntry::new("pins", "Review saved places", ActivityState::NeedsInput)
                    .with_files(1)
                    .with_unread(true),
                ThreadEntry::new("offline", "Cache offline tiles", ActivityState::Queued),
            ],
        ),
        ThreadGroup::new(
            "studio",
            "Studio",
            vec![
                ThreadEntry::new("icons", "Export app icons", ActivityState::Done)
                    .with_files(6)
                    .with_unread(true),
                ThreadEntry::new("contrast", "Check text contrast", ActivityState::Failed)
                    .with_files(2),
            ],
        ),
    ])
    .with_selected("map")
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut theme = Theme::default_dark();
    let mut snapshot = None;
    let mut compact = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--compact" => compact = true,
            "--light" => theme = Theme::default_light(),
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            _ => return Err(format!("Unknown option {arg}")),
        }
    }
    let w = sample();
    let width = if compact { 320 } else { 640 };
    let pad = theme.spacing.s4;
    let size = w.measure(
        Constraints::loose(Size::new(width as f32 - 2. * pad, f32::INFINITY)),
        &UiContext {
            theme: &theme,
            compact,
            scale_factor: 2.,
            focused: None,
            focus_visible: false,
        },
    );
    let height = (size.height + 2. * pad).ceil() as u32;
    if let Some(path) = snapshot {
        let mut host =
            HeadlessHost::new(w, theme, width, height, 2., compact).with_padding(Insets::all(pad));
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("Layout findings {findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Project threads", width, height, theme);
    config.compact = compact;
    run_window(config, w)
}
