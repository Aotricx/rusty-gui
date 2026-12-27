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
                    assert!(empty.accessibility_tree().iter().any(|n| n.access_role
                        == AccessRole::Status
                        && n.label.contains("No data")));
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
                        "missing cell {expected}"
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
        |n| {
            SeriesChart::goals(
                "Results",
                (0..n).map(|i| (format!("Row {i}"), 42., Some(65.))),
            )
        },
        "Goal 65",
    );
}

#[test]
fn last_of_a_hundred_thousand_is_reachable_without_building_a_hundred_thousand_rows() {
    let mut h = HeadlessHost::new(
        SeriesChart::goals("Goals", (0..100_000).map(|i| ("Day", i as f64, Some(500.)))),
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
    assert!(tree.iter().any(|n| n.label == "Actual 99,999"));
}

#[test]
fn largest_shortfall_first_preserves_sources_and_optional_goals() {
    let chart = SeriesChart::goals(
        "Weight",
        [
            ("No goal", 1234.567, None),
            ("Met", 100., Some(95.)),
            ("Behind", 0.1 + 0.2, Some(27.3)),
        ],
    )
    .most_behind_first()
    .with_separators('.', ',')
    .with_unit("kg");
    let mut h = HeadlessHost::new(chart, Theme::default_light(), 320, 480, 2., true);
    assert_eq!(h.widget.active(), None);
    let tree = h.accessibility_tree();
    assert!(
        tree.iter()
            .any(|n| n.place == Some((1, 3)) && n.label == "Behind")
    );
    for label in [
        "Actual 1.234,57 kg",
        "Actual 0,3 kg",
        "27 kg to go",
        "Goal reached",
    ] {
        assert!(tree.iter().any(|n| n.label == label), "{label}");
    }
    h.focused = Some(h.widget.id());
    h.press_key(Key::Home);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_pressed(), Some(2));
}

#[test]
fn local_numbers_follow_the_current_region() {
    let _scope = locale::scoped(locale::Formats::for_tag("de-DE"));
    let mut h = HeadlessHost::new(
        SeriesChart::goals("Loans", [("May", 12345.6, None)]),
        Theme::default_dark(),
        320,
        400,
        2.,
        true,
    );
    assert!(
        h.accessibility_tree()
            .find_by_name("Actual 12.345,6")
            .is_some()
    );
}

#[test]
fn funnel_reports_conversion_and_step_losses() {
    inspect(
        |n| {
            SeriesChart::funnel(
                "Results",
                (0..n).map(|i| ("Step", if i == 0 { 200 } else { 75 })),
            )
        },
        "Share of start 38%",
    );
}

#[test]
fn periods_show_signed_change_across_zero() {
    inspect(
        |n| {
            SeriesChart::periods(
                "Results",
                ["May", "June"],
                (0..n).map(|_| ("North", 25., -15.)),
            )
        },
        "Change −40",
    );
}

#[test]
fn one_small_share_sets_precision_for_every_stage() {
    let mut h = HeadlessHost::new(
        SeriesChart::funnel("Steps", [("A", 200), ("B", 75), ("C", 1)]).with_separators('.', ','),
        Theme::default_dark(),
        320,
        450,
        2.,
        true,
    );
    let tree = h.accessibility_tree();
    for s in ["100,0", "37,5", "0,5"] {
        assert!(tree.find_by_name(&format!("Share of start {s}%")).is_some());
    }
}

#[test]
fn sparklines_read_the_same_sample_together() {
    inspect(
        |n| SeriesChart::trends("Results", (0..n).map(|_| ("Peak", vec![1., 2., 3.]))),
        "Value 3",
    );
    let mut h = hand::Hand::new(SeriesChart::trends(
        "Daily",
        [("A", vec![1., 2., 3.]), ("B", vec![7., 8., 9.])],
    ));
    h.tap(h.host.widget.row_bounds(0).unwrap().center());
    assert_eq!(h.host.widget.sample(), Some(1));
    assert!(
        h.host
            .accessibility_tree()
            .find_by_name("Value 8")
            .is_some()
    );
    h.host.focused = Some(h.host.widget.id());
    h.host.press_key(Key::ArrowLeft);
    assert!(
        h.host
            .accessibility_tree()
            .find_by_name("Value 7")
            .is_some()
    );
}

