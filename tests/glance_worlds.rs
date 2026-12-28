//! Illustrated histories, accessibility, touch and layout.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*, scene::Primitive};
type Make = fn(GlanceSize, GlanceState) -> Box<dyn Widget>;
#[path = "common/finger.rs"]
mod finger;
#[path = "../examples/gallery/glance/worlds.rs"]
mod worlds;

#[test]
fn six_histories_fit_and_speak_on_phones_and_desktops() {
    for (name, make) in worlds::SAMPLES {
        for size in GlanceSize::ALL {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                for density in [Density::Comfortable, Density::Compact] {
                    for compact in [false, true] {
                        let theme = ThemeSelection {
                            mode,
                            density,
                            ..Default::default()
                        }
                        .build_theme();
                        let ideal = size.ideal_size();
                        let width = if compact {
                            if size == GlanceSize::Small { 128 } else { 276 }
                        } else {
                            ideal.width as u32
                        };
                        for state in [
                            GlanceState::Live,
                            GlanceState::Stale("12 min ago".into()),
                            GlanceState::Offline("Sensor error".into()),
                            GlanceState::Missing("Loading".into()),
                        ] {
                            let live = state.is_live();
                            let mut h = HeadlessHost::new(
                                make(size, state.clone()),
                                theme.clone(),
                                width,
                                ideal.height as u32,
                                2.,
                                compact,
                            )
                            .with_padding(Insets::all(0.));
                            let first = h.layout().label;
                            assert!(h.audit().is_empty(), "{name} {size:?} {:?}", h.audit());
                            let tree = h.accessibility_tree();
                            let controls =
                                tree.iter().filter(|n| n.interactive).collect::<Vec<_>>();
                            assert_eq!(controls.len(), usize::from(live));
                            if live {
                                let control = controls[0];
                                assert!(!control.label.is_empty());
                                if compact {
                                    assert!(
                                        control.bounds.height >= 44. && control.bounds.width >= 44.
                                    );
                                }
                                h.press_key(Key::Tab);
                                h.press_key(Key::ArrowLeft);
                                assert_ne!(h.layout().label, first);
                                h.perform_accessibility_action(
                                    control.id,
                                    &AccessAction::Increment,
                                );
                                assert_eq!(h.layout().label, first);
                            } else {
                                assert!(first.contains(state.words().unwrap()));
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
fn the_jar_and_curve_ignore_future_readings_even_when_browsing() {
    let render = |future| {
        let mut card = StarterRise::new(
            60,
            [(0, 100), (60, 164), (120, future)].map(|(at, height)| {
                (
                    at,
                    StarterSample {
                        height,
                        temperature: 22,
                    },
                )
            }),
        );
        assert_eq!(card.selected(), Some(1));
        card.select(0);
        let mut h = HeadlessHost::new(card, Theme::default_light(), 340, 360, 2., false);
        h.render().data
    };
    assert!(render(201) == render(302));
    let mut card = worlds::starter();
    card.set_readings(0, []);
    let mut h = HeadlessHost::new(card, Theme::default_dark(), 320, 360, 2., true);
    assert!(h.layout().label.contains("No readings"));
    assert!(h.accessibility_tree().iter().all(|n| !n.interactive));
}

#[test]
fn a_touch_selects_the_observation_and_leaves_the_data_alone() {
    let mut f = finger::Finger::new(
        worlds::starter(),
        rusty_gui::platform::portable::TouchFeel::Android,
    );
    let tree = f.app.host.accessibility_tree();
    let r = tree.iter().find(|n| n.interactive).unwrap().bounds;
    f.tap(r.x + 8., r.center().y);
    assert_eq!(f.app.host.widget.take_change(), Some(0));
    assert!(f.app.host.layout().label.contains("100%"));
}

#[test]
fn every_caption_fits_and_has_contrast_on_its_own_background() {
    let mut failures = Vec::new();
    for (name, make) in worlds::SAMPLES {
        for theme in [Theme::default_light(), Theme::default_dark()] {
            for state in [GlanceState::Live, GlanceState::Stale("12 min ago".into())] {
                for (size, width, scale) in [
                    (GlanceSize::Small, 128, 1.),
                    (GlanceSize::Medium, 276, 1.),
                    (GlanceSize::Medium, 296, 1.5),
                    (GlanceSize::Large, 340, 1.),
                    (GlanceSize::Large, 296, 1.5),
                ] {
                    let mut h = HeadlessHost::new(
                        make(size, state.clone()),
                        theme.clone().with_text_scale(scale),
                        width,
                        size.ideal_size().height as u32,
                        2.,
                        true,
                    )
                    .with_padding(Insets::all(0.));
                    // Stepping back on a small card reserves a line for the date.
                    let review = state.is_live() && size == GlanceSize::Small;
                    for earlier in 0..=usize::from(review) {
                        if earlier != 0 {
                            h.layout();
                            h.press_key(Key::Tab);
                            h.press_key(Key::ArrowLeft);
                        }
                        let scene = h.record_scene();
                        // Replay with the letters removed so the test sees any artwork under them.
                        let mut background = scene.clone();
                        background
                            .commands
                            .retain(|cmd| !matches!(cmd.primitive, Primitive::TextRun(_)));
                        let mut pixels = Pixmap::new(width, h.height, 2.);
                        rusty_gui::renderer::CpuRenderer::replay_to_canvas(
                            &background,
                            &mut pixels.canvas(),
                        );
                        let mut lines = 0;
                        for cmd in &scene.commands {
                            if let Primitive::TextRun(run) = &cmd.primitive {
                                lines += 1;
                                assert!(
                                    !run.text.contains('…') && run.font_size >= 12.,
                                    "{name} {size:?} {}",
                                    run.text
                                );
                                // TextRun visual bounds include a wide margin for damage tracking.
                                // Inspect the actual measured line, including its spaces.
                                let m = rusty_gui::font::measure_text(
                                    &run.text,
                                    run.font_size,
                                    run.weight,
                                );
                                let r = Rect::new(run.origin.x, run.origin.y, m.width, m.height);
                                let mut ratio = f32::INFINITY;
                                for y in (r.y * 2.).ceil() as u32..(r.bottom() * 2.).floor() as u32
                                {
                                    for x in
                                        (r.x * 2.).ceil() as u32..(r.right() * 2.).floor() as u32
                                    {
                                        let ground = pixels.pixel(x, y);
                                        ratio = ratio.min(run.color.contrast_ratio(ground));
                                    }
                                }
                                if ratio < 4.5 {
                                    failures.push(format!(
                                        "{name} {size:?} {:?} {state:?} {} {ratio:.2}",
                                        theme.mode, run.text
                                    ));
                                }
                            }
                        }
                        let minimum = match size {
                            GlanceSize::Small => 1,
                            GlanceSize::Medium => 3,
                            GlanceSize::Large => 4,
                        };
                        assert!(lines >= minimum + earlier, "{name} {size:?}");
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn only_visible_current_activity_animates() {
    for (name, make) in worlds::SAMPLES {
        let mut h = HeadlessHost::new(
            make(GlanceSize::Large, GlanceState::Live),
            Theme::default_dark(),
            340,
            360,
            2.,
            false,
        );
        h.record_scene();
        let active = matches!(*name, "hearth" | "fireflies");
        assert_eq!(h.widget.wants_tick(), active);
        if active {
            assert!(h.step_tick(100.).is_some());
            h.press_key(Key::Tab);
            h.press_key(Key::Home);
            assert!(!h.widget.wants_tick());
            h.press_key(Key::End);
            assert!(h.widget.wants_tick());
            let mut pixels = Pixmap::new(340, 360, 2.);
            let mut canvas = pixels.canvas();
            canvas.push_clip(Rect::new(0., 370., 340., 10.));
            h.widget.paint(&mut canvas, &h.context());
            assert!(!h.widget.wants_tick());
            h.theme.motion.reduced = true;
            h.record_scene();
            assert!(!h.widget.wants_tick());
        }
    }
}

#[test]
fn refreshing_a_session_keeps_the_minute_under_review() {
    let mut jar = worlds::starter();
    jar.select(2);
    let sample = |at| {
        (
            at,
            StarterSample {
                height: 105,
                temperature: 20,
            },
        )
    };
    jar.set_readings(180, [180, 120, 30, 120].map(sample));
    assert_eq!(jar.selected(), Some(1));
    jar.select(2);
    jar.set_readings(240, [30, 120, 180, 240].map(sample));
    assert_eq!(jar.selected(), Some(3));
}

#[test]
fn unhatched_eggs_are_visible_beside_the_chicks() {
    let picture = |eggs| {
        let card =
            NestBox::new(0, [(0, NestCheck { chicks: 3, eggs })]).with_size(GlanceSize::Small);
        HeadlessHost::new(card, Theme::default_dark(), 160, 160, 2., true)
            .with_padding(Insets::all(0.))
            .render()
            .data
    };
    assert!(picture(0) != picture(2), "The chicks hide both eggs");
}

#[test]
fn keyboard_review_continues_when_the_sensor_reports_again() {
    let mut h = HeadlessHost::new(worlds::starter(), Theme::default_dark(), 320, 360, 2., true);
    h.layout();
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    assert_eq!(h.widget.take_change(), Some(0));
    h.widget.set_readings(
        540,
        [0, 60, 540].map(|at| {
            (
                at,
                StarterSample {
                    height: 125,
                    temperature: 24,
                },
            )
        }),
    );
    h.layout();
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.take_change(), Some(1));
}

#[test]
fn the_baker_can_see_the_peak_and_the_parent_can_date_a_hatch() {
    for (name, words) in [
        ("starter-rise", &["Past peak", "260%", "8 h"][..]),
        ("nest-box", &["Day 4", "Day 2", "Day 3"][..]),
    ] {
        let make = worlds::SAMPLES
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap()
            .1;
        let mut h = HeadlessHost::new(
            make(GlanceSize::Large, GlanceState::Live),
            Theme::default_dark(),
            296,
            360,
            2.,
            true,
        )
        .with_padding(Insets::all(0.));
        let scene = h.record_scene();
        let lines = scene
            .commands
            .iter()
            .filter_map(|cmd| match &cmd.primitive {
                Primitive::TextRun(run) => Some(run.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        for word in words {
            assert!(lines.contains(word), "{word} missing from {lines}");
        }
        assert!(!lines.contains("96:00"));
    }
}

#[test]
fn the_fire_and_the_evening_sky_have_no_magnified_glow_tiles() {
    for (_, make) in worlds::SAMPLES
        .iter()
        .filter(|(name, _)| matches!(*name, "fireflies" | "hearth"))
    {
        let mut h = HeadlessHost::new(
            make(GlanceSize::Large, GlanceState::Live),
            Theme::default_light(),
            340,
            360,
            2.,
            false,
        );
        for cmd in h.record_scene().commands {
            if let Primitive::Image(image) = cmd.primitive {
                let r = image.mapping.unwrap_or(image.bounds);
                if image.data.width() > 1 && image.data.height() > 1 {
                    assert!(
                        r.width <= image.data.width() as f32
                            && r.height <= image.data.height() as f32,
                        "Blocky glow: {} by {} stretched over {r:?}",
                        image.data.width(),
                        image.data.height()
                    );
                }
            }
        }
    }
}

#[test]
fn a_feed_band_and_its_trace_measure_the_same_rise() {
    let mut host = HeadlessHost::new(
        worlds::starter().with_size(GlanceSize::Large),
        Theme::default_dark(),
        340,
        360,
        2.,
        false,
    )
    .with_padding(Insets::all(0.));
    let scene = host.record_scene();
    // Find the glass on the left by the tall amber fill and the thin band crossing it.
    let quads: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|cmd| match &cmd.primitive {
            Primitive::Quad(q) if q.bounds.right() < 170. && q.bounds.width > 90. => Some(q.bounds),
            _ => None,
        })
        .collect();
    let dough = quads
        .iter()
        .find(|r| r.height > 100. && r.height < 140.)
        .unwrap();
    let band = quads
        .iter()
        .find(|r| r.height < 8. && r.width > dough.width)
        .unwrap();
    assert!((dough.height / (dough.bottom() - band.center().y) - 2.38).abs() < 0.01);
    let aligns = |y: f32| {
        scene.commands.iter().any(|cmd| {
            matches!(&cmd.primitive,
        Primitive::Circle(dot) if dot.center.x>170. && (dot.center.y-y).abs()<0.5)
        })
    };
    assert!(aligns(dough.y) && aligns(band.center().y));
}

#[test]
fn only_a_current_fire_can_ask_for_wood_and_the_caller_supplies_the_range() {
    let mut fire = Hearth::new(
        20,
        [(0, 60), (10, 175), (20, 125)].map(|(at, temperature)| {
            (
                at,
                HearthSample {
                    temperature,
                    flame_cm: 20,
                },
            )
        }),
    )
    .with_flue_range(100, 150);
    fire.set_refuel_at(Some(20));
    let mut h = HeadlessHost::new(fire, Theme::default_dark(), 340, 360, 2., false);
    let label = h.layout().label;
    assert!(label.contains("In range") && label.contains("Add wood"));
    h.press_key(Key::Tab);
    for expected in ["Too hot", "Too cold"] {
        h.press_key(Key::ArrowLeft);
        let label = h.layout().label;
        assert!(label.contains(expected) && !label.contains("wood"));
    }
    h.press_key(Key::End);
    h.widget.set_state(GlanceState::Stale("Yesterday".into()));
    assert!(!h.layout().label.contains("wood"));
}

#[test]
fn butterflies_beyond_the_flock_are_still_counted() {
    let card = ButterflyHouse::new(
        0,
        [(
            0,
            ButterflyCount {
                adults: 12,
                pupae: 10,
            },
        )],
    )
    .with_size(GlanceSize::Large);
    let mut host = HeadlessHost::new(card, Theme::default_light(), 340, 360, 2., false);
    let scene = host.record_scene();
    let line = |text: &str| {
        scene
            .commands
            .iter()
            .find_map(|cmd| match &cmd.primitive {
                Primitive::TextRun(run) if run.text == text => {
                    let m = rusty_gui::font::measure_text(text, run.font_size, run.weight);
                    Some(Rect::new(run.origin.x, run.origin.y, m.width, m.height))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {text}"))
    };
    line("12 emerged");
    line("10 pupae");
    assert!(
        line("+3").intersection(&line("+2")).is_none(),
        "The extra pupae and adults overlap"
    );
}

#[test]
fn touching_a_hatch_or_a_branch_selects_the_day_on_its_label() {
    for (name, make) in worlds::SAMPLES
        .iter()
        .filter(|(key, _)| matches!(*key, "nest-box" | "butterfly-house"))
    {
        let mut f = finger::Finger::new(
            make(GlanceSize::Large, GlanceState::Live),
            rusty_gui::platform::portable::TouchFeel::Android,
        );
        f.app.resize(320., 360., 2., true);
        f.app.frame();
        let scene = f.app.host.record_scene();
        let label = scene
            .commands
            .iter()
            .find(|cmd| matches!(&cmd.primitive,Primitive::TextRun(run) if run.text=="Day 2"))
            .unwrap();
        let p = label.bounds.center();
        f.tap(p.x, p.y);
        assert!(f.app.host.layout().label.contains("Day 2"), "{name}");
    }
}

#[test]
fn a_small_nest_distinguishes_two_visits_with_the_same_count() {
    let nest = NestBox::new(
        2880,
        [0, 1440, 2880].map(|at| (at, NestCheck { eggs: 5, chicks: 0 })),
    )
    .with_size(GlanceSize::Small);
    let mut h = HeadlessHost::new(nest, Theme::default_light(), 138, 160, 2., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h.press_key(Key::Tab);
    for day in ["Day 1", "Day 0"] {
        h.press_key(Key::ArrowLeft);
        assert!(
            h.record_scene()
                .commands
                .iter()
                .any(|cmd| matches!(&cmd.primitive,Primitive::TextRun(run) if run.text==day)),
            "{day} is invisible"
        );
    }
}

#[test]
fn a_long_watch_of_the_volcano_keeps_its_time_readable() {
    let check = |metres, tremors| PlumeCheck { metres, tremors };
    let mut host = HeadlessHost::new(
        Volcano::new(
            23 * 60 + 50,
            [(0, check(900, 3)), (23 * 60 + 50, check(1200, 7))],
        )
        .with_size(GlanceSize::Medium),
        Theme::default_light(),
        276,
        GlanceSize::Medium.ideal_size().height as u32,
        2.,
        true,
    )
    .with_padding(Insets::all(0.));
    let texts: Vec<_> = host
        .record_scene()
        .commands
        .iter()
        .filter_map(|cmd| match &cmd.primitive {
            Primitive::TextRun(run) => Some(run.text.to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("23 h 50 min")), "{texts:?}");
    assert!(texts.iter().all(|t| !t.contains('…')), "{texts:?}");
}
