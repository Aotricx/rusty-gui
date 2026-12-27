//! Interaction and layout of stacked bars.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn failures_are_part_of_the_total_and_missing_is_not_zero() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for direction in [BarDirection::Up, BarDirection::Across] {
                let chart = BarChart::grouped(
                    ["May", "June", "July"],
                    [
                        ("Delivered", vec![8., 0., f64::NAN]),
                        ("Failed", vec![2., 0., 0.]),
                    ],
                )
                .with_label("Mail")
                .with_direction(direction)
                .with_stacked(true);
                let mut h = HeadlessHost::new(chart, t.clone(), 320, 300, 2., compact);
                h.focused = Some(h.widget.id());
                assert!(h.audit().is_empty());
                h.press_key(Key::Home);
                assert_eq!(h.widget.active_total(), Some(10.));
                h.perform_accessibility_action(h.widget.id(), &AccessAction::Increment);
                assert_eq!(h.widget.active_segment(), Some(2.));
                let base = h.widget.segment_bounds(0, 0).unwrap();
                let tip = h.widget.segment_bounds(0, 1).unwrap();
                assert!((base.width * base.height / (tip.width * tip.height) - 4.).abs() < 0.01);
                h.dispatch(&Event::PointerMove(tip.center()));
                assert_eq!(h.widget.active(), Some((0, 1)));
                h.press_key(if direction == BarDirection::Up {
                    Key::ArrowRight
                } else {
                    Key::ArrowDown
                });
                assert_eq!(h.widget.active_total(), Some(0.));
                h.press_key(Key::End);
                assert_eq!(h.widget.active_total(), None);
                let mut finger = hand::Hand {
                    host: h,
                    at: Point::ZERO,
                    now: 1000,
                };
                finger.tap(tip.center());
                assert_eq!(finger.host.widget.take_pressed(), Some((0, 1)));
            }
        }
    }
}
