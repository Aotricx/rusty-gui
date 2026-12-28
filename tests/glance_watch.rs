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
                            let w = if compact {
                                if size == GlanceSize::Small { 138 } else { 296 }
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
                            let controls =
                                tree.iter().filter(|n| n.interactive).collect::<Vec<_>>();
                            let count = controls.len();
                            if compact {
                                for (idx, first) in controls.iter().enumerate() {
                                    for other in &controls[idx + 1..] {
                                        let (a, b) = (first.bounds, other.bounds);
                                        let gap = (a.x - b.right())
                                            .max(b.x - a.right())
                                            .max(a.y - b.bottom())
                                            .max(b.y - a.bottom());
                                        assert!(
                                            gap + 0.01 >= theme.spacing.touch_gap,
                                            "{name} {size:?}: {first:?}, {other:?}"
                                        );
                                    }
                                }
                            }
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

#[test]
fn ring_rotation_changes_the_aperture_and_keyboard_steps_back() {
    let mut h = host(ExposureMeter::new(
        "Lens",
        [2.8, 4., 5.6, 8.].map(|aperture| Exposure {
            aperture,
            thirds: 0,
            iso: 200,
            shutter: "1/125".into(),
        }),
    ));
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Aperture")
        .unwrap()
        .bounds;
    let top = Point::new(r.center().x, r.y + 4.);
    let right = Point::new(r.right() - 4., r.center().y);
    for (phase, pos) in [
        (TouchPhase::Started, top),
        (TouchPhase::Moved, right),
        (TouchPhase::Ended, right),
    ] {
        assert!(h.dispatch(&Event::Touch { id: 1, phase, pos }).handled);
    }
    assert_eq!(h.widget.take_change(), Some(1));
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.take_change(), Some(0));
}

#[test]
fn replay_moves_both_axes_and_never_rewrites_the_log() {
    let mut h = host(FlightHorizon::new(
        "Replay",
        [Attitude {
            time: "10:15".into(),
            bank: 0,
            pitch: 0,
            feet: 3900,
        }],
    ));
    touch(&mut h, "Bank", 32., -22.);
    let (bank, pitch) = h.widget.attitude().unwrap();
    assert!(bank > 0 && pitch > 0);
    assert!(h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 240. });
    assert!(!h.widget.wants_tick());
    h.click_on("Recorded attitude").unwrap();
    assert_eq!(h.widget.attitude(), Some((0, 0)));
}
#[test]
fn turning_the_tuning_knob_previews_static_then_snaps() {
    let mut h = host(radio());
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Tuning knob")
        .unwrap()
        .bounds;
    for (phase, pos) in [
        (TouchPhase::Started, Point::new(r.center().x, r.y + 3.)),
        (TouchPhase::Moved, Point::new(r.right() - 3., r.center().y)),
    ] {
        h.dispatch(&Event::Touch { id: 4, phase, pos });
    }
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("Static"));
    h.dispatch(&Event::Touch {
        id: 4,
        phase: TouchPhase::Ended,
        pos: r.center(),
    });
    assert_eq!(h.widget.take_change(), Some(1));
}

