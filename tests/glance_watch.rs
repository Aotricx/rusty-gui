//! Operating the instruments on a phone, with keys and through assistive technology.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn radio() -> RadioDial {
    RadioDial::new(
        "FM",
        [885, 967, 1021].map(|tenths_mhz| Station {
            tenths_mhz,
            name: "Harbor".into(),
            signal: 74,
        }),
    )
}
fn host<W: Widget>(w: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(w, Theme::default_dark(), 340, 360, 2., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
#[test]
fn tuning_is_previewed_until_release_and_escape_restores_the_station() {
    let mut h = host(radio());
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.take_change(), Some(1));
    h.layout();
    let tree = h.accessibility_tree();
    let station = tree.iter().find(|n| n.label == "FM").unwrap();
    let r = station.bounds;
    let pos = Point::new(r.right() - 1., r.center().y);
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.selected(), Some(2));
    assert_eq!(h.widget.take_change(), None);
    h.press_key(Key::Escape);
    assert_eq!(h.widget.selected(), Some(1));
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.take_change(), Some(2));
    h.layout();
    h.perform_accessibility_action(station.id, &AccessAction::Decrement);
    assert_eq!(h.widget.take_change(), Some(1));
    assert!(!h.widget.wants_tick());
    h.widget.set_readings([]);
    h.layout();
    assert_eq!(h.widget.selected(), None);
    assert!(h.audit().is_empty());
}
#[test]
fn a_radar_loop_runs_only_on_request_and_manual_scrubbing_stops_it() {
    let radar = WeatherRadar::new(
        "Bay",
        ["15:00", "15:10"].map(|time| RadarScan {
            time: time.into(),
            cells: vec![],
        }),
    );
    let mut h = host(radar);
    h.render();
    assert!(!h.widget.wants_tick());
    h.click_on("Play").unwrap();
    assert!(h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 500. });
    assert_eq!(h.widget.selected(), Some(1));
    h.layout();
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    assert_eq!(h.widget.selected(), Some(0));
    assert!(!h.widget.wants_tick());
}

type Make = fn(GlanceSize, GlanceState) -> Box<dyn Widget>;
#[path = "../examples/gallery/glance/watch.rs"]
mod watch;

