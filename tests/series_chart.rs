//! The same chart can be inspected with a finger, mouse, keyboard or reader.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn inspect(make: impl Fn(usize) -> SeriesChart, expected: &str) {
    for mut theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            for density in [Density::Comfortable, Density::Compact] {
                theme.spacing = Spacing::for_density(density);
                for reduced in [false, true] {
                    theme.motion.reduced = reduced;
                    let host =
                        |n| HeadlessHost::new(make(n), theme.clone(), width, 400, 2., compact);
                    let mut empty = host(0);
                    assert!(empty.audit().is_empty());
                    assert_eq!(empty.widget.active(), None);
                    assert!(!empty.press_key(Key::Home).handled);
                    let mut h = host(20);
                    let faults = h.audit();
                    assert!(faults.is_empty(), "{faults:?}");
                    let tree = h.accessibility_tree();
                    assert!(
                        tree.iter()
                            .any(|n| n.access_role == AccessRole::Table && n.label == "Results")
                    );
                    assert!(
                        tree.iter()
                            .any(|n| n.access_role == AccessRole::Cell && n.label == expected),
                        "{tree:?}"
                    );
                    let a = h.widget.row_bounds(0).unwrap();
                    let b = h.widget.row_bounds(1).unwrap();
                    if compact {
                        assert!(
                            b.y - a.bottom() >= theme.spacing.touch_gap - 0.001 && a.height >= 44.
                        );
                    }
                    let mut finger = hand::Hand {
                        host: h,
                        at: Point::ZERO,
                        now: 1000,
                    };
                    finger.click(b.center());
                    assert_eq!(finger.host.widget.take_pressed(), Some(1));
                    finger.tap(a.center());
                    assert_eq!(finger.host.widget.take_pressed(), Some(0));
                    let h = &mut finger.host;
                    h.focused = Some(h.widget.id());
                    h.press_key(Key::ArrowDown);
                    assert_eq!(h.widget.active(), Some(1));
                    h.press_key(Key::End);
                    h.press_key(Key::Enter);
                    assert_eq!(h.widget.take_pressed(), Some(19));
                    assert!(h.audit().is_empty());
                    assert!(
                        h.accessibility_tree()
                            .iter()
                            .any(|n| n.place == Some((20, 20)))
                    );
                    h.perform_accessibility_action(h.widget.id(), &AccessAction::Decrement);
                    assert_eq!(h.widget.active(), Some(18));
                    assert!(!h.is_tick_armed());
                    let tree = h.accessibility_tree();
                    let row = tree
                        .iter()
                        .find(|node| node.place == Some((19, 20)))
                        .unwrap();
                    h.perform_accessibility_action(row.id, &AccessAction::Press);
                    assert_eq!(h.widget.take_pressed(), Some(18));
                }
            }
        }
    }
}

#[test]
fn goals_remain_visible_even_when_missed() {
    inspect(
        |n| BarChart::bullet("Results", (0..n).map(|i| (format!("Row {i}"), 42., 65.))),
        "Target 65",
    );
}

#[test]
fn last_of_a_hundred_thousand_is_reachable_without_building_a_hundred_thousand_rows() {
    let mut h = HeadlessHost::new(
        BarChart::bullet("Goals", (0..100_000).map(|i| ("Day", i as f64, 500.))),
        Theme::default_light(),
        320,
        400,
        2.,
        true,
    );
    h.layout();
    h.focused = Some(h.widget.id());
    h.press_key(Key::End);
    let tree = h.accessibility_tree();
    assert!(tree.iter().count() < 100);
    assert!(tree.iter().any(|n| n.label == "Actual 99999"));
}