#[test]
fn a_long_series_keeps_every_sample_for_the_cursor() {
    let mut h = hand::Hand::new(SeriesChart::trends(
        "Daily",
        [("A", (0..100_000).map(f64::from).collect())],
    ));
    h.host.render();
    h.host.focused = Some(h.host.widget.id());
    h.host.press_key(Key::ArrowLeft);
    assert_eq!(h.host.widget.sample(), Some(99998));
}

#[test]
fn one_header_names_the_shared_hour_and_resets_on_leave() {
    let mut h = hand::Hand::new(
        SeriesChart::trends("Visits", [("Hall", vec![5., 9.])]).with_positions(["Noon", "1 PM"]),
    );
    assert_eq!(
        h.host.accessibility_tree().root.description.as_deref(),
        Some("1 PM")
    );
    h.host.focused = Some(h.host.widget.id());
    h.host.press_key(Key::ArrowLeft);
    assert_eq!(
        h.host.accessibility_tree().root.description.as_deref(),
        Some("Noon")
    );
    h.host.dispatch(&Event::FocusLost);
    assert_eq!(h.host.widget.sample(), Some(1));
}

#[test]
fn flows_name_both_groups_and_the_amount() {
    inspect(
        |n| SeriesChart::flows("Results", (0..n).map(|i| ("Bay", format!("Pier {i}"), 12.))),
        "From Bay",
    );
}

#[test]
fn boxes_interpolate_quartiles_after_ignoring_missing_samples() {
    inspect(
        |n| {
            SeriesChart::box_plot(
                "Results",
                (0..n).map(|_| ("Pier", vec![90., 30., 10., f64::NAN, 40.])),
            )
        },
        "Lower quartile 25",
    );
}

#[test]
fn show_all_reveals_smaller_routes_without_losing_input_indices() {
    let mut h = hand::Hand::new(SeriesChart::flows(
        "Trips",
        (0..12).map(|i| ("Bay", format!("Pier {i}"), i as f64)),
    ));
    let tree = h.host.accessibility_tree();
    let button = tree.find_by_name("Show all").unwrap();
    assert!(h.host.widget.row_bounds(0).is_none());
    h.tap(h.host.widget.row_bounds(11).unwrap().center());
    assert_eq!(h.host.widget.take_pressed(), Some(11));
    h.tap(button.bounds.center());
    assert!(
        h.host
            .accessibility_tree()
            .find_by_name("Show all")
            .is_none()
    );
    h.host.focused = Some(h.host.widget.id());
    h.host.press_key(Key::End);
    assert_eq!(h.host.widget.active(), Some(0));
}

#[test]
fn waterfall_keeps_a_running_balance_through_decreases() {
    inspect(
        |n| SeriesChart::waterfall("Results", 30., (0..n).map(|_| ("Out", -20.))),
        "Balance −10",
    );
}

#[test]
fn pressing_a_rounded_value_reveals_the_full_measurement() {
    for t in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(
                SeriesChart::goals("Raised", [("Bay", 12345.678, Some(15000.))])
                    .with_format(|_| "12k".to_string()),
                t.clone(),
                320,
                300,
                2.,
                compact,
            );
            h.layout();
            let pos = h.widget.row_bounds(0).unwrap().center();
            h.dispatch(&Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            });
            assert!(h.audit().is_empty());
            assert!(h.accessibility_tree().iter().any(|n|n.access_role==AccessRole::Tooltip&&n.label.contains("12,345.678")));
            h.focused = Some(h.widget.id());
            h.press_key(Key::Escape);
            assert!(
                !h.accessibility_tree()
                    .iter()
                    .any(|n| n.access_role == AccessRole::Tooltip)
            );
            // The reader hears what the hint shows, on the only and last row too.
            let row = |h: &mut HeadlessHost<SeriesChart>| {
                let tree = h.accessibility_tree();
                let mut rows = tree.iter().filter(|n| n.access_role == AccessRole::Row);
                format!("{:?}", rows.next().expect("row").value)
            };
            let short = row(&mut h);
            assert!(
                short.contains("12k") && !short.contains("12,345"),
                "{short}"
            );
            h.press_key(Key::ArrowDown);
            assert!(row(&mut h).contains("12,345.678"));
        }
    }
}

