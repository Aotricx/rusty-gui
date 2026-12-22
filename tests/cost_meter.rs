//! Behavior, accessibility and geometry of `CostMeter`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::AccessAction;
use rusty_gui::prelude::*;
use support::*;

fn meter(limit: f64) -> CostMeter {
    CostMeter::new("Spend in December", limit)
        .with_days(vec![2., 3., 2.5, 4., 3., 2., 3.5, 4., 5., 3.], 30)
        .with_day_labels((1..=30).map(|d| format!("Dec {d}")).collect())
        .with_part("Atlas Large", 21.4)
        .with_part("Swift", 7.6)
        .with_part("Search", 3.)
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("on track", || meter(150.));
    audit_all("will pass", || meter(60.));
    audit_all("over", || meter(20.).with_stop_at_limit(true));
    audit_all("empty", || CostMeter::new("Spend", 50.));
    audit_all("no limit", || {
        CostMeter::new("Spend", 0.).with_days(vec![1.], 30)
    });
    audit_all("extreme", || {
        CostMeter::new("m".repeat(900), f64::INFINITY)
            .with_days(vec![f64::NAN, -4., 1e300, f64::INFINITY], 100_000)
            .with_part("p".repeat(900), 1e300)
            .with_part("", f64::NAN)
    });
}

#[test]
fn the_outlook_follows_the_last_days() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    // 32 spent in ten days, 24.5 in the last seven: 3.5 a day for twenty days.
    match meter(150.).outlook() {
        CostOutlook::OnTrack { expected } => assert!(near(expected, 102.), "{expected}"),
        other => panic!("{other:?}"),
    }
    // 28 are left, which is eight days at 3.5.
    match meter(60.).outlook() {
        CostOutlook::WillPass { expected, in_days } => {
            assert!(near(expected, 102.));
            assert_eq!(in_days, 8);
        }
        other => panic!("{other:?}"),
    }
    match meter(20.).outlook() {
        CostOutlook::Over { by } => assert!(near(by, 12.)),
        other => panic!("{other:?}"),
    }
    assert_eq!(CostMeter::new("Spend", 50.).outlook(), CostOutlook::Unknown);
}

#[test]
fn the_state_is_said_in_words() {
    for (limit, words) in [
        (150., "On track. About $102.00 by Dec 30"),
        (60., "At this pace the limit is reached on Dec 18"),
        (20., "$12.00 over the limit"),
    ] {
        let mut h = host(meter(limit));
        assert!(
            find(&mut h, words).is_some(),
            "{words}: {:?}",
            names(&mut h)
        );
    }
}

#[test]
fn days_are_read_one_by_one() {
    let mut h = host(meter(60.));
    let chart = node(&mut h, "Spend by day");
    assert!(
        chart
            .value
            .as_ref()
            .is_some_and(|v| v.display().contains("Dec 10: $3.00, $32.00 so far")),
        "{:?}",
        chart.value
    );
    focus(&mut h);
    keys(&mut h, &[Key::ArrowLeft]);
    assert_eq!(h.widget.day(), Some(8));
    let v = reading(&mut h);
    assert!(v.contains("Dec 9: $5.00, $29.00 so far"), "{v}");
    keys(&mut h, &[Key::End]);
    let v = reading(&mut h);
    assert!(v.contains("Dec 30: about $102.00 expected"), "{v}");
    let id = node(&mut h, "Spend by day").id;
    h.perform_accessibility_action(id, &AccessAction::Decrement);
    assert_eq!(h.widget.day(), Some(28));
    let r = node(&mut h, "Spend by day").bounds;
    click(&mut h, Point::new(r.x + 2., r.center().y));
    assert_eq!(h.widget.day(), Some(0));
}

#[test]
fn the_limit_can_be_raised_and_made_hard() {
    let mut h = host(meter(60.));
    click_on(&mut h, "Change limit");
    assert_eq!(h.widget.take_event(), Some(CostEvent::ChangeLimit));
    click_on(&mut h, "Stop at the limit");
    assert_eq!(h.widget.take_event(), Some(CostEvent::StopAtLimit(true)));
    h.widget.set_limit(200.);
    fit(&mut h);
    assert!(find(&mut h, "On track").is_some());
    assert_still(&mut h);
    assert_gpu(&mut h);
}

fn reading(h: &mut rusty_gui::platform::headless::HeadlessHost<CostMeter>) -> String {
    let value = node(h, "Spend by day").value;
    value.map(|v| v.display()).unwrap_or_default()
}

#[test]
fn nothing_spent_reads_as_plain_zero() {
    let mut h = host(CostMeter::new("June", 100.));
    assert!(drawn(&mut h).iter().any(|(t, _)| t == "$0.00"));
    assert!(!format!("{:?}{:?}", drawn(&mut h), names(&mut h)).contains("-0"));
}

#[test]
fn the_limit_is_labelled_beside_the_spending_not_under_it() {
    let label = |days: Vec<f64>, limit: f64| {
        let mut h = host(CostMeter::new("June", limit).with_days(days, 30));
        let all = drawn(&mut h);
        all.iter().find(|t| t.0.starts_with("Limit")).unwrap().1
    };
    let middle = DESKTOP as f32 * 0.5;
    assert!(
        label(vec![1.; 4], 100.).x < middle,
        "calm start: on the left"
    );
    assert!(
        label(vec![30., 40., 50.], 100.).x > middle,
        "the line crosses the limit at once: on the right"
    );
}

#[test]
fn new_amounts_keep_the_day_being_read() {
    let mut h = host(meter(100.));
    focus(&mut h);
    keys(&mut h, &[Key::Tab]);
    h.widget.set_days(vec![1.; 9], 30);
    assert_eq!(h.widget.day(), Some(8), "nobody reads a day yet");
    let mut m = CostMeter::new("Spend", 100.).with_days(vec![1.; 9], 30);
    m = read_back(m, 3);
    m.set_days(vec![1.; 10], 30);
    assert_eq!(m.day(), Some(5));
    m.set_days(vec![1.; 2], 3);
    assert_eq!(m.day(), Some(2), "the last day there is");
    m.set_days(vec![], 0);
    assert_eq!(m.day(), None);
}
/// Walks back `n` days with the keyboard.
fn read_back(m: CostMeter, n: usize) -> CostMeter {
    let mut h = host(m);
    let chart = h
        .accessibility_tree()
        .iter()
        .find(|c| c.access_role == rusty_gui::AccessRole::Slider)
        .map(|c| c.id);
    if let Some(id) = chart {
        h.perform_accessibility_action(id, &rusty_gui::AccessAction::Focus);
    }
    keys(&mut h, &vec![Key::ArrowLeft; n]);
    h.widget
}
