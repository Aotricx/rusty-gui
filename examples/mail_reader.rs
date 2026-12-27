//! A local letter with a privacy notice. Use --frame for a local preview, --phone, --light and --snapshot file.png.
#[path = "gallery/document.rs"]
mod document;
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
    let preview = args.iter().any(|a| a == "--frame");
    let (width, height) = if phone {
        (360, 740)
    } else if preview {
        (580, 720)
    } else {
        (580, 640)
    };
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
    let mail = shared(
        EmailView::html("Field review", "Grace Hopper", LETTER)
            .with_sent_at("09:15")
            .with_header_visible(false)
            .with_reply_actions(false)
            .with_attachment("Survey.pdf"),
    );
    let privacy = format!("Remote images blocked · {remote}");
    let status = shared(Text::new(&privacy));
    let frame = shared(document::sample(&theme));
    let page = Column::new()
        .with_gap(theme.spacing.s3)
        .push(
            Text::new("Field review")
                .weight(FontWeight::SemiBold)
                .with_scale(1.5),
        )
        .push(Text::new("Grace Hopper  ·  09:15"))
        .push(mail.clone())
        .push(status.clone());
    let page = if preview {
        page.push(frame.clone())
    } else {
        page
    };
    let theme_spacing = theme.spacing.s4;
    let mut message = privacy;
    let root = WindowRoot::new(Scrollable::new(page)).on_event(move |_, _| {
        let mut frame = frame.borrow_mut();
        while let Some(input) = frame.take_input() {
            if let Event::PointerDown { pos, .. } = input.event {
                let size = theme_spacing;
                frame.set_selection(Some(Rect::new(
                    pos.x - size,
                    pos.y - size,
                    size * 2.,
                    size * 2.,
                )));
            }
        }
        let mut mail = mail.borrow_mut();
        match mail.take_action() {
            Some(EmailAction::Link(url)) => message = format!("Link selected · {url}"),
            Some(EmailAction::Attachment(_)) => message = "Attachment selected · Survey.pdf".into(),
            _ => {}
        }
        status
            .borrow_mut()
            .set_text(mail.hovered_link().unwrap_or(&message));
    });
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
