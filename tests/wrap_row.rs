//! Interaction and layout of wrap row.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn focus_and_actions_follow_the_same_button_after_wrapping() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let second = shared(Button::new("Reschedule meeting"));
            let row = WrapRow::new()
                .with_gap(1.)
                .with_line_gap(1.)
                .push(Button::new("View invitation"))
                .push(second.clone())
                .push(Button::new("Änderungen übernehmen ".repeat(10)));
            let mut h = HeadlessHost::new(row, theme.clone(), 700, 300, 2., compact);
            h.layout();
            h.press_key(Key::Tab);
            h.press_key(Key::Tab);
            h.width = 220;
            let n = h.layout();
            let [a, b, c] = n.children.as_slice() else {
                panic!()
            };
            assert_eq!(b.id, second.id());
            assert!(b.bounds.y >= a.bounds.bottom() + if compact { 8. } else { 1. });
            assert!(c.bounds.right() <= n.bounds.right());
            assert_eq!(
                b.semantics.as_ref().unwrap().name.as_deref(),
                Some("Reschedule meeting")
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.press_key(Key::Enter);
            assert!(second.borrow_mut().was_clicked());
            if compact {
                let mut finger = hand::Hand {
                    host: h,
                    at: Point::ZERO,
                    now: 1000,
                };
                finger.tap(b.bounds.center());
                h = finger.host;
            } else {
                h.click_on("Reschedule meeting").unwrap();
            }
            assert!(second.borrow_mut().was_clicked());
            h.perform_accessibility_action(second.id(), &AccessAction::Press);
            assert!(second.borrow_mut().was_clicked());
        }
    }
}

/// The last line of a text beside a button lay under what came next.
#[test]
fn a_row_is_as_high_as_its_narrowed_text() {
    let words = "In half an hour: a walk through all twelve rooms with everybody";
    let fill = layout_engine::Sizing::shrink().with_width(layout_engine::Length::Fill);
    for compact in [false, true] {
        let row = Row::new()
            .push_sized(Text::new(words), fill)
            .push(Button::new("Join the others"));
        let page = Column::new()
            .push(
                Container::new(row)
                    .with_surface()
                    .with_padding(Insets::all(12.)),
            )
            .push(Button::new("Below"));
        let mut host = HeadlessHost::new(page, Theme::default_light(), 300, 400, 1., compact);
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        let tree = host.accessibility_tree();
        let place = |name: &str| tree.find_by_name(name).unwrap().bounds;
        let text = place(words);
        let one = font::line_height(Theme::default_light().type_scale.copy);
        assert!(text.height >= one * 2., "{text:?}");
        assert!(place("Below").y >= text.bottom() + 12., "{text:?}");
    }
}

#[test]
fn a_centered_row_puts_words_in_the_middle_of_the_button_beside_them() {
    use rusty_gui::layout_engine::{Alignment, Length, Sizing};
    let fill = Sizing::shrink().with_width(Length::Fill);
    let row = |align| {
        Row::new()
            .with_align(align)
            .push(Button::new("Save"))
            .push_sized(Text::new("Not saved yet"), fill)
    };
    let mut h = HeadlessHost::new(
        row(Alignment::Center),
        Theme::default_dark(),
        400,
        200,
        1.,
        true,
    );
    let n = h.layout();
    let [button, words] = [n.children[0].bounds, n.children[1].bounds];
    assert!(words.height < button.height, "{button:?} {words:?}");
    assert!((words.center().y - button.center().y).abs() <= 0.5);
    let mut h = HeadlessHost::new(
        row(Alignment::Start),
        Theme::default_dark(),
        400,
        200,
        1.,
        true,
    );
    let n = h.layout();
    assert_eq!(n.children[1].bounds.y, n.children[0].bounds.y);
}
