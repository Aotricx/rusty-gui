//! Drive each instrument through the same routes a user has.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn samples() -> Vec<Box<dyn Widget>> {
    vec![
        Box::new(Orrery::new(42)),
        Box::new(FourStroke::new(420)),
        Box::new(WindTurbine::new(9)),
        Box::new(Seismograph::new([0., 1., -2., 0.])),
        Box::new(Microscope::new(50)),
        Box::new(DiveTank::new(150)),
        Box::new(Clockwork::new(45)),
        Box::new(BridgeCrane::new(5)),
        Box::new(ElectronShells::new(8)),
        Box::new(GlassPrism::new(45)),
    ]
}
fn host<W: Widget>(w: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(w, Theme::default_dark(), 340, 360, 1., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
#[test]
fn instruments_fit_and_rest_in_every_size() {
    for (index, w) in samples().into_iter().enumerate() {
        let w = shared(w);
        for (width, height) in [
            (136, 160),
            (160, 160),
            (260, 160),
            (320, 160),
            (340, 360),
            (390, 360),
            (260, 280),
        ] {
            for mut theme in [Theme::default_dark(), Theme::default_light()] {
                for compact in [false, true] {
                    for density in [Density::Comfortable, Density::Compact] {
                        theme.spacing = Spacing::for_density(density);
                        theme.motion.reduced = compact;
                        let mut h =
                            HeadlessHost::new(w.clone(), theme.clone(), width, height, 1., compact)
                                .with_padding(Insets::all(0.));
                        h.layout();
                        let issues = h.audit();
                        assert!(issues.is_empty(), "{index} {width} {issues:?}");
                        h.render();
                        assert!(!h.is_tick_armed());
                        h.press_key(Key::Tab);
                        let before = h.accessibility_tree().root.label.clone();
                        h.press_key(Key::ArrowRight);
                        h.layout();
                        assert_ne!(
                            before,
                            h.accessibility_tree().root.label,
                            "instrument {index}"
                        );
                        h.press_key(Key::ArrowLeft);
                        h.layout();
                        assert_eq!(before, h.accessibility_tree().root.label);
                        h.press_key(Key::Tab);
                        h.press_key(Key::ArrowRight);
                        h.layout();
                        assert_eq!(before, h.accessibility_tree().root.label);
                    }
                }
            }
        }
    }
}
#[test]
fn crane_follows_the_hook_and_cancel_restores_the_load() {
    let mut h = host(BridgeCrane::new(4));
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Trolley")
        .unwrap()
        .bounds;
    for (phase, k) in [
        (TouchPhase::Started, 0.4),
        (TouchPhase::Moved, 0.8),
        (TouchPhase::Cancelled, 0.8),
    ] {
        h.dispatch(&Event::Touch {
            id: 1,
            phase,
            pos: Point::new(r.x + r.width * k, r.center().y),
        });
        if phase == TouchPhase::Moved {
            assert!(h.widget.value() > 4);
        }
    }
    assert_eq!(h.widget.value(), 4);
    assert_eq!(h.widget.take_change(), None);
    let pos = Point::new(r.right() - 1., r.center().y);
    for e in [
        Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
    ] {
        h.dispatch(&e);
    }
    assert_eq!(h.widget.take_change(), Some(10));
}
#[test]
fn reader_can_choose_an_element_and_hear_the_configuration() {
    let mut h = host(ElectronShells::new(2));
    let id = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Atomic number")
        .unwrap()
        .id;
    h.perform_accessibility_action(id, &AccessAction::SetValueNumber(11.));
    h.layout();
    assert_eq!(h.widget.take_change(), Some(11));
    assert!(h.accessibility_tree().root.label.contains("Sodium"));
    h.perform_accessibility_action(id, &AccessAction::Decrement);
    assert_eq!(h.widget.value(), 10);
}
#[test]
fn empty_and_offline_instruments_do_not_accept_input() {
    for w in [
        Seismograph::new([]),
        Seismograph::new([1., 2.]).with_state(GlanceState::Offline("Disconnected".into())),
    ] {
        let mut h = host(w);
        h.press_key(Key::Tab);
        h.press_key(Key::End);
        assert_eq!(h.widget.take_change(), None);
        assert!(h.audit().is_empty());
    }
}

#[test]
fn high_wind_shuts_the_turbine_down() {
    let mut h = host(WindTurbine::new(24));
    assert_eq!(h.widget.kilowatts(), 2000);
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.kilowatts(), 0);
    assert_eq!(h.widget.take_change(), Some(25));
}

#[test]
fn grabbing_the_prism_source_preserves_the_incident_angle() {
    let mut h = host(GlassPrism::new(55));
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Incidence")
        .unwrap()
        .bounds;
    let scale = (r.width / 144.).min(r.height / 100.);
    let a = 25f32.to_radians();
    let pos = Point::new(
        r.center().x - scale * (21.5 + 47. * a.cos()),
        r.center().y + scale * (47. * a.sin() - 0.24),
    );
    h.dispatch(&Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert_eq!(h.widget.value(), 55);
    h.dispatch(&Event::PointerMove(Point::new(pos.x, pos.y + scale * 10.)));
    assert!(h.widget.value() > 55);
    h.press_key(Key::Escape);
    assert_eq!(h.widget.value(), 55);
}

#[test]
fn a_quarter_turn_advances_the_four_stroke_crank_ninety_degrees() {
    let mut h = host(FourStroke::new(170));
    let r = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Crank angle")
        .unwrap()
        .bounds;
    let scale = r.height / 100.;
    for (phase, x, y) in [
        (TouchPhase::Started, 15., 26.),
        (TouchPhase::Moved, 0., 41.),
        (TouchPhase::Ended, 0., 41.),
    ] {
        h.dispatch(&Event::Touch {
            id: 1,
            phase,
            pos: Point::new(r.center().x + scale * x, r.center().y + scale * y),
        });
    }
    assert_eq!(h.widget.take_change(), Some(260));
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("Compress"));
}

#[test]
fn trace_stylus_can_inspect_a_gap_and_reach_the_last_sample() {
    let mut h = host(Seismograph::new([0., f32::NAN, -1.5]));
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.displacement(), None);
    h.press_key(Key::End);
    assert_eq!(h.widget.displacement(), Some(-1.5));
}

