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
    for (name, make) in worlds::SAMPLES {
        for theme in [Theme::default_light(), Theme::default_dark()] {
            for (size, width, scale) in [
                (GlanceSize::Small, 128, 1.),
                (GlanceSize::Medium, 276, 1.),
                (GlanceSize::Medium, 296, 1.5),
                (GlanceSize::Large, 296, 1.5),
            ] {
                let mut h = HeadlessHost::new(
                    make(size, GlanceState::Live),
                    theme.clone().with_text_scale(scale),
                    width,
                    size.ideal_size().height as u32,
                    2.,
                    true,
                )
                .with_padding(Insets::all(0.));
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
                        let r = cmd.bounds;
                        for y in (r.y * 2.).ceil() as u32..(r.bottom() * 2.).floor() as u32 {
                            for x in (r.x * 2.).ceil() as u32..(r.right() * 2.).floor() as u32 {
                                let ground = pixels.pixel(x, y);
                                assert_eq!(
                                    ground, theme.palette.surface,
                                    "{name} {size:?} {}",
                                    run.text
                                );
                            }
                        }
                        assert!(run.color.contrast_ratio(theme.palette.surface) >= 4.5);
                    }
                }
                assert!(lines >= 2);
            }
        }
    }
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
