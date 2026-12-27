//! Panel navigation, announcements, geometry and data.

use rusty_gui::{
    AccessAction, platform::headless::HeadlessHost, platform::portable::PortableHost, prelude::*,
};
#[path = "common/finger.rs"]
mod finger;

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
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    exercise(
        [
            Forecast::new("Banks", 7, 14, Sky::Clear),
            Forecast::new("Banks", 15, 12, Sky::Rain),
            Forecast::new("Banks", 22, -2, Sky::Snow),
        ],
        ["14°C", "Rain", "Snow"],
    );
}

#[test]
fn weather_strip_follows_locale_and_reveals_the_last_hour() {
    use rusty_gui::locale::{Formats, scoped};
    let _us = scoped(Formats::for_tag("en-US"));
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [false, true] {
            let mut t = theme.clone();
            t.motion.reduced = touch;
            let mut h = HeadlessHost::new(WeatherPanel::new([]), t, 320, 390, 2., touch);
            assert!(h.audit().is_empty());
            h.widget.set_pages((0..24).map(|i| {
                Forecast::new("Point", i, 14, Sky::PartlyCloudy).with_daylight(310, 1220)
            }));
            let nodes = h.layout().children;
            assert!(nodes[0].label.contains("57°F"));
            assert!(nodes[1].bounds.x - nodes[0].bounds.right() >= 8.);
            assert!(h.audit().is_empty());
            h.press_key(Key::Tab);
            h.press_key(Key::End);
            assert_eq!(h.widget.take_changed(), Some(23));
            assert!(
                h.layout()
                    .children
                    .last()
                    .is_some_and(|n| n.label.contains("11:00 PM"))
            );
            h.press_key(Key::ArrowLeft);
            assert_eq!(h.widget.take_changed(), Some(22));
            let pos = nodes[0].bounds.center();
            assert!(
                h.dispatch(&Event::Scroll {
                    pos,
                    delta_x: -110.,
                    delta_y: 0.,
                    modifiers: Modifiers::default()
                })
                .handled
            );
            let prior = h.layout().children[0].id;
            let event = |phase, pos| Event::Touch { id: 3, phase, pos };
            let end = nodes[2].bounds.center();
            for (phase, p) in [
                (TouchPhase::Started, pos),
                (TouchPhase::Moved, end),
                (TouchPhase::Ended, end),
            ] {
                h.dispatch(&event(phase, p));
            }
            assert_ne!(h.layout().children[0].id, prior);
            assert_eq!(h.widget.take_changed(), None);
            let new = h.layout().children[1].id;
            assert!(
                h.perform_accessibility_action(new, &AccessAction::Press)
                    .handled
            );
            assert!(h.widget.take_changed().is_some());
            assert!(!h.is_tick_armed());
            let _gb = scoped(Formats::for_tag("en-GB"));
            assert!(h.layout().children[0].label.contains("14°C"));
        }
    }
}

#[test]
fn clocks_resolve_a_single_instant_across_midnight() {
    use rusty_gui::civil::TimeZone;
    let places =
        [-18000, 0, 19800].map(|offset| LocalClock::new("Rill", &TimeZone::fixed(offset), 0));
    assert_eq!(places[0].local().day, 31);
    assert_eq!(places[2].local().minute, 30);
    exercise(places, ["UTC-05:00", "UTC+00:00", "UTC+05:30"]);
}