#[test]
fn cards_outside_the_page_clip_record_nothing() {
    for card in samples() {
        let h = host(card);
        let mut scene = SceneBuilder::new();
        let mut c = Canvas::record(&mut scene, 340., 800.);
        c.push_clip(Rect::new(0., 400., 340., 360.));
        let before = c.recorded_commands();
        h.widget.paint(&mut c, &h.context());
        assert_eq!(before, c.recorded_commands());
    }
}

#[test]
fn the_prism_reads_out_both_bends() {
    let mut h = host(GlassPrism::new(54));
    let summary = h.accessibility_tree().root.label;
    for value in h.widget.deviation() {
        assert!(summary.contains(&format!("{value:.1}°")), "{summary}");
    }
}

#[test]
fn a_medium_crane_uses_the_whole_beam_for_travel() {
    let mut h = HeadlessHost::new(
        BridgeCrane::new(5),
        Theme::default_dark(),
        340,
        160,
        1.,
        true,
    )
    .with_padding(Insets::all(0.));
    h.layout();
    let beam = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == "Trolley")
        .unwrap()
        .bounds;
    for (fraction, bay) in [(0.25, 2), (0.75, 8)] {
        let pos = Point::new(beam.x + fraction * beam.width, beam.y + beam.height * 0.15);
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            h.dispatch(&Event::Touch { id: 1, phase, pos });
        }
        assert_eq!(h.widget.take_change(), Some(bay));
    }
}
