//! Drive the report without a system clipboard or a live connection.
#[path = "common/hand.rs"]
mod hand;
#[path = "../examples/gallery/loan_report.rs"]
mod report;
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::{clipboard::MemoryClipboard, prelude::*};
use support::*;

#[test]
fn range_retry_and_copy_follow_the_visible_branches() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(320, true), (720, false)] {
            let mut theme = theme.clone();
            theme.motion.reduced = compact;
            let mut h = host_at(report::new(MemoryClipboard::new()), theme, width, compact);
            assert_still(&mut h);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            node(&mut h, "Daily loans");
            node(&mut h, "Actual 420");
            let switch = h
                .accessibility_tree()
                .iter()
                .find(|n| n.access_role == AccessRole::Checkbox && n.label == "Harbor")
                .unwrap()
                .bounds
                .center();
            let mut finger = hand::Hand {
                host: h,
                now: 0,
                at: Point::ZERO,
            };
            finger.tap(switch);
            let mut h = finger.host;
            fit(&mut h);
            assert!(find(&mut h, "Actual 420").is_none());
            click_on(&mut h, "Month");
            fit(&mut h);
            assert!(names(&mut h).iter().any(|s| s.contains("Loading")));
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            run(&mut h, 900.);
            fit(&mut h);
            node(&mut h, "Weekly loans");
            node(&mut h, "Later 1,500");
            assert_still(&mut h);
            keys(&mut h, &[Key::ArrowRight]);
            run(&mut h, 900.);
            fit(&mut h);
            node(&mut h, "Try again");
            assert!(find(&mut h, "Later 1,500").is_none());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert_still(&mut h);
            assistive_press(&mut h, "Try again");
            run(&mut h, 900.);
            fit(&mut h);
            node(&mut h, "Monthly loans");
            node(&mut h, "Later 18,000");
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            click_on(&mut h, "Copy table");
            let csv = h.widget.clipboard.as_deref().unwrap();
            assert!(csv.contains("Grove,18000,") && !csv.contains("Harbor"));
            node(&mut h, "Copied");
            run(&mut h, 2400.);
            assert_still(&mut h);
            node(&mut h, "Copy table");
        }
    }
}

#[test]
fn changing_range_again_before_the_load_finishes_uses_the_last_choice() {
    let mut h = host(report::new(MemoryClipboard::new()));
    click_on(&mut h, "Year");
    click_on(&mut h, "Week");
    run(&mut h, 900.);
    fit(&mut h);
    node(&mut h, "Daily loans");
    assert!(find(&mut h, "Try again").is_none());
    assert_still(&mut h);
}

#[test]
fn the_last_switch_clears_the_other_charts_and_disables_copy() {
    let mut h = host(report::new(MemoryClipboard::with_text("untouched")));
    let switches: Vec<_> = h
        .accessibility_tree()
        .iter()
        .filter(|n| n.access_role == AccessRole::Checkbox)
        .map(|n| n.id)
        .collect();
    for &id in &switches {
        h.perform_accessibility_action(id, &rusty_gui::AccessAction::Press);
        fit(&mut h);
    }
    node(&mut h, "Choose a branch");
    assert!(find(&mut h, "Daily loans").is_none());
    click_on(&mut h, "Copy table");
    assert_eq!(h.widget.clipboard.as_deref(), Some("untouched"));
    h.perform_accessibility_action(switches[0], &rusty_gui::AccessAction::Press);
    fit(&mut h);
    node(&mut h, "Daily loans");
    node(&mut h, "Actual 420");
}
