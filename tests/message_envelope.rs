//! Message details and profile actions.
use rusty_gui::{
    AccessAction,
    input::{PointerInfo, PointerKind},
    platform::headless::HeadlessHost,
    prelude::*,
};

#[test]
fn sender_and_commands_do_not_disclose_other_recipients() {
    let reply = shared(Button::new("Reply"));
    let header = MessageEnvelope::new("a", "Ada Lovelace", "")
        .with_avatar(Avatar::new("Ada Lovelace"))
        .with_timestamp("10:30")
        .with_origin("Work")
        .with_unread(true)
        .with_fields([
            DeliveryField::new("To", ["Grace Hopper", "Mary Jackson"]),
            DeliveryField::new("From", ["ada@example.com"]).required(),
        ])
        .with_actions(reply.clone());
    let mut h = HeadlessHost::new(header, Theme::default_light(), 480, 480, 2., false);
    let tree = h.accessibility_tree();
    for word in [
        "No subject",
        "10:30",
        "Work",
        "Unread",
        "Grace Hopper",
        "+1",
        "ada@example.com",
    ] {
        assert!(tree.iter().any(|n| n.label.contains(word)), "{word}");
    }
    assert!(!tree.iter().any(|n| n.label.contains("Mary Jackson")));
    h.click_on("Reply").unwrap();
    assert!(reply.borrow_mut().was_clicked());
    h.click_on("Ada Lovelace").unwrap();
    assert_eq!(
        h.widget.take_event(),
        Some(EnvelopeEvent::Profile("a".into()))
    );
    assert!(!h.widget.expanded());
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_event(), Some(EnvelopeEvent::Expanded(true)));
    assert!(
        h.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("Mary Jackson"))
    );
    h.widget.set_expanded(false);
    assert!(h.widget.take_event().is_none());
}

#[test]
fn international_delivery_details_wrap_and_stay_accessible() {
    let address = format!("{}@example.com", "雪é".repeat(36));
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, compact) in [(320, true), (390, true), (620, false)] {
            let header = MessageEnvelope::new("ada", "Ada Lovelace", "Survey").with_fields([
                DeliveryField::new("To", ["Grace"]),
                DeliveryField::new("Cc", [address.as_str()]),
                DeliveryField::new("Other", [""]),
            ]);
            let mut h = HeadlessHost::new(header, theme.clone(), width, 580, 2., compact);
            assert!(h.audit().is_empty());
            let tree = h.accessibility_tree();
            let node = tree.find_by_name("Show all recipients").unwrap();
            let pos = node.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for ev in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(&ev, PointerInfo::new(5, PointerKind::Touch));
            }
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:#?}");
            let tree = h.accessibility_tree();
            assert!(
                tree.iter()
                    .any(|n| n.label.contains(&address) && n.bounds.height > 24.)
            );
            assert!(!tree.iter().any(|n| n.label.contains("Other")));
            h.perform_accessibility_action(node.id, &AccessAction::Press);
            assert!(!h.widget.expanded());
        }
    }
}
