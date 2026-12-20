//! File review. Enter toggles a diff and Space marks the file reviewed.
use rusty_gui::{platform::headless::HeadlessHost, *};

/// Sample changes to a search feature, used by the gallery.
pub fn sample() -> ChangeReview {
    use ReviewLine::{Added, Context, Removed};
    ChangeReview::new(vec![
        ReviewFile::new(
            "src/search.rs",
            vec![
                Context("fn matches(query: &str, name: &str) -> bool {".into()),
                Removed("    name.contains(query)".into()),
                Added("    let term = query.trim().to_lowercase();".into()),
                Added("    let text = name.to_lowercase();".into()),
                Added("    text.contains(&term)".into()),
                Context("}".into()),
            ],
        )
        .with_start(42, 42)
        .with_expanded(true),
        ReviewFile::new(
            "tests/search.rs",
            vec![
                Added("#[test]".into()),
                Added("fn ignores_case_and_whitespace() {".into()),
                Added("    assert!(matches(\" MAP \", \"Maps\"));".into()),
                Added("}".into()),
            ],
        ),
        ReviewFile::new(
            "docs/search.md",
            vec![
                Removed("Match the exact spelling.".into()),
                Added("Capitalization is optional.".into()),
            ],
        )
        .with_reviewed(true),
    ])
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut compact = false;
    let mut snapshot = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--compact" => compact = true,
            "--light" => theme = Theme::default_light(),
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot file")?),
            _ => return Err(format!("Unknown option {arg}")),
        }
    }
    let width = if compact { 320 } else { 600 };
    let view = sample();
    if let Some(path) = snapshot {
        let pad = theme.spacing.s4;
        let mut h =
            HeadlessHost::new(view, theme, width, 1, 2., compact).with_padding(Insets::all(pad));
        let size = h.widget.measure(
            Constraints::loose(Size::new(width as f32 - 2. * pad, f32::INFINITY)),
            &h.context(),
        );
        h.height = (size.height + pad * 2.).ceil() as u32;
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("Layout issues {findings:#?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Change review", width, 640, theme);
    config.compact = compact;
    run_window(config, Scrollable::new(view.with_tab_entry(true)))
}