#[test]
fn compare_clocks_with_custom_calling_hours() {
    use rusty_gui::civil::TimeZone;
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [false, true] {
            let mut t = theme.clone();
            t.motion.reduced = touch;
            let mut h = HeadlessHost::new(
                WorldClock::new([]),
                t,
                if touch { 320 } else { 560 },
                420,
                2.,
                touch,
            );
            assert!(h.audit().is_empty());
            let clocks = [("Aster", 0), ("Tor", 19800), ("Glen", -18000)].map(|(name, offset)| {
                LocalClock::new(name, &TimeZone::fixed(offset), 0).with_call_window(1320, 120)
            });
            assert!(clocks[0].can_call());
            assert!(!clocks[1].can_call());
            h.widget.set_pages(clocks);
            assert!(h.audit().is_empty());
            let rows = h.layout().children;
            assert_eq!(rows.len(), 3);
            assert!(rows[2].bounds.y - rows[1].bounds.bottom() >= 8.);
            assert!(
                h.accessibility_tree()
                    .find(rows[0].id)
                    .is_some_and(|n| n.label.contains("Call hours"))
            );
            h.press_key(Key::Tab);
            h.press_key(Key::ArrowDown);
            assert_eq!(h.widget.take_changed(), Some(1));
            let pos = rows[2].bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            let kind = if touch {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            };
            for e in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(&e, PointerInfo::new(1, kind));
            }
            assert_eq!(h.widget.take_changed(), Some(2));
            h.widget.set_instant(18_000);
            assert!(h.widget.current().is_some_and(LocalClock::can_call));
            assert!(!h.is_tick_armed());
        }
    }
}

#[test]
fn daylight_handles_a_sunset_after_midnight() {
    let days = [
        SunDay::new("Camp", 360, 1080, 720),
        SunDay::new("North", 240, 60, 30),
        SunDay::new("Bay", 390, 1140, 1250),
    ];
    assert!(days[0].detail().contains("Now "));
    assert_eq!(SunDay::new("Sunday", 345, 1190, None).detail(), "Sunday");
    assert_eq!(days[1].duration_minutes(), 1260);
    assert!(days[1].is_daylight());
    assert!(!days[2].is_daylight());
    exercise(days, ["12h 00m", "21h 00m", "12h 30m"]);
}

#[test]
fn tide_turns_show_the_incoming_or_outgoing_water() {
    let readings = [
        TideLeg::new("Sandbar", 180, 20, 552, 340),
        TideLeg::new("Quay", 610, 328, 973, -30),
        TideLeg::new("Reef", 1310, 50, 259, 218),
    ];
    assert_eq!(readings[2].duration_minutes(), 389);
    exercise(readings, ["Rising", "−0.30 m", "2.18 m"]);
}

#[test]
fn habits_grow_one_plant_per_day_and_count_the_streak() {
    let week = HabitWeek::new("Stretch", [10, 0, 5, 0, 1, 10, 14], 10);
    assert_eq!(week.streak(), 2);
    assert_eq!(week.completed(), 3);
    exercise(
        [
            week,
            HabitWeek::new("Read", [0; 7], 15),
            HabitWeek::new("Walk", [1; 7], 1),
        ],
        ["3 of 7", "0 of 7", "7 of 7"],
    );
}

#[test]
fn todays_seed_does_not_end_a_streak_or_sound_like_a_missed_day() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let week = HabitWeek::new("Reading", [24, 9, 0, 16, 21, 18, 0], 15)
        .with_unit("min")
        .through_today();
    assert_eq!(week.streak(), 3);
    assert!(week.detail().contains("Goal 15 min"));
    let description = week.description();
    assert!(description.contains("Monday 24, Tuesday 9"));
    assert!(description.contains("Sunday 0 (today)"));
}

#[test]
fn chapter_controls_seek_the_existing_waveform_and_follow_scrubbing() {
    use std::time::Duration;
    let sec = Duration::from_secs;
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [false, true] {
            let mut t = theme.clone();
            t.motion.reduced = touch;
            let track = || SoundTrack::new(vec![0.5; 100], sec(300));
            let mut empty = HeadlessHost::new(
                track().with_chapters("Story", []),
                t.clone(),
                320,
                390,
                2.,
                touch,
            );
            assert!(empty.audit().is_empty());
            assert_eq!(empty.widget.chapter(), None);
            let player = track().with_chapters(
                "Story",
                [
                    Chapter::new(sec(0), "Beginning"),
                    Chapter::new(sec(120), "A surprise"),
                    Chapter::new(sec(200), "Home"),
                ],
            );
            let mut h = HeadlessHost::new(player, t, if touch { 320 } else { 560 }, 390, 2., touch);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:?}");
            let tree = h.accessibility_tree();
            let next = tree
                .find_by_name("Next chapter")
                .unwrap_or_else(|| panic!("missing chapter button"));
            let pos = next.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for e in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(
                    &e,
                    PointerInfo::new(
                        0,
                        if touch {
                            PointerKind::Touch
                        } else {
                            PointerKind::Mouse
                        },
                    ),
                );
            }
            assert_eq!(h.widget.chapter().as_deref(), Some("A surprise"));
            assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Seek(sec(120))));
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Seek(sec(200))));
            h.widget.set_position(sec(30));
            assert_eq!(h.widget.chapter().as_deref(), Some("Beginning"));
            h.press_key(Key::Tab); // Chapter list
            h.press_key(Key::Tab); // Waveform
            h.press_key(Key::End);
            assert_eq!(h.widget.chapter().as_deref(), Some("Home"));
            assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Seek(sec(300))));
            assert!(!h.is_tick_armed());
        }
    }
}

