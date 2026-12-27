//! Panel navigation, announcements, geometry and data.

use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn exercise<T: ScenePage + Clone>(items: [T; 3], expected: [&str; 3]) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for width in [320, 390, 620] {
                let mut t = theme.clone();
                t.motion.reduced = width != 620;
                if width == 320 {
                    t.spacing = Spacing::for_density(Density::Compact);
                }
                let mut h = HeadlessHost::new(ScenePanel::<T>::new([]), t, width, 320, 2., compact);
                assert!(h.audit().is_empty());
                assert!(h.layout().children.is_empty());
                assert!(h.widget.current().is_none());
                h.widget.set_pages(items.clone());
                let nodes = h.layout().children;
                let before = &nodes[0];
                let after = &nodes[1];
                assert!(after.bounds.x - before.bounds.right() >= 8.);
                let findings = h.audit();
                assert!(findings.is_empty(), "{findings:?}");
                let id = h.widget.id();
                let tree = h.accessibility_tree();
                assert!(tree.find(id).is_some_and(|n| n.label.contains(expected[0])));
                assert!(
                    tree.find(after.id)
                        .is_some_and(|n| n.label.starts_with("Next "))
                );
                assert!(!h.is_tick_armed());
                h.press_key(Key::Tab);
                h.press_key(Key::Enter);
                assert_eq!(h.widget.take_changed(), Some(2));
                assert!(
                    h.accessibility_tree()
                        .find(id)
                        .is_some_and(|n| n.label.contains(expected[2]))
                );
                let kind = if compact {
                    PointerKind::Touch
                } else {
                    PointerKind::Mouse
                };
                let button = MouseButton::Left;
                let modifiers = Modifiers::default();
                let pos = before.bounds.center();
                let down = Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                };
                let up = |pos| Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                };
                for end in [after.bounds.center(), pos] {
                    assert!(
                        h.dispatch_pointer(&down, PointerInfo::new(0, kind))
                            .needs_repaint
                    );
                    h.dispatch_pointer(&up(end), PointerInfo::new(1, kind));
                    if end != pos {
                        assert_eq!(h.widget.take_changed(), None);
                    }
                }
                assert_eq!(h.widget.take_changed(), Some(1));
                assert!(
                    h.accessibility_tree()
                        .find(id)
                        .is_some_and(|n| n.label.contains(expected[1]))
                );
                assert!(
                    h.perform_accessibility_action(after.id, &AccessAction::Press)
                        .handled
                );
                assert_eq!(h.widget.take_changed(), Some(2));
                assert!(!h.is_tick_armed());
                h.widget.set_pages([items[0].clone()]);
                assert!(h.layout().children.is_empty());
                assert!(
                    !h.perform_accessibility_action(after.id, &AccessAction::Press)
                        .handled
                );
            }
        }
    }
}

#[test]
fn forecast_announces_hour_condition_and_temperature() {
    exercise(
        [
            Forecast::new("Banks", 7, 14, Sky::Clear),
            Forecast::new("Banks", 15, 12, Sky::Rain),
            Forecast::new("Banks", 22, -2, Sky::Snow),
        ],
        ["14°C", "Rain", "Snow"],
    );
}
