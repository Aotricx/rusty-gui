//! Field card interaction, accessibility and geometry at phone and desktop widths.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*, scene::Primitive};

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
                            h.layout();
                            assert!(h.audit().is_empty(), "{name} {size:?} {:?}", h.audit());
                            let tree = h.accessibility_tree();
                            let controls =
                                tree.iter().filter(|n| n.interactive).collect::<Vec<_>>();
                            assert_eq!(
                                !controls.is_empty(),
                                live && !(*name == "irrigation-plan" && size == GlanceSize::Small),
                                "{name} {size:?}"
                            );
                            for button in &controls {
                                assert!(!button.label.is_empty());
                                assert!(!matches!(
                                    button.label.as_str(),
                                    "Next set" | "Next zone" | "Next reading"
                                ));
                                if compact {
                                    assert!(
                                        button.bounds.width >= 44. && button.bounds.height >= 44.
                                    );
                                }
                            }
                            if !controls.is_empty() {
                                h.press_key(Key::Tab);
                                assert!(h.focused.is_some(), "{name}");
                            } else if !live {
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
fn the_answer_stays_hidden_until_requested_and_resets_for_a_new_word() {
    let mut h = HeadlessHost::new(field::word(), Theme::default_light(), 320, 360, 2., true);
    assert!(!h.layout().label.contains("lighthouse"));
    h.click_on("Turn card").unwrap();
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
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.take_change(), Some(4));
    assert!(h.layout().label.contains("-6 °C"));
    h.widget.set_readings([KilnSample {
        minute: 0,
        target: 20,
        actual: Some(18),
        phase: "Warm up".into(),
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
    assert!(h.widget.take_find());
    let words = h.layout().label;
    for fact in ["280 m", "58°", "East stairs", "B 24"] {
        assert!(words.contains(fact), "{words}");
    }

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
fn phone_readers_can_see_the_whole_sample_at_each_size() {
    let mut cuts = Vec::new();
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
            if words.is_empty() || words.iter().any(|w| w.0.ends_with('…')) {
                cuts.push(format!("{name} {size:?} {words:?}"));
            }
        }
    }
    assert!(cuts.is_empty(), "{}", cuts.join("\n"));
}

#[test]
fn the_way_back_stays_open_as_the_walker_moves() {
    let mut h = HeadlessHost::new(field::parking(), Theme::default_light(), 340, 360, 2., true);
    h.click_on("Find car").unwrap();
    assert!(h.widget.take_find());
    h.widget.set_readings([ParkingSpot {
        bay: "B 24".into(),
        until: "17:45".into(),
        minutes_left: 40,
        metres: 120,
        bearing: 61,
        landmark: "East stairs".into(),
        duration: 60,
        price: None,
        plan: None,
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
            field::swim().with_size(GlanceSize::Small),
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

#[test]
fn a_firing_has_no_measured_trace_after_now() {
    let render = |future| {
        let mut k = KilnCurve::new(
            "Clay",
            [(0, 20, 20), (40, 400, 350), (80, 760, future)].map(|(minute, target, actual)| {
                KilnSample {
                    minute,
                    target,
                    actual: Some(actual),
                    phase: "Warm up".into(),
                }
            }),
        );
        k.select(1);
        let mut h = HeadlessHost::new(k, Theme::default_light(), 340, 360, 2., false);
        h.render().data
    };
    assert!(
        render(740) == render(300),
        "A future measurement changed the firing"
    );
}

#[test]
fn comparing_sets_or_zones_never_operates_a_device() {
    let mut swim = HeadlessHost::new(field::swim(), Theme::default_light(), 340, 360, 2., true);
    assert!(swim.layout().label.contains("Best"));
    swim.press_key(Key::Tab);
    swim.press_key(Key::ArrowRight);
    assert_eq!(swim.widget.take_change(), Some(1));
    let tree = swim.accessibility_tree();
    let id = tree.iter().find(|n| n.interactive).unwrap().id;
    swim.perform_accessibility_action(id, &AccessAction::Decrement);
    assert_eq!(swim.widget.take_change(), Some(0));
    let mut garden = HeadlessHost::new(field::garden(), Theme::default_dark(), 340, 360, 2., true)
        .with_padding(Insets::all(0.));
    assert!(garden.layout().label.contains("4 min left"));
    garden.press_key(Key::Tab);
    garden.press_key(Key::ArrowRight);
    assert_eq!(garden.widget.take_change(), Some(1));
    assert!(garden.layout().label.contains("Tomatoes"));
}

#[test]
fn extension_requests_do_not_add_paid_time() {
    let mut h = HeadlessHost::new(field::parking(), Theme::default_light(), 340, 160, 2., true);
    let before = h.layout().label;
    assert!(before.contains("$3.60"));
    h.click_on("Extend").unwrap();
    assert!(h.widget.take_extend());
    assert!(!h.widget.take_extend());
    assert_eq!(h.layout().label, before);
}

#[test]
fn a_knitter_can_see_how_many_stitches_remain_before_switching_yarn() {
    let mut h = HeadlessHost::new(field::knit(), Theme::default_light(), 160, 160, 2., false)
        .with_padding(Insets::all(0.));
    assert!(h.layout().label.contains("2 contrast"));
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_change(), Some(3));
}

#[test]
fn touching_the_last_dot_or_swiping_selects_the_requested_swim_set() {
    use rusty_gui::platform::portable::TouchFeel;
    for feel in [TouchFeel::Ios, TouchFeel::Android] {
        let mut f = finger::Finger::new(field::swim(), feel);
        f.app.resize(340., 160., 2., true);
        f.app.frame();
        // The fourth dot sits just right of the centre of the pool.
        f.tap(134., 138.);
        assert_eq!(f.app.host.widget.take_change(), Some(3));
        f.down(90., 80.);
        f.drag(70., 0., 5);
        f.up();
        assert_eq!(f.app.host.widget.take_change(), Some(2));
    }
}

#[test]
fn water_moves_only_on_a_visible_live_plan_with_motion_enabled() {
    let mut h = HeadlessHost::new(field::garden(), Theme::default_dark(), 340, 360, 2., true);
    h.render();
    assert!(h.widget.wants_tick());
    let mut pixels = Pixmap::new(340, 360, 2.);
    let mut c = pixels.canvas();
    c.push_clip(Rect::new(0., 380., 340., 20.));
    h.widget.paint(&mut c, &h.context());
    c.pop_clip();
    assert!(!h.widget.wants_tick());
    h.theme.motion.reduced = true;
    h.render();
    assert!(!h.widget.wants_tick());
}

#[test]
fn a_vertical_swipe_on_a_plan_still_scrolls_the_phone_page() {
    let garden = shared(field::garden());
    let slot = Sizing::new(Length::Fill, Length::Fixed(360.));
    let page = Column::new()
        .push_sized(garden.clone(), slot)
        .push_sized(field::swim(), slot);
    let mut f = finger::Finger::new(
        Scrollable::new(page),
        rusty_gui::platform::portable::TouchFeel::Ios,
    );
    let before = f
        .app
        .host
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Watering zone")
        .unwrap()
        .bounds;
    f.down(before.center().x, before.center().y);
    f.pull(0., -90.);
    let after = f
        .app
        .host
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Watering zone")
        .unwrap()
        .bounds;
    assert!(after.y < before.y, "{before:?} -> {after:?}");
    assert_eq!(garden.borrow_mut().take_change(), None);
}

#[test]
fn tapping_the_far_end_of_an_l_shaped_bed_selects_that_zone() {
    let mut f = finger::Finger::new(
        field::garden(),
        rusty_gui::platform::portable::TouchFeel::Android,
    );
    f.app.resize(340., 360., 2., true);
    f.app.frame();
    f.tap(300., 290.);
    assert_eq!(f.app.host.widget.take_change(), Some(2));
}

#[test]
fn tapping_a_peak_on_the_firing_uses_elapsed_time() {
    let mut f = finger::Finger::new(field::kiln(), rusty_gui::platform::portable::TouchFeel::Ios);
    f.app.resize(340., 360., 2., true);
    f.app.frame();
    // The warm-up ends 210 minutes into the 600-minute schedule.
    f.tap(126., 170.);
    assert_eq!(f.app.host.widget.take_change(), Some(3));
}

#[test]
fn an_old_swim_reading_keeps_its_age_below_the_progress() {
    let mut f = finger::Finger::new(
        field::swim()
            .with_size(GlanceSize::Small)
            .with_state(GlanceState::Stale("12 min ago".into())),
        rusty_gui::platform::portable::TouchFeel::Ios,
    );
    f.app.resize(160., 160., 2., true);
    f.app.frame();
    assert!(
        f.place("12 min ago").is_some_and(|y| y > 120.),
        "{:?}",
        f.words()
    );
}

#[test]
fn elapsed_and_remaining_firing_times_use_hours_and_minutes() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = HeadlessHost::new(
            field::kiln().with_size(size),
            Theme::default_light(),
            340,
            size.ideal_size().height as u32,
            2.,
            false,
        );
        let scene = h.record_scene();
        for time in ["5:30 elapsed", "4:30 left"] {
            assert!(
                scene
                    .commands
                    .iter()
                    .any(|cmd| matches!(&cmd.primitive, Primitive::TextRun(t) if t.text==time)),
                "{size:?} missing {time}"
            );
            assert!(h.layout().label.contains(time));
        }
    }
}

#[test]
fn yarn_clears_the_row_and_stitch_counts() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = HeadlessHost::new(
            field::knit().with_size(size),
            Theme::default_dark(),
            340,
            size.ideal_size().height as u32,
            2.,
            false,
        );
        let scene = h.record_scene();
        let heading = scene
            .commands
            .iter()
            .find_map(|cmd| match &cmd.primitive {
                Primitive::TextRun(t) if t.text.ends_with("stitches") => {
                    Some(t.origin.y + rusty_gui::font::line_height(t.font_size))
                }
                _ => None,
            })
            .unwrap();
        let yarn = scene
            .commands
            .iter()
            .filter_map(|cmd| match &cmd.primitive {
                Primitive::Line(l) => Some(l.a.y.min(l.b.y) - l.width * 0.5),
                _ => None,
            })
            .reduce(f32::min)
            .unwrap();
        assert!(
            yarn - heading >= h.theme.spacing.s1,
            "{size:?}, gap {}",
            yarn - heading
        );
    }
}

#[test]
fn planting_labels_contrast_with_the_bed_at_each_moisture_level() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut h = HeadlessHost::new(field::garden(), theme, 340, 360, 2., false);
        let scene = h.record_scene();
        let mut beds = Vec::new();
        let mut ground = None;
        for cmd in &scene.commands {
            match &cmd.primitive {
                Primitive::Polygon(poly) => ground = Some(poly.color),
                Primitive::TextRun(label) => {
                    if let Some(fill) = ground.take() {
                        beds.push((&label.text, label.color.contrast_ratio(fill)));
                    }
                }
                _ => {}
            }
        }
        println!("{:?} {beds:?}", h.theme.mode);
        assert_eq!(beds.len(), 3);
        assert!(beds.iter().all(|(_, ratio)| *ratio >= 4.5), "{beds:?}");
    }
}
