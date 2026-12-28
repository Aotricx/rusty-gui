//! The same strip of readings on a phone, with keys and through assistive technology.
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
    h.click_on("Previous").unwrap();
    assert_eq!(h.widget.selected(), Some(0));
    assert!(!h.widget.wants_tick());
}

type Make = fn(GlanceSize, GlanceState) -> Box<dyn Widget>;
#[path = "../examples/gallery/glance/watch.rs"]
mod watch;

#[test]
fn every_instrument_can_be_scrubbed_and_fits_in_each_size() {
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
                            if live {
                                let summary = h.accessibility_tree().root.label.clone();
                                h.press_key(Key::Tab);
                                h.press_key(Key::End);
                                h.layout();
                                assert_ne!(
                                    summary,
                                    h.accessibility_tree().root.label,
                                    "{name} {size:?}"
                                );
                                assert!(!h.widget.wants_tick());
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
    h.click_on("Next").unwrap();
    assert_eq!(h.widget.take_change(), Some(1));
}

#[test]
fn a_finger_changes_the_picture_and_leaves_the_picture_itself_free_to_scroll() {
    for (name, make) in watch::SAMPLES {
        let mut h = host(make(GlanceSize::Large, GlanceState::Live));
        let before = h.render();
        let tree = h.accessibility_tree();
        let mut controls = tree.iter().filter(|n| n.interactive).collect::<Vec<_>>();
        controls.sort_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x));
        for pair in controls.windows(2) {
            assert!(
                pair[1].bounds.x - pair[0].bounds.right() >= h.theme.spacing.touch_gap,
                "{name}"
            );
        }
        let touch = |phase, pos| Event::Touch { id: 1, phase, pos };
        assert!(
            !h.dispatch(&touch(TouchPhase::Started, Point::new(120., 85.)))
                .handled
        );
        h.dispatch(&touch(TouchPhase::Ended, Point::new(120., 85.)));
        let strip = controls
            .iter()
            .find(|n| n.access_role == AccessRole::Slider)
            .unwrap()
            .bounds;
        let pos = Point::new(strip.right() - 1., strip.center().y);
        assert!(
            h.dispatch(&touch(TouchPhase::Started, pos)).handled,
            "{name} {pos:?}"
        );
        h.dispatch(&touch(TouchPhase::Ended, pos));
        let after = h.render();
        // Compare the illustrated area only. A new caption alone does not count.
        let end = before.data.len() / 2;
        assert!(before.data[..end] != after.data[..end], "{name}");
    }
}

#[test]
fn the_first_stop_on_the_dial_is_visible_even_on_white_paper() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        let mut h = host(radio());
        h.theme = theme;
        let image = h.render();
        let tree = h.accessibility_tree();
        let strip = tree.iter().find(|n| n.label == "FM").unwrap().bounds;
        let ink = h.theme.palette.surface;
        let x = (strip.x + strip.height * 0.5) * image.scale_factor;
        let y = strip.center().y * image.scale_factor;
        let reach = (h.theme.spacing.s3 * image.scale_factor) as i32;
        assert!(
            (-reach..reach).any(|i| image
                .pixel((x as i32 + i) as u32, y as u32)
                .contrast_ratio(ink)
                >= 3.),
            "No clear mark for the first station"
        );
    }
}
