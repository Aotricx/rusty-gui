//! A readout follows reported values even if a reset passes while offline.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[test]
fn elapsed_and_stale_reports_keep_the_last_usage() {
    let mut quota = QuotaWindow::new("Daily")
        .with_unit("requests")
        .with_thresholds(0.5, 0.8);
    quota.set_usage(60, Some(100));
    let mut h = HeadlessHost::new(quota, Theme::default_dark(), 320, 300, 2., true);
    for (state, word) in [
        (ResetState::Stale, "Stale"),
        (ResetState::Elapsed, "Elapsed"),
    ] {
        h.widget.set_reset("16:00 · today", state);
        let tree = h.accessibility_tree();
        let summary = tree
            .find_by_name("Daily")
            .unwrap()
            .description
            .as_deref()
            .unwrap();
        for part in [word, "16:00", "60%", "40 requests left", "Warning"] {
            assert!(summary.contains(part), "{summary}");
        }
        assert!(!h.widget.wants_tick());
    }
    h.widget.set_usage(5, Some(100));
    h.widget.set_reset("Tomorrow", ResetState::Current);
    let tree = h.accessibility_tree();
    let summary = tree
        .find_by_name("Daily")
        .unwrap()
        .description
        .as_deref()
        .unwrap();
    assert!(summary.contains("95 requests left") && !summary.contains("Elapsed"));
}

#[test]
fn unavailable_zero_and_exhausted_limits_are_distinct() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            for (total, word) in [
                (None, "Limit unknown"),
                (Some(0), "Zero limit"),
                (Some(3), "Critical"),
            ] {
                let mut quota = QuotaWindow::new("Weekly").with_unit("requests");
                quota.set_usage(7, total);
                let mut h = HeadlessHost::new(quota, theme.clone(), width, 400, 2., compact);
                let tree = h.accessibility_tree();
                let summary = tree
                    .find_by_name("Weekly")
                    .unwrap()
                    .description
                    .as_deref()
                    .unwrap();
                assert!(
                    summary.contains(word) && summary.contains("Reset unavailable"),
                    "{summary}"
                );
                h.widget
                    .set_reset("Long date ".repeat(24), ResetState::Current);
                assert!(h.audit().is_empty(), "{:?}", h.audit());
            }
        }
    }
}
