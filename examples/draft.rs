//! A local draft. Run with --snapshot out.png [--light] [--compact].
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn draft(theme: &Theme) -> WindowRoot<Column> {
    let preview = shared(Text::new(
        "Please send the revised schedule before our meeting on Thursday.",
    ));
    let prompt = shared(
        PromptInput::new()
            .with_label("Reply")
            .with_placeholder("Write a reply")
            .with_value("I can send the new dates this afternoon.")
            .with_min_lines(2)
            .with_max_lines(12)
            .with_resizing(true),
    );
    let page = Column::new()
        .with_gap(theme.spacing.s3)
        .push(PageHeader::new("Field notes").with_subtitle("Ada Lovelace"))
        .push_sized(preview.clone(), Sizing::fill())
        .push(prompt.clone());
    WindowRoot::new(page).on_event(move |_, _| {
        if let Some(reply) = prompt.borrow_mut().take_submitted() {
            preview.borrow_mut().set_text(reply.text);
        }
    })
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let flag = |name: &str| args.iter().any(|s| s == name);
    let theme = if flag("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = flag("--compact");
    let (width, height) = if compact { (360, 480) } else { (560, 360) };
    let view = draft(&theme);
    if let Some(path) = args
        .iter()
        .position(|s| s == "--snapshot")
        .and_then(|i| args.get(i + 1))
    {
        let mut h =
            HeadlessHost::new(view, theme, width, height, 2., compact).with_padding(Insets::ZERO);
        h.click_on("Reply")?;
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    run_window(WindowConfig::desktop("Draft", width, height, theme), view)
}
