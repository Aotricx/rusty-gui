//! Commit boundaries for direct and assistive edits.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, widgets::slider::OrientedSlider, *};
#[test]
fn one_save_on_release_or_discrete_change() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            check::<false>(theme.clone(), compact);
            check::<true>(theme.clone(), compact);
        }
    }
}
fn check<const V: bool>(theme: Theme, compact: bool) {
    let s = OrientedSlider::<V>::new(0., 100., 0.)
        .with_step(5.)
        .with_label("Volume");
    let mut h = HeadlessHost::new(s, theme, 320, 320, 2., compact);
    assert!(h.audit().is_empty());
    let node = h.layout();
    assert_eq!(node.semantics.unwrap().name.as_deref(), Some("Volume"));
    let pos = node.bounds.center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let down = Event::PointerDown {
        pos,
        button,
        modifiers,
    };
    let up = Event::PointerUp {
        pos: Point::new(400., -40.),
        button,
        modifiers,
    };
    h.dispatch(&down);
    assert_eq!(h.widget.value(), 50.);
    h.dispatch(&Event::PointerMove(Point::new(pos.x + 20., pos.y - 20.)));
    h.dispatch(&Event::PointerMove(Point::new(pos.x + 40., pos.y - 40.)));
    assert!(h.widget.take_committed().is_none());
    h.dispatch(&up);
    assert_eq!(h.widget.take_committed(), Some(100.));
    h.press_key(Key::ArrowDown);
    assert_eq!(h.widget.take_committed(), Some(95.));
    h.perform_accessibility_action(h.widget.id(), &AccessAction::SetValueNumber(46.));
    assert_eq!(h.widget.take_committed(), Some(45.));
    h.widget.set_value(100.);
    h.dispatch(&down);
    h.dispatch(&up);
    assert_eq!(h.widget.take_committed(), None);
    h.dispatch(&down);
    h.dispatch(&Event::FocusLost);
    h.dispatch(&up);
    assert_eq!(h.widget.take_committed(), None);
    h.dispatch(&Event::FocusGained);
    h.widget.set_value(0.);
    h.layout();
    let mut finger = hand::Hand {
        host: h,
        at: Point::ZERO,
        now: 1000,
    };
    finger.tap(pos);
    assert_eq!(finger.host.widget.take_committed(), Some(50.));
    finger.down(pos);
    if V {
        finger.drag(0., -65., 5);
    } else {
        finger.drag(65., 0., 5);
    }
    assert!(finger.host.widget.value() > 50.);
    finger.finger(1, event::TouchPhase::Cancelled, finger.at);
    assert_eq!(finger.host.widget.take_committed(), None);
}

/// A download tells a new value at every picture. The bar stood at the start until it ended.
#[test]
fn a_progress_bar_follows_a_value_that_changes_all_the_time() {
    let theme = Theme::default_light();
    let bar = ProgressBar::new(0., 100.);
    let mut h = HeadlessHost::new(bar, theme.clone(), 200, 8, 1., false).with_padding(Insets::ZERO);
    h.layout();
    for step in 1..=50 {
        h.widget.set_value(step as f32);
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    let picture = h.render();
    let accent = theme.palette.accent;
    let near = |c: Color| {
        (i32::from(c.r) - i32::from(accent.r)).abs() < 24
            && (i32::from(c.g) - i32::from(accent.g)).abs() < 24
    };
    let filled = (0..200).filter(|&x| near(picture.pixel(x, 4))).count();
    assert!((80..=102).contains(&filled), "{filled} of 100");
}