#[test]
fn choose_a_distant_chapter_or_close_without_seeking() -> Result<(), String> {
    use std::time::Duration;
    let sec = Duration::from_secs;
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [false, true] {
            let mut t = theme.clone();
            t.motion.reduced = touch;
            let book = SoundTrack::new(vec![], sec(900)).with_chapters(
                "An orchard",
                (0..30).map(|i| Chapter::new(sec(i * 30), format!("Path {}", i + 1))),
            );
            let mut h = HeadlessHost::new(book, t, if touch { 320 } else { 560 }, 420, 2., touch);
            h.click_on("Choose chapter")?;
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:?}");
            assert!(
                h.accessibility_tree()
                    .iter()
                    .any(|node| node.label.contains("Path 2") && node.label.contains("0:30"))
            );
            if touch {
                let tree = h.accessibility_tree();
                let start = tree
                    .iter()
                    .find(|n| n.label.starts_with("Path 3 "))
                    .ok_or("Missing third row")?
                    .bounds
                    .center();
                let end = Point::new(start.x, start.y - 110.);
                let button = MouseButton::Left;
                let modifiers = Modifiers::default();
                for e in [
                    Event::PointerDown {
                        pos: start,
                        button,
                        modifiers,
                    },
                    Event::PointerMove(end),
                    Event::PointerUp {
                        pos: end,
                        button,
                        modifiers,
                    },
                ] {
                    h.dispatch_pointer(&e, PointerInfo::new(0, PointerKind::Touch));
                }
                assert!(
                    !h.accessibility_tree()
                        .iter()
                        .any(|n| n.label.starts_with("Path 1 "))
                );
            }
            h.press_key(Key::End);
            h.press_key(Key::Escape);
            assert_eq!(h.widget.take_event(), None);
            h.press_key(Key::ArrowDown);
            h.press_key(Key::End);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Seek(sec(870))));
            assert_eq!(h.widget.chapter().as_deref(), Some("Path 30"));
            h.click_on("Choose chapter")?;
            let row = h
                .accessibility_tree()
                .iter()
                .find(|node| node.label.contains("Path 29"))
                .map(|node| node.bounds.center())
                .ok_or("No penultimate chapter")?;
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for event in [
                Event::PointerDown {
                    pos: row,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos: row,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(
                    &event,
                    PointerInfo::new(
                        0,
                        if touch {
                            PointerKind::Touch
                        } else {
                            PointerKind::Mouse
                        },
                    ),
                );
            }
            assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Seek(sec(840))));
            assert!(h.audit().is_empty());
        }
    }
    Ok(())
}

