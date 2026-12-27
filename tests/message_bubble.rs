//! Message grouping and custom content.
mod message_support;
use message_support::*;
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

#[test]
fn replies_grow_and_receipts_leave_selected_text_alone() {
    modes(|theme, width, compact| {
        let body = shared(RichText::new([TextSpan::new("Thank you")]).with_selection(0..5));
        let receipt = shared(Text::new("Sent"));
        let bubble = MessageBubble::new(BubbleSide::Outgoing, body.clone())
            .with_header(Text::new("Ada Lovelace ".repeat(8)))
            .with_quote(Text::new("A tall reply. ".repeat(45)))
            .with_footer(receipt.clone())
            .with_width_cap(0.72);
        let mut h = HeadlessHost::new(bubble, theme, width, 3000, 2., compact);
        let root = h.layout();
        let b = root.children[0].bounds.inflate(h.theme.spacing.s3);
        assert!((b.right() - root.bounds.right()).abs() < 0.01);
        assert!(b.width <= root.bounds.width * 0.72 + 0.01);
        assert!(root.children[0].children[1].bounds.height > 100.);
        receipt.borrow_mut().set_text("Read by Ada Lovelace");
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        assert_eq!(body.borrow().selected_text(), "Thank");
    });
}

#[test]
fn grouped_messages_hide_identity_and_route_actions() {
    modes(|theme, width, compact| {
        let reply = shared(Button::new("Reply"));
        let bubble = MessageBubble::new(BubbleSide::Incoming, Text::new(""))
            .with_group(BubbleGroup::Last)
            .with_header(Text::new("Ada"))
            .with_actions(reply.clone());
        let mut h = HeadlessHost::new(bubble, theme, width, 320, 2., compact);
        let root = h.layout();
        assert_eq!(
            root.children[0].bounds.x,
            root.bounds.x + h.theme.spacing.s3
        );
        assert!(h.accessibility_tree().find_by_name("Ada").is_none());
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        h.press_key(Key::Tab);
        h.press_key(Key::Enter);
        assert!(reply.borrow_mut().was_clicked());
        activate(&mut h, "Reply");
        assert!(reply.borrow_mut().was_clicked());
        h.perform_accessibility_action(reply.id(), &AccessAction::Press);
        assert!(reply.borrow_mut().was_clicked());
    });
}

#[test]
fn formatted_words_make_the_bubble_no_larger_than_plain_ones() {
    let height = |body: Box<dyn Widget>| {
        let bubble = MessageBubble::new(BubbleSide::Incoming, body);
        let page = Column::new().push(bubble);
        let mut host = HeadlessHost::new(page, Theme::default_dark(), 640, 480, 1., false);
        host.layout().children[0].bounds.height
    };
    let plain = height(Box::new(Text::new("See the plan.")));
    let view = MarkdownView::new("See the **plan**.").with_natural_size(true);
    assert!((height(Box::new(view)) - plain).abs() < 8.);
}
