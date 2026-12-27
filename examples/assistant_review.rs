//! Review a proposed action. Use --phone, --light and --snapshot file.png.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let phone = args.iter().any(|a| a == "--phone");
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (width, height) = if phone { (360, 740) } else { (580, 600) };
    let mut previous = ToolCall::new("Send report", ToolState::Pending)
        .with_summary("North shore survey.pdf")
        .with_params([("Access", "Read only")])
        .with_icon(IconName::File);
    previous.set_not_run("A previous request expired.");
    let mut quota = QuotaWindow::new("Daily allowance").with_unit("actions");
    quota.set_usage(32, Some(50));
    quota.set_reset("in 3 hours · 16:00", ResetState::Current);
    let page = Column::new()
        .with_gap(theme.spacing.s4)
        .push(
            Text::new("Review changes")
                .with_scale(1.5)
                .weight(FontWeight::SemiBold),
        )
        .push(quota)
        .push(previous)
        .push(
            Confirmation::new(
                "Share field notes?",
                "Ada Lovelace will receive a read-only link to the survey notes.",
            )
            .with_tool("North shore survey.pdf")
            .with_always_allowed(false),
        );
    let root = WindowRoot::new(Scrollable::new(page));
    if let Some(at) = args.iter().position(|a| a == "--snapshot") {
        let file = args.get(at + 1).ok_or("Missing file name")?;
        let mut host = HeadlessHost::new(root, theme, width, height, 2., phone);
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        host.render_to_png(file)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        run_window(WindowConfig::desktop("Review", width, height, theme), root)
    }
}