#[test]
fn compare_edits_without_losing_the_divider() -> Result<(), String> {
    use std::sync::Arc;
    let image = Arc::new(
        rusty_gui::scene::ImageData::new(160, 90, vec![255; 160 * 90 * 4]).ok_or("image")?,
    );
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            let mut t = theme.clone();
            t.motion.reduced = compact;
            let width = if compact { 320 } else { 560 };
            let mut empty = HeadlessHost::new(
                PhotoPicker::new(image.clone(), []),
                t.clone(),
                width,
                360,
                2.,
                compact,
            );
            assert!(empty.audit().is_empty());
            assert_eq!(empty.widget.current(), None);
            let picker = PhotoPicker::new(
                image.clone(),
                ["Cool", "Deep", "Velvet", "Gold", "Air", "Mist"]
                    .map(|name| PhotoEdit::new(name, image.clone())),
            );
            let mut h = HeadlessHost::new(picker, t, width, 440, 2., compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            h.press_key(Key::Tab);
            h.press_key(Key::ArrowRight);
            assert!((h.widget.position() - 0.55).abs() < 0.001);
            h.press_key(Key::Tab);
            h.press_key(Key::End);
            assert_eq!(h.widget.take_changed(), Some(5));
            assert_eq!(h.widget.current().as_deref(), Some("Mist"));
            let tree = h.accessibility_tree();
            assert!(tree.find_by_name("Original and Mist").is_some());
            let choice = tree.find_by_name("Deep").ok_or("missing thumbnail")?;
            let pos = choice.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            let device = if compact {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            };
            for end in [Point::new(pos.x, 0.), pos] {
                assert!(
                    h.dispatch_pointer(
                        &Event::PointerDown {
                            pos,
                            button,
                            modifiers
                        },
                        PointerInfo::new(0, device)
                    )
                    .needs_repaint
                );
                h.dispatch_pointer(
                    &Event::PointerUp {
                        pos: end,
                        button,
                        modifiers,
                    },
                    PointerInfo::new(0, device),
                );
                assert_eq!(h.widget.take_changed(), (end == pos).then_some(1));
            }
            assert!((h.widget.position() - 0.55).abs() < 0.001);
            let gold = tree.find_by_name("Gold").ok_or("missing gold")?;
            assert!(
                h.perform_accessibility_action(gold.id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(h.widget.take_changed(), Some(3));
            assert_eq!(h.widget.current().as_deref(), Some("Gold"));
            let slider = tree
                .find_by_name("Original and Mist")
                .ok_or("missing slider")?;
            h.perform_accessibility_action(slider.id, &AccessAction::SetValueNumber(80.));
            assert!((h.widget.position() - 0.8).abs() < 0.001);
            if !compact {
                h.step_tick(500.);
            }
            assert!(!h.is_tick_armed());
        }
    }
    Ok(())
}

#[test]
fn pick_a_window_and_aisle_without_booking_taken_seats() -> Result<(), String> {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            let mut t = theme.clone();
            t.motion.reduced = compact;
            let mut picker = SeatPicker::new(
                "Juniper",
                [["1A", "1B", "1C", "1D"], ["2A", "2B", "", "2D"]],
            )
            .with_party_size(2);
            picker.set_taken(["1B", "2D"]);
            let mut h =
                HeadlessHost::new(picker, t, if compact { 320 } else { 560 }, 380, 2., compact);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:?}");
            h.press_key(Key::Tab);
            h.press_key(Key::Character(' '));
            assert_eq!(h.widget.take_changed(), Some(vec![String::from("1A")]));
            h.press_key(Key::ArrowRight);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.selected(), ["1A", "1C"]);
            let tree = h.accessibility_tree();
            let booked = tree
                .find_by_name("1B, aisle, taken")
                .ok_or("No booked seat")?;
            assert!(
                !h.perform_accessibility_action(booked.id, &AccessAction::Press)
                    .handled
            );
            let window = tree.find_by_name("1A, window").ok_or("No window")?;
            assert!(
                h.perform_accessibility_action(window.id, &AccessAction::Press)
                    .handled
            );
            let pos = tree
                .find_by_name("2B, aisle")
                .ok_or("No aisle")?
                .bounds
                .center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for end in [booked.bounds.center(), pos] {
                let kind = if compact {
                    PointerKind::Touch
                } else {
                    PointerKind::Mouse
                };
                assert!(
                    h.dispatch_pointer(
                        &Event::PointerDown {
                            pos,
                            button,
                            modifiers
                        },
                        PointerInfo::new(1, kind)
                    )
                    .needs_repaint
                );
                h.dispatch_pointer(
                    &Event::PointerUp {
                        pos: end,
                        button,
                        modifiers,
                    },
                    PointerInfo::new(2, kind),
                );
                assert_eq!(h.widget.selected().len(), if end == pos { 2 } else { 1 });
            }
            assert_eq!(h.widget.selected(), ["1C", "2B"]);
            h.widget.set_taken(["1B", "1C", "2D"]);
            assert_eq!(h.widget.take_changed(), Some(vec![String::from("2B")]));
            assert!(h.widget.take_changed().is_none());
            assert!(!h.is_tick_armed());
        }
    }
    Ok(())
}
#[test]
fn no_seats_and_all_taken_leave_no_active_control() {
    for rows in [vec![], vec![["1A", "1B", "1C", "1D"]]] {
        let mut seats = SeatPicker::new("Fern", rows);
        seats.set_taken(["1A", "1B", "1C", "1D"]);
        let mut h = HeadlessHost::new(seats, Theme::default_dark(), 320, 280, 2., true);
        assert!(h.audit().is_empty());
        h.press_key(Key::Tab);
        h.press_key(Key::Enter);
        assert!(h.widget.take_changed().is_none());
        assert!(
            h.accessibility_tree()
                .iter()
                .any(|n| n.label.contains("No seats"))
        );
    }
}

