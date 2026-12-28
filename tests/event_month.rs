//! Pointer, keyboard, touch and accessibility for an actionable month.
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
use schedule::*;

fn sample() -> EventMonth {
    let mut m = EventMonth::new(date());
    let mut rows = vec![
        DaySegment::all_day("a", date())
            .unwrap()
            .with_title("Holiday"),
    ];
    for i in 1..4 {
        rows.push(
            DaySegment::new(i.to_string(), date(), 540, 570)
                .unwrap()
                .with_state(SegmentState::Declined)
                .with_title("é → ".repeat(60)),
        );
    }
    m.set_segments(rows);
    m
}
#[test]
fn chips_and_more_have_separate_targets_and_accessible_names() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut h = HeadlessHost::new(sample(), theme, 1120, 940, 2., false);
        let n = h.layout();
        check(&mut h);
        let chip = n
            .children
            .iter()
            .find(|c| c.label.contains("Holiday"))
            .unwrap();
        let second = n
            .children
            .iter()
            .find(|c| c.label.contains("Declined"))
            .unwrap();
        assert!(
            second
                .label
                .contains(&locale::current().time_range(540, 570))
        );
        let overflow = n
            .children
            .iter()
            .find(|c| c.label.contains("more"))
            .unwrap();
        assert!(
            h.perform_accessibility_action(chip.id, &AccessAction::Press)
                .handled
        );
        assert_eq!(
            h.widget.take_action(),
            Some(MonthAction::Open("a".into(), date()))
        );
        tap(&mut h, Point::new(second.bounds.x, second.bounds.y), false);
        assert_eq!(
            h.widget.take_action(),
            Some(MonthAction::Open("1".into(), date()))
        );
        tap(&mut h, overflow.bounds.center(), false);
        assert_eq!(h.widget.take_action(), Some(MonthAction::More(date(), 1)));
    }
}
#[test]
fn arrows_cross_months_and_tab_visits_only_the_selected_days_actions() {
    let mut h = HeadlessHost::new(sample(), Theme::default_dark(), 1100, 940, 2., false);
    key(&mut h, Key::Tab);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(h.widget.cursor(), date().add_days(-1));
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_action(),
        Some(MonthAction::Create(date().add_days(-1)))
    );
    key(&mut h, Key::ArrowRight);
    key(&mut h, Key::Tab);
    assert_eq!(h.widget.focused_key(), Some("a"));
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_action(),
        Some(MonthAction::Open("a".into(), date()))
    );
}
#[test]
fn phone_tap_selects_before_creating_and_exposes_the_days_list() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for w in [320, 390] {
            let mut h = HeadlessHost::new(sample(), theme.clone(), w, 780, 2., true)
                .with_padding(Insets::ZERO);
            let n = h.layout();
            assert!(n.children.iter().any(|r| r.label.contains("Holiday")));
            let d = date().add_days(1);
            let next = n
                .children
                .iter()
                .find(|r| r.label == locale::current().full_date(d))
                .unwrap();
            tap(&mut h, next.bounds.center(), true);
            assert_eq!(h.widget.cursor(), d);
            assert_eq!(h.widget.take_action(), None);
            check(&mut h);
            let add = h
                .layout()
                .children
                .into_iter()
                .find(|r| r.label.starts_with("New event"))
                .unwrap();
            tap(&mut h, add.bounds.center(), true);
            assert_eq!(h.widget.take_action(), Some(MonthAction::Create(d)));
        }
    }
}

#[test]
fn a_phone_with_page_margins_keeps_the_month_and_day_actions() {
    let mut h = HeadlessHost::new(sample(), Theme::default_light(), 320, 640, 2., true);
    let n = h.layout();
    assert!(n.children.iter().any(|a| a.label.starts_with("New event")));
    assert!(n.children.iter().any(|a| a.label.contains("more")));
    assert!(n.children.len() >= 46);
    check(&mut h);
}

#[test]
fn the_selected_days_actions_leave_room_on_both_sides() {
    for width in [320, 390] {
        for scale in [1., 2.] {
            let t = Theme::default_light().with_text_scale(scale);
            let margin = t.spacing.s4;
            let mut h =
                HeadlessHost::new(sample(), t, width, 600, 2., true).with_padding(Insets::ZERO);
            let room = Constraints::loose(Size::new(width as f32, 2000.));
            h.height = (h.widget.measure(room, &h.context()).height
                - h.context().control_height()
                - h.context().theme.control_heights.sm) as u32;
            let n = h.layout();
            for label in ["New event", "Holiday", "more"] {
                let row = n
                    .children
                    .iter()
                    .find(|a| a.label.contains(label))
                    .expect(label);
                let r = row.bounds;
                assert!(
                    r.x >= margin && r.right() <= width as f32 - margin,
                    "{label} {r:?}"
                );
            }
            check(&mut h);
        }
    }
}
