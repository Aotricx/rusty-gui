//! The six field cards expose one action each, even on a narrow phone.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

type Make = fn(GlanceSize, GlanceState) -> Box<dyn Widget>;
#[path = "../examples/gallery/glance/field.rs"]
mod field;

#[test]
fn field_cards_fit_and_announce_each_step() {
    for (name, make) in field::SAMPLES {
        for size in GlanceSize::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                for density in [Density::Compact, Density::Comfortable] {
                    for compact in [false, true] {
                        let theme = ThemeSelection {
                            mode,
                            density,
                            ..Default::default()
                        }
                        .build_theme()
                        .with_text_scale(if compact { 1.5 } else { 1. });
                        let ideal = size.ideal_size();
                        let width = if compact {
                            if size == GlanceSize::Small { 128 } else { 276 }
                        } else {
                            ideal.width as u32
                        };
                        for state in [
                            GlanceState::Live,
                            GlanceState::Stale("Last week".into()),
                            GlanceState::Missing("Waiting".into()),
                        ] {
                            let live = state.is_live();
                            let mut h = HeadlessHost::new(
                                make(size, state),
                                theme.clone(),
                                width,
                                ideal.height as u32,
                                2.,
                                compact,
                            )
                            .with_padding(Insets::all(0.));
                            let before = h.layout().label.clone();
                            assert!(h.audit().is_empty(), "{name} {size:?} {:?}", h.audit());
                            assert!(!h.widget.wants_tick());
                            let tree = h.accessibility_tree();
                            let controls =
                                tree.iter().filter(|n| n.interactive).collect::<Vec<_>>();
                            assert_eq!(controls.len(), usize::from(live), "{name}");
                            if !live {
                                continue;
                            }
                            let button = controls[0];
                            assert!(!button.label.is_empty());
                            h.press_key(Key::Tab);
                            h.press_key(Key::Enter);
                            let after = h.layout().label.clone();
                            assert_ne!(before, after, "{name}");
                            let label = h
                                .accessibility_tree()
                                .iter()
                                .find(|n| n.interactive)
                                .unwrap()
                                .label
                                .clone();
                            h.click_on(&label).unwrap();
                            assert_ne!(h.layout().label, after, "{name}");
                            let previous = h.layout().label.clone();
                            h.perform_accessibility_action(button.id, &AccessAction::Press);
                            assert_ne!(h.layout().label, previous, "{name}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_answer_stays_hidden_until_requested_and_resets_for_a_new_word() {
    let mut h = HeadlessHost::new(field::word(), Theme::default_light(), 320, 360, 2., true);
    assert!(!h.layout().label.contains("lighthouse"));
    h.click_on("Show meaning").unwrap();
    assert!(h.layout().label.contains("lighthouse"));
    h.widget.select(0);
    assert!(!h.layout().label.contains("lighthouse"));
    h.widget.set_readings([]);
    assert_eq!(h.widget.selected(), None);
    assert!(h.layout().label.contains('—'));
}

#[test]
fn browsing_a_firing_reports_the_sample_and_preserves_the_hosts_selection() {
    let mut h = HeadlessHost::new(field::kiln(), Theme::default_dark(), 340, 360, 2., false);
    assert!(h.layout().label.contains("912 °C"));
    assert_eq!(h.widget.take_change(), None);
    h.click_on("Next reading").unwrap();
    assert_eq!(h.widget.take_change(), Some(6));
    assert!(h.layout().label.contains("-34 °C"));
    h.widget.set_readings([KilnSample {
        minute: 0,
        target: 20,
        actual: 18,
    }]);
    assert_eq!(h.widget.selected(), Some(0));
    assert!(h.layout().label.contains("18 °C"));
    assert!(h.accessibility_tree().iter().all(|node| !node.interactive));
}

#[test]
fn finding_the_car_at_large_type_keeps_the_bay_and_landmark() {
    let theme = Theme::default_dark().with_text_scale(2.);
    let mut h = HeadlessHost::new(field::parking(), theme, 320, 360, 2., true);
    assert!(h.layout().label.contains("17:45"));
    h.click_on("Find car").unwrap();
    let words = h.layout().label;
    for fact in ["280 m", "58°", "East stairs", "B 24"] {
        assert!(words.contains(fact), "{words}");
    }
    h.click_on("Time left").unwrap();
    assert!(h.layout().label.contains("17:45"));
}

#[test]
fn sliding_a_finger_off_a_row_leaves_the_pattern_in_place() {
    let mut h = HeadlessHost::new(field::knit(), Theme::default_light(), 320, 360, 2., true);
    let tree = h.accessibility_tree();
    let button = tree.iter().find(|n| n.interactive).unwrap();
    let pos = button.bounds.center();
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    assert!(
        h.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers
        })
        .needs_repaint
    );
    let pos = Point::new(pos.x, 0.);
    h.dispatch(&Event::PointerMove(pos));
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert_eq!(h.widget.take_change(), None);
    assert_eq!(h.widget.selected(), Some(2));
}

#[path = "common/finger.rs"]
mod finger;

#[test]
fn phone_readers_can_see_the_lane_the_whole_action_and_the_end_of_the_stitch_repeat() {
    for (name, make) in field::SAMPLES {
        for (size, width, scale) in [
            (GlanceSize::Small, 138., 1.),
            (GlanceSize::Medium, 296., 1.),
            (GlanceSize::Large, 296., 1.5),
        ] {
            let mut app = rusty_gui::platform::portable::PortableHost::new(
                make(size, GlanceState::Live),
                Theme::default_light().with_text_scale(scale),
            );
            app.resize(width, size.ideal_size().height, 2., true);
            app.frame();
            let words = finger::Finger {
                app,
                now: 0.,
                at: (0., 0.),
            }
            .words();
            assert!(
                !words.is_empty() && words.iter().all(|w| !w.0.ends_with('…')),
                "{name} {size:?} {words:?}"
            );
        }
    }
}

#[test]
fn the_way_back_stays_open_as_the_walker_moves() {
    let mut h = HeadlessHost::new(field::parking(), Theme::default_light(), 340, 360, 2., true);
    h.click_on("Find car").unwrap();
    h.widget.set_readings([ParkingSpot {
        bay: "B 24".into(),
        until: "17:45".into(),
        minutes_left: 40,
        metres: 120,
        bearing: 61,
        landmark: "East stairs".into(),
    }]);
    let label = h.layout().label;
    assert!(label.contains("120 m") && label.contains("61°"), "{label}");
}

#[test]
fn resizing_a_card_stops_requesting_frames_when_hidden_or_motion_is_off() {
    for reduced in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = reduced;
        let mut h = HeadlessHost::new(
            field::garden().with_size(GlanceSize::Small),
            theme,
            340,
            360,
            2.,
            true,
        );
        h.layout();
        h.widget.set_size(Some(GlanceSize::Large));
        h.layout();
        assert_eq!(h.widget.wants_tick(), !reduced);
        let mut pixels = Pixmap::new(340, 360, 2.);
        let mut canvas = pixels.canvas();
        canvas.push_clip(Rect::new(0., 380., 340., 20.));
        h.widget.paint(&mut canvas, &h.context());
        canvas.pop_clip();
        assert!(!h.widget.wants_tick());
        h.render();
        h.step_tick(240.);
        assert!(!h.widget.wants_tick());
    }
}