#[test]
fn match_results_name_both_sides_and_ties() {
    let games = [
        MatchScore::new("Final", "Kites", 3, "Finches", 2),
        MatchScore::new("Break", "Sails", 0, "Larks", 0),
        MatchScore::new("Period 3", "Reeds", 51, "Fins", 63),
    ];
    assert_eq!(games[1].leader(), None);
    assert_eq!(games[2].leader(), Some("Fins"));
    exercise(games, ["Kites 3", "Larks 0", "Fins 63"]);
}

#[test]
fn score_breakdown_keeps_the_match_in_view_when_results_change() {
    let results = |last| {
        MatchScore::from_periods(
            "Final",
            "Kites",
            "Finches",
            [("First", 20, 22), ("Second", 15, 13), ("Extra", last, 5)],
        )
    };
    let mut scores = Scoreboard::new([results(3), results(5)]);
    scores.select(1);
    assert_eq!(scores.current().and_then(MatchScore::leader), None);
    scores.set_pages([results(3), results(6)]);
    let score = scores.current().unwrap_or_else(|| panic!("missing result"));
    assert_eq!(score.leader(), Some("Kites"));
    assert_eq!(score.totals(), [41, 40]);
    assert!(score.description().contains("Extra 6 to 5"));
    assert!(scores.take_changed().is_none());
}

#[test]
fn one_live_game_reports_the_supplied_clock_and_needs_no_pager() {
    let live = MatchScore::new("Q3", "Kites", 72, "Finches", 64)
        .with_time_left(std::time::Duration::from_secs(252));
    let mut host = HeadlessHost::new(
        Scoreboard::new([live]),
        Theme::default_light(),
        320,
        340,
        2.,
        true,
    );
    assert!(host.layout().children.is_empty());
    assert!(host.audit().is_empty());
    let tree = host.accessibility_tree();
    assert!(tree.root.label.contains("4:12 left"));
    assert!(!host.is_tick_armed());
}

#[test]
fn together_keeps_a_chosen_seat_and_never_crosses_the_aisle() -> Result<(), String> {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            let mut coach =
                SeatPicker::new("Fern", [["1A", "1B", "1C", "1D"], ["2A", "2B", "", "2D"]])
                    .with_party_size(2)
                    .with_details([("1C", "Plus"), ("2B", "$16")]);
            coach.select(["2B"]);
            let mut t = theme.clone();
            t.motion.reduced = true;
            let mut h =
                HeadlessHost::new(coach, t, if compact { 320 } else { 560 }, 400, 2., compact);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:?}");
            let tree = h.accessibility_tree();
            assert!(tree.find_by_name("2B, aisle, $16").is_some());
            assert!(tree.find_by_name("1C, aisle, Plus").is_some());
            let pair = tree
                .find_by_name("Best 2 together")
                .ok_or("Missing pair shortcut")?;
            if compact {
                assert!(pair.bounds.height >= 44.);
                h.click_on("Best 2 together")?;
            } else {
                h.press_key(Key::Tab);
                h.press_key(Key::Tab);
                h.press_key(Key::Enter);
            }
            assert_eq!(h.widget.selected(), ["2B", "2A"]);
            assert!(h.widget.take_changed().is_some());
            h.widget.set_taken(["2A", "1A", "1D"]);
            h.layout();
            h.perform_accessibility_action(pair.id, &AccessAction::Press);
            assert_eq!(h.widget.selected(), ["2B"]);
            h.widget.set_taken(["2A", "1A"]);
            h.layout();
            assert!(
                h.perform_accessibility_action(pair.id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(h.widget.selected(), ["1C", "1D"]);
            assert!(!h.is_tick_armed());
        }
    }
    Ok(())
}

