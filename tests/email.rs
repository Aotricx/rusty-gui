//! Email rendering, actions, and constrained layouts.
use rusty_gui::{markdown::Block, platform::headless::HeadlessHost, *};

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

#[test]
fn narrow_measurement_does_not_panic() {
    let msg = EmailView::plain("Subject", "Kai", "Body").with_attachment("a.txt");
    let h = HeadlessHost::new(msg, Theme::default_dark(), 100, 100, 1., false);
    let ctx = UiContext {
        theme: &h.theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    for width in [0., 1., 31.] {
        let size = h
            .widget
            .measure(Constraints::loose(Size::new(width, 400.)), &ctx);
        assert!(size.width <= width);
    }
    assert_eq!(Constraints::loose(Size::new(-8., -8.)).max_width, 0.);
}

#[test]
fn many_attachments_scroll_and_leave_the_message_readable() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut msg = EmailView::plain("Subject", "Kai", "Body");
            for i in 0..100 {
                msg = msg.with_attachment(format!("attachment-{i}.txt"));
            }
            let mut h = HeadlessHost::new(msg, theme.clone(), 368, 600, 1., compact);
            let node = h.layout();
            let reader = &node.children[0];
            assert!(reader.bounds.height >= 128., "{}", reader.bounds.height);
            let actions = &node.children[1];
            assert!(actions.bounds.bottom() <= node.bounds.bottom());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let first = actions.children[0].bounds.y;
            h.dispatch(&Event::Scroll {
                pos: actions.bounds.center(),
                delta_x: 0.,
                delta_y: 40.,
                modifiers: Modifiers::default(),
            });
            assert!(h.layout().children[1].children[0].bounds.y < first);
        }
    }
}

#[test]
fn reordering_characters_are_shown_and_disguised_links_name_their_host() {
    let msg = EmailView::html(
        "invoice\u{202E}fdp.exe",
        "Kai",
        "<p>&#8238;txt <a href='https://evil.example/login'>bank.com</a> \
         <a href='https://www.example.com/a'>example.com</a></p>",
    );
    let doc = format!("{:?}", msg.document());
    assert!(!doc.contains('\u{202E}') && doc.contains("<U+202E>"));
    assert!(doc.contains(" (evil.example)"), "{doc}");
    assert_eq!(doc.matches(" (").count(), 1, "{doc}");
    let mut h = HeadlessHost::new(msg, Theme::default_dark(), 560, 640, 1., false);
    let tree = format!("{:?}", h.layout());
    assert!(!tree.contains('\u{202E}') && !tree.contains("\\u{202e}"));
    assert!(tree.contains("https://evil.example/login"));
}

#[test]
fn an_oversized_body_is_truncated_with_a_notice() {
    let msg = EmailView::plain("Subject", "Kai", &"line\n".repeat(200_000));
    assert!(msg.document().blocks.len() <= 5001);
    assert!(format!("{:?}", msg.document().blocks.last()).contains("Message truncated."));
}

#[path = "common/finger.rs"]
mod finger;

fn embedded() -> EmailView {
    EmailView::html(
        "Subject",
        "Grace",
        r#"<a href="https://example.com/map">Read the survey brief</a>"#,
    )
    .with_header_visible(false)
    .with_recipients("Ada", "")
    .with_attachment("Map.pdf")
    .with_reply_actions(false)
}

