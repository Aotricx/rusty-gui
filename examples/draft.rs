//! A local draft. Run with --snapshot out.png [--light] [--compact].
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn draft(theme: &Theme) -> WindowRoot<Column> {
    let heading = shared(
        PageHeader::new("Reply")
            .with_subtitle("Ada Lovelace")
            .with_action("Add prefix"),
    );
    let subject = shared(
        TextBox::new()
            .with_label("Subject")
            .with_value("Field notes"),
    );
    let preview = shared(Text::new(
        "Please send the revised schedule before our meeting on Thursday.",
    ));
    let prompt = shared(
        PromptInput::new()
            .with_label("Reply message")
            .with_placeholder("Write a reply")
            .with_value("I can send the new dates this afternoon.")
            .with_min_lines(2)
            .with_max_lines(12)
            .with_resizing(true),
    );
    let page = Column::new()
        .with_gap(theme.spacing.s3)
        .push(heading.clone())
        .push(FormRow::new("Subject", subject.clone()))
        .push_sized(preview.clone(), Sizing::fill())
        .push(prompt.clone());
    WindowRoot::new(page).on_event(move |_, _| {
        if heading.borrow_mut().was_clicked() {
            let mut field = subject.borrow_mut();
            let prefix = "Re: ";
            if !field.value().starts_with(prefix) {
                let end = prefix.len();
                // Keep the prefix selected so it can be replaced or undone.
                if let Err(err) = field.replace_bytes(0..0, prefix, (0, end)) {
                    preview.borrow_mut().set_text(err.to_string());
                }
            }
        }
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
        h.click_on("Add prefix")?;
        h.click_on("Reply message")?;
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    run_window(WindowConfig::desktop("Draft", width, height, theme), view)
}