/// Every word of the heading and detail is painted, none cut short.
fn painted_whole<T: ScenePage + Clone>(pages: [T; 2]) {
    // A phone with a margin, and a small phone with text at twice its size.
    for (width, scale) in [(366., 1.), (320., 2.)] {
        let theme = Theme::default_light().with_text_scale(scale);
        let mut app = PortableHost::new(ScenePanel::new(pages.clone()), theme);
        app.resize(width, 900., 2., true);
        app.frame();
        let at = (0., 0.);
        let phone = finger::Finger { app, now: 0., at };
        let words: Vec<String> = phone.words().into_iter().map(|w| w.0).collect();
        let painted = words.join(" ");
        let painted = painted.split_whitespace().collect::<Vec<_>>().join(" ");
        for text in [pages[0].heading(), pages[0].detail()] {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                painted.contains(&text),
                "{width} at {scale}: {text:?} in {words:?}"
            );
        }
        let mut host = phone.app.host;
        assert!(host.audit().is_empty(), "{:?}", host.audit());
    }
}

#[test]
fn a_panel_wraps_its_words_instead_of_cutting_them() {
    let garden = HabitWeek::new("Reading minutes", [24, 9, 0, 16, 7, 21, 28], 15).with_unit("min");
    painted_whole([garden.clone(), garden]);
    let tide = TideLeg::new("Gull Sound", 430, 42, 815, 326);
    painted_whole([tide.clone(), tide]);
    let day = SunDay::new("Today", 351, 1162, 570);
    painted_whole([day.clone(), day]);
}

/// Three rows of two blocks of six with an aisle between them.
fn hall() -> SeatPicker {
    let row = |letter: &str| {
        let mut places: Vec<String> = (1..=12).map(|n| format!("{letter}{n}")).collect();
        places.insert(6, String::new());
        places
    };
    SeatPicker::new("Screen 2", ["A", "B", "C"].map(row)).with_front("Screen")
}

fn seat(node: &LayoutNode, name: &str) -> Option<Rect> {
    if node.label == name {
        return Some(node.bounds);
    }
    node.children.iter().find_map(|n| seat(n, name))
}

#[test]
fn a_wide_hall_slides_under_a_finger_and_keeps_its_row_letters() -> Result<(), String> {
    let mut phone = finger::Finger::new(hall(), Default::default());
    let at = |phone: &mut finger::Finger<SeatPicker>, name: &str| {
        seat(&phone.app.host.layout(), name).ok_or_else(|| format!("no seat {name}"))
    };
    let letter = |phone: &finger::Finger<SeatPicker>| {
        phone.words().into_iter().find(|w| w.0 == "B").map(|w| w.1)
    };
    assert!(
        phone.app.host.audit().is_empty(),
        "{:?}",
        phone.app.host.audit()
    );
    let before = at(&mut phone, "B6, aisle")?;
    let next = at(&mut phone, "B7, aisle")?;
    assert!(before.width >= 44. && before.height >= 44.);
    assert!(
        next.x - before.right() >= 24.,
        "an aisle is wider than a gap"
    );
    let rail = letter(&phone).ok_or("no row letter")?;
    // Upwards is the page's business.
    phone.down(before.center().x, before.center().y);
    phone.pull(0., -90.);
    phone.settle();
    assert_eq!(at(&mut phone, "B6, aisle")?.x, before.x);
    phone.down(before.center().x, before.center().y);
    phone.pull(-130., 0.);
    phone.settle();
    let after = at(&mut phone, "B6, aisle")?;
    assert!(after.x < before.x - 90., "{before:?} {after:?}");
    assert_eq!(letter(&phone), Some(rail));
    assert!(
        phone.app.host.widget.selected().is_empty(),
        "a slide is no tap"
    );
    let next = at(&mut phone, "B7, aisle")?;
    phone.tap(next.center().x, next.center().y);
    phone.settle();
    assert_eq!(phone.app.host.widget.selected(), ["B7"]);
    assert!(phone.app.host.audit().is_empty());
    Ok(())
}

