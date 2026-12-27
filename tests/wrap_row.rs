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
