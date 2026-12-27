//! Availability is independent per person, with explicit missing data.
#[path = "schedule/input.rs"]
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
use schedule::*;

fn sample() -> Vec<BusyRow> {
    vec![
        BusyRow::new("a", "Ada Lovelace").with_busy([
            (410, 540),
            (500, 600),
            (650, 750),
            (900, 960),
        ]),
        BusyRow::new("b", "Grace Hopper").with_status(BusyStatus::Failed),
        BusyRow::new("c", "Lin").with_busy([]),
        BusyRow::new("d", "長い名前 → ".repeat(120)),
        BusyRow::new("e", "Alex").with_status(BusyStatus::Pending),
    ]
}
#[test]
fn clipped_ranges_and_distinct_missing_states_survive_refresh() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut w = BusyRows::new(480..720);
            w.set_rows(sample());
            let mut h = HeadlessHost::new(
                w,
                theme.clone(),
                if compact { 320 } else { 760 },
                620,
                2.,
                compact,
            );
            let n = h.layout();
            check(&mut h);
            assert_eq!(n.children.len(), 5);
            for (row, status) in n
                .children
                .iter()
                .zip(["Busy", "Failed", "Free", "Unknown", "Pending"])
            {
                assert!(row.label.contains(status), "{}", row.label)
            }
            assert!(
                h.perform_accessibility_action(n.children[0].id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(h.widget.take_person().as_deref(), Some("a"));
            assert_eq!(h.widget.active_interval(), Some(480..600));
            key(&mut h, Key::ArrowRight);
            assert_eq!(h.widget.active_interval(), Some(650..720));
            let id = n.children[0].id;
            let mut rows = sample();
            rows.reverse();
            h.widget.set_rows(rows);
            assert_eq!(h.widget.focused_person(), Some("a"));
            let n = h.layout();
            check(&mut h);
            assert_eq!(n.children.last().unwrap().id, id);
            tap(&mut h, n.children[1].bounds.center(), compact);
            assert_eq!(h.widget.take_person().as_deref(), Some("d"));
            assert_eq!(h.widget.active_interval(), None);
        }
    }
}
#[test]
fn keyboard_reaches_the_last_of_a_hundred_thousand_without_laying_out_hidden_rows() {
    let mut h = HeadlessHost::new(
        BusyRows::new(480..1020),
        Theme::default_light(),
        390,
        520,
        2.,
        true,
    );
    check(&mut h);
    h.widget.set_rows(
        (0..100_000)
            .map(|i| BusyRow::new(i.to_string(), "Guest"))
            .collect(),
    );
    h.layout();
    key(&mut h, Key::Tab);
    key(&mut h, Key::End);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.take_person().as_deref(), Some("99999"));
    assert!(h.layout().children.len() < 15);
    check(&mut h);
}

#[test]
fn calendar_controls_fit_compact_density_independently_of_input_mode() {
    let d = SimpleDate::new(2026, 4, 15).unwrap();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = ThemeSelection {
            mode,
            density: Density::Compact,
            ..Default::default()
        }
        .build_theme();
        for compact in [true, false] {
            let width = if compact { 320 } else { 960 };
            let mut guests = BusyRows::new(480..780);
            guests.set_rows(sample());
            let mut month = EventMonth::new(d);
            let mut grid = TimeGrid::new((0..7).map(|i| d.add_days(i)));
            let events = vec![
                DaySegment::new("a", d, 480, 540)
                    .unwrap()
                    .with_title("Review"),
            ];
            month.set_segments(events.clone());
            grid.set_segments(events);
            let widgets: Vec<Box<dyn Widget>> = vec![
                Box::new(guests),
                Box::new(month),
                Box::new(grid),
                Box::new(TimeField::new((*locale::current()).clone())),
            ];
            for widget in widgets {
                let mut h = HeadlessHost::new(widget, theme.clone(), width, 800, 2., compact)
                    .with_padding(Insets::ZERO);
                assert!(!h.layout().children.is_empty());
                check(&mut h);
            }
        }
    }
}

#[test]
fn reading_the_next_page_button_does_not_turn_the_page() {
    let mut w = BusyRows::new(480..720);
    w.set_rows(sample());
    let mut h = HeadlessHost::new(w, Theme::default_dark(), 320, 240, 2., true);
    let next = h
        .layout()
        .children
        .into_iter()
        .find(|n| n.label == "Next guests")
        .unwrap();
    h.perform_accessibility_action(next.id, &AccessAction::Focus);
    assert_eq!(h.widget.focused_person(), Some("a"));
    h.perform_accessibility_action(next.id, &AccessAction::Press);
    assert_ne!(h.widget.focused_person(), Some("a"));
    assert_eq!(h.widget.take_person(), None);
}

#[test]
fn an_incomplete_answer_marks_unknown_gaps_and_keeps_the_confirmed_interval() {
    let mut rows = BusyRows::new(480..720);
    rows.set_rows(vec![
        BusyRow::new("a", "Ada").with_busy([(540, 600), (690, 660)]),
    ]);
    let mut h = HeadlessHost::new(rows, Theme::default_light(), 320, 160, 2., true);
    let row = &h.layout().children[0];
    let tree = h.accessibility_tree();
    assert!(
        tree.find(row.id)
            .unwrap()
            .label
            .to_lowercase()
            .contains("unknown")
    );
    tap(&mut h, row.bounds.center(), true);
    assert_eq!(h.widget.active_interval(), Some(540..600));
    check(&mut h);
}