#[test]
fn keys_reach_every_seat_of_a_wide_hall_and_bring_it_into_view() -> Result<(), String> {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = HeadlessHost::new(hall(), theme.clone(), 320, 420, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let shown = |h: &mut HeadlessHost<SeatPicker>, name: &str| {
                let layout = h.layout();
                let map = seat(&layout, "Seat map").ok_or("no map")?;
                let at = seat(&layout, name).ok_or("no seat")?;
                assert!(
                    at.x >= map.x && at.right() <= map.right(),
                    "{name}: {at:?} {map:?}"
                );
                Ok::<_, String>(())
            };
            h.press_key(Key::Tab);
            h.press_key(Key::End);
            shown(&mut h, "C12")?;
            h.press_key(Key::Home);
            shown(&mut h, "A1")?;
            h.press_key(Key::ArrowDown);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.selected(), ["B1"]);
            for _ in 0..6 {
                h.press_key(Key::ArrowRight);
            }
            shown(&mut h, "B7, aisle")?;
            h.press_key(Key::ArrowUp);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.selected(), ["A7"]);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            // A screen reader may name a seat far out of view.
            let far = h.accessibility_tree().find_by_name("C12").ok_or("C12")?.id;
            assert!(
                h.perform_accessibility_action(far, &AccessAction::Press)
                    .handled
            );
            h.layout();
            shown(&mut h, "C12")?;
        }
    }
    Ok(())
}

#[test]
fn the_best_two_of_a_hall_sit_near_the_middle_on_one_side_of_the_aisle() -> Result<(), String> {
    let mut picker = hall().with_party_size(2);
    picker.set_taken(["B6"]);
    let mut h = HeadlessHost::new(picker, Theme::default_dark(), 960, 480, 2., false);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    h.click_on("Best 2 together")?;
    assert_eq!(h.widget.selected(), ["B7", "B8"]);
    // Four side by side with no aisle are no coach: the middle two are a pair.
    let mut bench = SeatPicker::new("Van", [["1", "2", "3", "4"]])
        .without_aisle()
        .with_party_size(2);
    bench.set_taken(["1", "4"]);
    let mut h = HeadlessHost::new(bench, Theme::default_light(), 390, 480, 2., true);
    h.click_on("Best 2 together")?;
    assert_eq!(h.widget.selected(), ["2", "3"]);
    Ok(())
}

#[test]
fn nothing_darker_than_the_night_sky_covers_the_moon() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for hour in [22, 0, 2] {
            let panel = WeatherPanel::new([Forecast::new("Aster Vale", hour, 7., Sky::Clear)]);
            let mut h = HeadlessHost::new(panel, theme.clone(), 360, 360, 2., false);
            h.layout();
            let picture = h.render();
            let light = |x: u32, y: u32| {
                let c = picture.pixel(x, y);
                u32::from(c.r) + u32::from(c.g) + u32::from(c.b)
            };
            // A row of the sky has one color, from its edge to the glow around the moon.
            let mut lit = 0;
            for y in 90..230 {
                let sky = light(90, y).min(light(630, y));
                for x in 90..630 {
                    assert!(light(x, y) + 9 >= sky, "{hour}: a dark spot at {x}, {y}");
                    lit += usize::from(light(x, y) > sky + 200);
                }
            }
            assert!(lit > 100, "{hour}: the moon is in the sky");
        }
    }
}
