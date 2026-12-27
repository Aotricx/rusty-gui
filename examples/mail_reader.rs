//! A local letter with a privacy notice. Use --phone, --light and --snapshot file.png.
use rusty_gui::{
    platform::headless::HeadlessHost,
    prelude::*,
    widgets::email::{BodyPart, ImageReference, body_parts},
};

const LETTER: &str = r#"<p>Hi Ada,</p>
<p>The new map is ready for <strong>Friday’s field review.</strong> Meet at the north pier at 09:30.</p>
<p><a href="https://example.com/survey">Read the survey brief</a></p>
<p>Grace</p><img src="https://example.com/map.png" alt="North shore map">"#;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let phone = args.iter().any(|a| a == "--phone");
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (width, height) = if phone { (360, 740) } else { (580, 640) };
    let remote = body_parts(LETTER)
        .iter()
        .filter(|part| {
            matches!(
                part,
                BodyPart::Image {
                    source: ImageReference::Web(_),
                    ..
                }
            )
        })
        .count();
    let mail = EmailView::html("Field review", "Grace Hopper", LETTER)
        .with_sent_at("09:15")
        .with_attachment("Survey.pdf");
    let page = Column::new()
        .with_gap(theme.spacing.s3)
        .push(Text::new(format!("Remote images blocked · {remote}")))
        .push(mail);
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
        run_window(WindowConfig::desktop("Mail", width, height, theme), root)
    }
}