#[test]
fn embedded_mail_keeps_attachments_and_link_actions_without_replies() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            let mut h = HeadlessHost::new(embedded(), theme.clone(), width, 500, 2., compact);
            let tree = h.accessibility_tree();
            for label in ["Reply", "Reply all", "Forward"] {
                assert!(tree.find_by_name(label).is_none());
            }
            let link = tree.find_by_name("Read the survey brief").unwrap();
            h.perform_accessibility_action(link.id, &AccessAction::Press);
            assert_eq!(
                h.widget.take_action(),
                Some(EmailAction::Link("https://example.com/map".into()))
            );
            let attachment = tree.find_by_name("Map.pdf").unwrap();
            h.perform_accessibility_action(attachment.id, &AccessAction::Focus);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_action(), Some(EmailAction::Attachment(0)));
            assert!(!h.press_key(Key::Tab).handled);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let mut empty = HeadlessHost::new(
                EmailView::plain("", "", "")
                    .with_header_visible(false)
                    .with_reply_actions(false),
                theme.clone(),
                width,
                500,
                2.,
                compact,
            );
            assert!(empty.audit().is_empty());
        }
    }
    let mut f = finger::Finger::new(embedded(), platform::portable::TouchFeel::Ios);
    let pos = f
        .app
        .host
        .accessibility_tree()
        .find_by_name("Map.pdf")
        .unwrap()
        .bounds
        .center();
    f.tap(pos.x, pos.y);
    assert_eq!(
        f.app.host.widget.take_action(),
        Some(EmailAction::Attachment(0))
    );
}

#[test]
fn dragging_a_link_selects_text_without_opening_it() {
    let mut h = HeadlessHost::new(embedded(), Theme::default_light(), 390, 480, 2., false);
    let r = h
        .accessibility_tree()
        .find_by_name("Read the survey brief")
        .unwrap()
        .bounds;
    let from = Point::new(r.x + 1., r.center().y);
    let to = Point::new(r.right() - 1., r.center().y);
    h.dispatch(&Event::PointerMove(from));
    assert_eq!(h.widget.hovered_link(), Some("https://example.com/map"));
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerMove(to));
    h.dispatch(&Event::PointerUp {
        pos: to,
        button,
        modifiers,
    });
    assert!(
        h.widget
            .selected_text()
            .is_some_and(|t| t.contains("survey"))
    );
    assert!(h.widget.take_action().is_none());
    h.dispatch(&Event::PointerMove(Point::new(-1., -1.)));
    assert_eq!(h.widget.hovered_link(), None);
}

#[test]
fn an_embedded_card_fits_the_message_and_keeps_the_page_as_the_scroller() {
    let mut h = HeadlessHost::new(embedded(), Theme::default_light(), 520, 720, 2., false);
    let constraints = Constraints::loose(Size::new(520., f32::INFINITY));
    let short = h.widget.measure(constraints, &h.context()).height;
    let column = Constraints::loose(Size::new(520., 720.));
    assert_eq!(short, h.widget.measure(column, &h.context()).height);
    h.widget = EmailView::plain("", "", &"A longer message. ".repeat(180))
        .with_header_visible(false)
        .with_reply_actions(false);
    assert!(h.widget.measure(constraints, &h.context()).height > short);
}

/// An offer in a mail lost its columns. Tables that only arrange the page stay lines of text.
#[test]
fn a_table_with_titles_stays_a_table() {
    let html = "Hi<table><tr><th>Lamp<th><b>Pieces</b></th></tr>\
        <tr><td><p>Track</p><p>light</p></td><td></td></tr></table>Bye";
    let expected = "Hi Lamp Pieces Track light Bye";
    let doc = EmailView::html("", "", html).document().clone();
    let [
        Block::Paragraph(_),
        Block::Table { headers, rows, .. },
        Block::Paragraph(_),
    ] = doc.blocks.as_slice()
    else {
        panic!("{doc:?}")
    };
    assert_eq!((headers.len(), rows.len(), rows[0].len()), (2, 1, 2));
    assert_eq!(doc.plain_text(100), expected);

    let page = "<table><tr><td><table><tr><th>A</th><td>B</td></tr></table>words</td></tr></table>";
    let doc = EmailView::html("", "", page).document().clone();
    assert_eq!(doc.plain_text(100), "A B words");
    // Cut off in the middle, or a table without an end: every word is still there.
    let doc = EmailView::html("", "", "<table><tr><th>A</th><td>B")
        .document()
        .clone();
    assert_eq!(doc.plain_text(100), "A B");
}
