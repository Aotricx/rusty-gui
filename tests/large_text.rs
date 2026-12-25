//! What stays usable on a phone when a person reads with large text.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{platform::portable::PortableHost, *};

fn phone<W: Widget>(widget: W, width: f32, scale: f32) -> Finger<W> {
    let theme = Theme::default_light().with_text_scale(scale);
    let mut app = PortableHost::new(widget, theme);
    app.resize(width, 700., 3., true);
    app.frame();
    let at = (0., 0.);
    Finger { app, now: 0., at }
}
fn drawn<W: Widget>(widget: W) -> Vec<String> {
    let words = phone(widget, 366., 1.5).words();
    words.into_iter().map(|w| w.0).collect()
}

#[test]
fn a_month_is_there_at_every_text_size_with_days_a_finger_hits() {
    for scale in [1., 1.5, 2., 3.] {
        for width in [320., 366., 430.] {
            let mut h = phone(Calendar::new(), width, scale).app.host;
            let tree = h.layout();
            let days = tree.children.iter().flat_map(|n| {
                let mut all = vec![n];
                all.extend(n.children.iter());
                all
            });
            let days: Vec<_> = days.filter(|n| n.interactive).collect();
            assert!(days.len() >= 30, "{width} at {scale}: {}", days.len());
            for day in &days {
                assert!(
                    day.bounds.width >= 43.9,
                    "{width} at {scale}: {:?}",
                    day.bounds
                );
            }
            assert!(h.audit().is_empty(), "{width} at {scale}: {:?}", h.audit());
        }
    }
}

#[test]
fn a_choice_with_too_little_room_is_written_smaller_before_it_is_cut() {
    let options = ["Silk", "Liquid", "Threads", "Dust"].map(|s| SegmentOption::new(s, s));
    let words = drawn(SegmentedControl::new(options.to_vec()));
    assert!(words.iter().any(|w| w == "Threads"), "{words:?}");
}

#[test]
fn a_hint_that_is_too_long_says_that_it_goes_on() {
    let hint = "What would you like to work on in this project today?";
    let words = drawn(PromptInput::new().with_placeholder(hint));
    assert!(
        words
            .iter()
            .any(|w| w.starts_with("What would") && w.ends_with('…')),
        "{words:?}"
    );
}