fn car(floor: i16, next: Option<i16>, opening: u8) -> LiftCar {
    LiftCar {
        name: "Car A".into(),
        floor,
        next,
        opening,
    }
}
#[test]
fn calling_a_floor_waits_for_the_car_before_opening() {
    let mut h = host(ElevatorCard::new("Lobby", [car(2, None, 0)]).with_floors([1, 2, 3, 4]));
    h.click_on("Floor 4").unwrap();
    assert_eq!(h.widget.take_floor(), Some((0, 4)));
    assert!(h.accessibility_tree().root.label.contains("Floor 2"));
    h.widget.set_readings([car(4, None, 100)]);
    h.layout();
    assert!(h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 250. });
    assert!(!h.widget.wants_tick());
    assert!(h.accessibility_tree().root.label.contains("100% open"));
}
fn locker() -> ParcelLocker {
    ParcelLocker::new(
        "Parcel",
        [LockerPickup {
            bank: "Hall".into(),
            column: 1,
            row: 2,
            until: "Today".into(),
        }],
    )
}
#[test]
fn entering_a_code_does_not_announce_it_or_open_the_locker() {
    for (w, height) in [(296, 160), (340, 360)] {
        let mut h = HeadlessHost::new(locker(), Theme::default_light(), w, height, 2., true)
            .with_padding(Insets::all(0.));
        h.layout();
        h.click_on("Door B3").unwrap();
        h.layout();
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        h.click_on("4").unwrap();
        h.type_text("27");
        h.layout();
        let tree = h.accessibility_tree();
        assert!(!tree.iter().any(|n| n.label.contains("427")));
        let send = tree.iter().find(|n| n.label == "Send").unwrap().id;
        h.perform_accessibility_action(send, &AccessAction::Press);
        assert_eq!(h.widget.take_code(), Some((0, "427".into())));
        assert!(!h.widget.is_open());
        h.widget.set_open(true);
        h.layout();
        assert!(h.widget.is_open());
    }
}
#[test]
fn leaving_a_locker_clears_the_partial_entry() {
    let mut h = host(locker());
    h.click_on("Door B3").unwrap();
    h.type_text("17");
    h.press_key(Key::Escape);
    h.click_on("Door B3").unwrap();
    h.type_text("35");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_code(), Some((0, "35".into())));
}

#[test]
fn replay_can_return_to_takeoff_after_visiting_the_last_record() {
    let mut h = host(FlightHorizon::new(
        "Log",
        (0..6).map(|i| Attitude {
            time: format!("12:0{i}"),
            bank: 0,
            pitch: 0,
            feet: 500 * i,
        }),
    ));
    h.widget.select(5);
    h.layout();
    h.click_on("12:02").unwrap();
    h.layout();
    h.click_on("12:00").unwrap();
    assert_eq!(h.widget.selected(), Some(0));
}

#[test]
fn a_flick_throws_the_pair_even_if_the_finger_leaves_the_felt() {
    let mut h = host(DiceTable::new(
        "Table",
        [[4, 3], [2, 6]].map(|dice| DiceThrow {
            player: "Jo".into(),
            round: 1,
            dice,
        }),
    ));
    h.theme.motion.reduced = true;
    h.layout();
    touch(&mut h, "Throw dice", 160., 120.);
    assert_eq!(h.widget.take_change(), Some(1));
    assert!(!h.widget.wants_tick());
}

#[test]
fn enlarging_the_floor_panel_preserves_access_to_the_top_floor() {
    let mut h = host(
        ElevatorCard::new("Lift", [car(1, None, 0)])
            .with_floors(1..=16)
            .with_size(GlanceSize::Medium),
    );
    h.height = 160;
    h.layout();
    for _ in 0..3 {
        h.click_on("More floors").unwrap();
    }
    h.height = 360;
    h.widget.set_size(Some(GlanceSize::Large));
    h.layout();
    h.click_on("Floor 16").unwrap();
    assert_eq!(h.widget.take_floor(), Some((0, 16)));
}

#[test]
fn repeated_recordings_follow_the_hour_feed_and_theme() {
    let aurora = |kp_tenths| AuroraForecast {
        time: "22:00".into(),
        kp_tenths,
        chance: 80,
        wind: 350,
    };
    let mut h = host(AuroraCard::new("North", [aurora(80), aurora(0)]));
    let sky = |h: &mut HeadlessHost<AuroraCard>| {
        let pix = h.render_via_scene();
        pix.data[..pix.data.len() / 3].to_vec()
    };
    let bright = sky(&mut h);
    assert!(bright == sky(&mut h));
    h.widget.select(1);
    let quiet = sky(&mut h);
    assert!(quiet != bright);
    h.widget.set_readings([aurora(0), aurora(80)]);
    assert!(bright == sky(&mut h));
    h.theme = Theme::default_light();
    let light = sky(&mut h);
    assert!(light == sky(&mut h) && light != bright);
    h.widget.set_state(GlanceState::Stale("6 min ago".into()));
    let old = sky(&mut h);
    h.widget.set_state(GlanceState::Offline("Offline".into()));
    assert!(
        old != sky(&mut h),
        "an offline sky should lose its remaining colour"
    );
}