#[test]
fn legend_switches_a_series_without_changing_sibling_indices() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let chart = SeriesChart::trends(
                "Visits",
                [("Bay", vec![42., 17.]), ("Hill", vec![18., 24.])],
            )
            .with_legend();
            let mut host = HeadlessHost::new(chart, theme.clone(), 320, 360, 2., compact);
            assert!(host.audit().is_empty());
            let tree = host.accessibility_tree();
            let toggle = tree
                .iter()
                .find(|n| n.access_role == AccessRole::Checkbox && n.label == "Bay")
                .unwrap();
            let mut h = hand::Hand {
                host,
                at: Point::ZERO,
                now: 1000,
            };
            h.tap(toggle.bounds.center());
            assert!(!h.host.widget.series_visible(0));
            assert!(
                h.host
                    .accessibility_tree()
                    .find_by_name("Value 17")
                    .is_none()
            );
            h.host.focused = Some(h.host.widget.id());
            h.host.press_key(Key::Character(' '));
            assert!(h.host.widget.series_visible(0));
            h.host
                .perform_accessibility_action(toggle.id, &AccessAction::Press);
            assert!(!h.host.widget.series_visible(0));
            h.click(h.host.widget.row_bounds(1).unwrap().center());
            assert_eq!(h.host.widget.take_pressed(), Some(1));
        }
    }
}

#[test]
fn csv_keeps_the_shown_page_order_and_escapes_names() {
    let rows = (0..30).map(|i| {
        (
            if i == 0 {
                "Bay, \"A\"".to_owned()
            } else {
                format!("Row {i}")
            },
            12345.678,
            Some(20000.),
        )
    });
    let mut h = hand::Hand::new(
        SeriesChart::goals("Raised", rows)
            .with_legend()
            .with_format(|_| "12k".into()),
    );
    let tree = h.host.accessibility_tree();
    let toggle = tree
        .iter()
        .find(|n| n.access_role == AccessRole::Checkbox && n.label == "Row 1")
        .unwrap();
    h.tap(toggle.bounds.center());
    let csv = h.host.widget.shown_csv();
    assert!(csv.starts_with("Name,Actual,Goal,Status\r\n\"Bay, \"\"A\"\"\",12345.678,20000,"));
    assert!(!csv.contains("Row 1,") && !csv.contains("Row 29,"));
    h.host.focused = Some(h.host.widget.id());
    h.host.press_key(Key::End);
    h.host.layout();
    assert!(h.host.widget.shown_csv().contains("Row 29,"));
}