#[test]
fn every_instrument_fits_and_only_live_instruments_take_input() {
    for (name, make) in watch::SAMPLES {
        for size in GlanceSize::ALL {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                for density in [Density::Comfortable, Density::Compact] {
                    let theme = ThemeSelection {
                        density,
                        mode,
                        ..Default::default()
                    }
                    .build_theme();
                    for compact in [false, true] {
                        for state in [
                            GlanceState::Live,
                            GlanceState::Stale("6 min ago".into()),
                            GlanceState::Offline("Offline".into()),
                            GlanceState::Missing("Waiting".into()),
                        ] {
                            let live = state.is_live();
                            let ideal = size.ideal_size();
                            let w = if compact && size != GlanceSize::Small {
                                296
                            } else {
                                ideal.width as u32
                            };
                            let mut h = HeadlessHost::new(
                                make(size, state),
                                theme.clone(),
                                w,
                                ideal.height as u32,
                                2.,
                                compact,
                            )
                            .with_padding(Insets::all(0.));
                            h.layout();
                            let issues = h.audit();
                            assert!(issues.is_empty(), "{name} {size:?} {issues:#?}");
                            assert!(!h.widget.wants_tick());
                            let tree = h.accessibility_tree();
                            let count = tree.iter().filter(|n| n.interactive).count();
                            assert_eq!(count > 0, live, "{name} {size:?}");
                            if size == GlanceSize::Small {
                                assert!(count <= 1, "{name}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn moving_off_screen_suspends_playback_and_reduced_motion_keeps_manual_control() {
    let mut h = host(WeatherRadar::new(
        "Windward",
        ["10:00", "10:15"].map(|time| RadarScan {
            time: time.into(),
            cells: vec![],
        }),
    ));
    h.click_on("Play").unwrap();
    h.layout();
    let mut image = Pixmap::new(340, 720, 1.);
    let mut canvas = image.canvas();
    canvas.push_clip(Rect::new(0., 400., 340., 320.));
    h.widget.paint(&mut canvas, &h.context());
    assert!(!h.widget.wants_tick());
    assert!(!h.dispatch(&Event::Tick { dt_ms: 500. }).needs_repaint);
    assert_eq!(h.widget.selected(), Some(0));
    canvas.pop_clip();
    h.widget.paint(&mut canvas, &h.context());
    assert!(h.widget.wants_tick());
    h.theme.motion.reduced = true;
    h.layout();
    assert!(!h.widget.wants_tick());
    h.press_key(Key::Tab);
    h.press_key(Key::End);
    assert_eq!(h.widget.take_change(), Some(1));
}

#[test]
fn throwing_uses_the_next_supplied_pair_and_comes_to_rest() {
    let mut h = host(DiceTable::new(
        "Table",
        [[1, 3], [6, 5]].map(|dice| DiceThrow {
            player: "Jo".into(),
            round: 1,
            dice,
        }),
    ));
    h.click_on("Throw dice").unwrap();
    assert!(h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 300. });
    h.layout();
    assert_eq!(h.widget.take_change(), Some(1));
    assert!(!h.widget.wants_tick());
    assert!(h.accessibility_tree().root.label.contains("11"));
}

#[test]
fn score_changes_count_to_the_localized_total_and_stop() {
    let _scope = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-US"));
    let sample = |points| PinballScore {
        points,
        ball: 2,
        lit: [true, false, true],
        player: "Ada".into(),
    };
    let mut h = host(PinballBoard::new("Scores", [sample(900)]));
    h.widget.set_readings([sample(1528300)]);
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("1,528,300"));
    assert!(h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 300. });
    assert!(!h.widget.wants_tick());
    h.theme.motion.reduced = true;
    h.layout();
    h.widget.set_readings([sample(1700000)]);
    assert!(!h.widget.wants_tick());
}
fn touch<W: Widget>(h: &mut HeadlessHost<W>, label: &str, dx: f32, dy: f32) {
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == label)
        .unwrap()
        .bounds;
    let from = r.center();
    let to = Point::new(from.x + dx, from.y + dy);
    for (phase, pos) in [
        (TouchPhase::Started, from),
        (TouchPhase::Moved, to),
        (TouchPhase::Ended, to),
    ] {
        assert!(
            h.dispatch(&Event::Touch { id: 2, phase, pos }).handled,
            "{label}"
        );
    }
    h.layout();
}
#[test]
fn dragging_the_cabin_moves_along_its_own_line() {
    let mut h = host(SkiArea::new(
        "Lifts",
        [SkiLift {
            name: "Summit".into(),
            snow: 32,
            wait: Some(4),
            position: 40,
        }],
    ));
    touch(&mut h, "Cabin", 170., -40.);
    assert!(h.accessibility_tree().root.label.contains("100%"));
    assert_eq!(h.widget.selected(), Some(0));
}
#[test]
fn the_green_changes_the_club_with_the_distance() {
    let mut h = host(
        GolfHole::new(
            "Green",
            [Approach {
                hole: 2,
                par: 3,
                yards: [95, 120, 135],
            }],
        )
        .with_clubs([("Wedge", 95), ("Iron", 130)]),
    );
    touch(&mut h, "Target", 0., 90.);
    let tree = h.accessibility_tree();
    assert!(tree.root.label.contains("95 yd") && tree.root.label.contains("Wedge"));
    let id = tree.iter().find(|n| n.label == "Target").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::SetValueNumber(135.));
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("Iron"));
}
#[test]
fn pressing_a_comb_reads_its_inspection() {
    let mut h = host(
        BeeHive::new(
            "Colony",
            [HiveCheck {
                colony: "Hill".into(),
                honey: 5.,
                occupied: 3,
                frames: 4,
                traffic: 7,
            }],
        )
        .with_frames([vec!["Brood", "Pollen", "Honey", "Empty"]]),
    );
    h.click_on("Frame 2").unwrap();
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("Pollen"));
}
