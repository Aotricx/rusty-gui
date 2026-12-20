//! Email rendering, actions, and constrained layouts.
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn html_renders_inertly_and_only_supported_absolute_links_reach_the_host() {
    let msg = EmailView::html(
        "Field report",
        "Kai",
        r#"<head><style>hidden</style></head><h2>Tide &amp; reef</h2><script>hidden</script><p>Read <a href="javascript:alert(1)">bad</a> <a href='https://example.com/notes'>notes</a></p><img src="https://example.com/pixel" alt="Map">"#,
    );
    let doc = format!("{:?}", msg.document());
    assert!(doc.contains("Tide & reef") && doc.contains("Map"));
    assert!(!doc.contains("hidden") && !doc.contains("javascript:") && !doc.contains("pixel"));
    assert_eq!(doc.matches("Link {").count(), 1);
    let mut h = HeadlessHost::new(msg, Theme::default_dark(), 560, 640, 2., false);
    h.focused = Some(h.widget.id());
    h.layout();
    for key in [Key::Tab, Key::Enter] {
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers: Modifiers::default(),
        });
    }
    assert_eq!(
        h.widget.take_action(),
        Some(EmailAction::Link("https://example.com/notes".into()))
    );
}
#[test]
fn reader_reflows_actions_and_keeps_quotes_collapsed_until_requested() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let msg = EmailView::plain("Field report", "Kai <kai@example.com>", "**literal text**")
                .with_recipients("Ada", "Field team")
                .with_sent_at("09:30")
                .with_quote("Earlier message")
                .with_attachment("coast.png");
            let mut h = HeadlessHost::new(msg, theme.clone(), 368, 900, 2., compact);
            for (name, action) in [
                ("Show quoted text", None),
                ("coast.png", Some(EmailAction::Attachment(0))),
                ("Reply", Some(EmailAction::Reply)),
                ("Reply all", Some(EmailAction::ReplyAll)),
                ("Forward", Some(EmailAction::Forward)),
            ] {
                let node = h.layout();
                let pos = node
                    .children
                    .iter()
                    .find(|n| n.label == name)
                    .unwrap()
                    .bounds
                    .center();
                let (button, modifiers) = (MouseButton::Left, Modifiers::default());
                h.dispatch(&Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                });
                h.dispatch(&Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                });
                assert_eq!(h.widget.take_action(), action);
                assert!(h.widget.quote_visible());
                assert!(h.audit().is_empty(), "{:?}", h.audit());
            }
        }
    }
}