#[test]
fn loading_failure_and_empty_hide_old_values_until_they_are_ready() {
    for mut theme in [Theme::default_dark(), Theme::default_light()] {
        theme.motion.reduced = true;
        for compact in [false, true] {
            let mut h = HeadlessHost::new(
                SeriesChart::goals("Loans", [("Branch", 24., Some(60.))]),
                theme.clone(),
                320,
                300,
                2.,
                compact,
            );
            h.layout();
            h.focused = Some(h.widget.id());
            h.press_key(Key::Enter);
            let row = h.widget.row_bounds(0).unwrap().center();
            for (state, message, role) in [
                (SeriesState::Loading, "Loading", AccessRole::Status),
                (
                    SeriesState::Failed("Offline".into()),
                    "Offline",
                    AccessRole::Alert,
                ),
                (
                    SeriesState::Empty("No loans".into()),
                    "No loans",
                    AccessRole::Status,
                ),
            ] {
                h.widget.set_state(state);
                assert!(h.widget.shown_csv().is_empty());
                assert!(h.audit().is_empty());
                let tree = h.accessibility_tree();
                assert!(tree.iter().any(|n| n.access_role == role
                    && n.live != LivePoliteness::Off
                    && n.label.contains("Loans")
                    && n.label.contains(message)));
                assert!(!tree.iter().any(|n| n.access_role == AccessRole::Tooltip));
                assert!(h.widget.row_bounds(0).is_none());
                assert!(
                    !h.dispatch(&Event::PointerDown {
                        pos: row,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default()
                    })
                    .handled
                );
                assert!(tree.find_by_name("Branch").is_none());
                assert!(!h.press_key(Key::Enter).handled);
                assert_eq!(h.widget.take_pressed(), None);
                assert!(!h.is_tick_armed());
            }
            h.widget.set_state(SeriesState::Ready);
            assert!(h.accessibility_tree().find_by_name("Branch").is_some());
        }
    }
}

#[test]
fn a_refresh_during_a_touch_cancels_activation_and_keeps_the_legend() {
    let chart = SeriesChart::trends(
        "Arrivals",
        [("North", vec![2., 5.]), ("East", vec![8., 4.])],
    )
    .with_legend();
    let mut h = hand::Hand::new(chart);
    let tree = h.host.accessibility_tree();
    let toggle = tree
        .iter()
        .find(|n| n.access_role == AccessRole::Checkbox && n.label == "North")
        .unwrap();
    h.tap(toggle.bounds.center());
    let row = h.host.widget.row_bounds(1).unwrap().center();
    h.down(row);
    h.host.widget.set_state(SeriesState::Loading);
    h.host.layout();
    h.host.widget.set_state(SeriesState::Ready);
    h.host.layout();
    h.up();
    assert!(h.host.widget.take_pressed().is_none());
    assert!(!h.host.widget.series_visible(0));
    assert!(h.host.widget.shown_csv().contains("East"));
    h.tap(row);
    assert_eq!(h.host.widget.take_pressed(), Some(1));
}

#[test]
fn a_saved_legend_choice_uses_the_input_index_even_after_sorting() {
    let chart = SeriesChart::goals("Loans", [("West", 10., Some(10.)), ("East", 1., Some(5.))])
        .most_behind_first()
        .with_legend();
    let mut h = hand::Hand::new(chart);
    h.host.widget.set_series_visible(0, false);
    assert!(!h.host.widget.series_visible(0));
    let text = h.host.widget.shown_csv();
    assert!(!text.contains("West") && text.contains("East"));
    h.host.widget.set_series_visible(0, true);
    assert!(h.host.widget.shown_csv().contains("West"));
}

/// An app with a title of its own above the chart leaves this one out. The rows move up, and a
/// screen reader still hears what the table is about.
#[test]
fn the_title_can_be_smaller_or_left_out() {
    let theme = Theme::default_light();
    let mount = |change: fn(SeriesChart) -> SeriesChart, height, compact| {
        let rows = (0..9).map(|i| (format!("Team {i}"), 60., Some(80.)));
        let chart = change(SeriesChart::goals("Reviews", rows));
        let mut h = HeadlessHost::new(chart, theme.clone(), 360, height, 1., compact);
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        let tree = h.accessibility_tree();
        assert!(
            tree.iter()
                .any(|n| n.access_role == AccessRole::Table && n.label == "Reviews")
        );
        h.widget.row_bounds(0).expect("first row").y
    };
    for (height, compact) in [(300, false), (300, true), (900, false)] {
        let heading = mount(|c| c, height, compact);
        let small = mount(|c| c.with_title_size(14.), height, compact);
        let none = mount(SeriesChart::without_title, height, compact);
        // The buttons that turn the page keep their height.
        assert!(heading > small && small >= none, "{heading} {small} {none}");
    }
}
