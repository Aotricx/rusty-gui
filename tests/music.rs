//! Drive the silent instruments through the window host.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 320, 360, 1., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
fn act<W: Widget>(h: &mut HeadlessHost<W>, name: &str, action: AccessAction) {
    let id = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label == name)
        .unwrap_or_else(|| panic!("{name}"))
        .id;
    h.perform_accessibility_action(id, &action);
    h.layout();
}
fn at<W: Widget>(h: &mut HeadlessHost<W>, name: &str) -> Rect {
    h.accessibility_tree()
        .iter()
        .find(|n| n.label == name)
        .unwrap_or_else(|| panic!("{name}"))
        .bounds
}
fn finger<W: Widget>(h: &mut HeadlessHost<W>, phase: TouchPhase, pos: Point) {
    h.dispatch(&Event::Touch { id: 1, phase, pos });
    h.layout();
}

#[test]
fn instruments_fit_and_sleep() {
    fn check<W: Widget + Default>() {
        for mut theme in [Theme::default_dark(), Theme::default_light()] {
            for density in [Density::Comfortable, Density::Compact] {
                theme.spacing = Spacing::for_density(density);
                for compact in [true, false] {
                    for (w, h) in [
                        (144, 160),
                        (260, 160),
                        (320, 160),
                        (340, 360),
                        (296, 360),
                        (390, 360),
                    ] {
                        theme.motion.reduced = compact;
                        let mut host =
                            HeadlessHost::new(W::default(), theme.clone(), w, h, 1., compact)
                                .with_padding(Insets::all(0.));
                        host.layout();
                        let faults = host.audit();
                        assert!(
                            faults.is_empty(),
                            "{} {w}: {faults:?}",
                            std::any::type_name::<W>()
                        );
                        assert!(!host.widget.wants_tick());
                        let mut scene = rusty_gui::scene::SceneBuilder::new();
                        let mut canvas = Canvas::record(&mut scene, w as f32, h as f32 + 80.);
                        canvas.push_clip(Rect::new(0., h as f32, w as f32, 80.));
                        host.widget.paint(&mut canvas, &host.context());
                        assert_eq!(canvas.recorded_commands(), Some(0));
                        let tree = host.accessibility_tree();
                        let targets: Vec<_> = tree
                            .iter()
                            .filter(|n| n.interactive)
                            .map(|n| n.bounds)
                            .collect();
                        assert!(!targets.is_empty());
                        if compact {
                            for (i, r) in targets.iter().enumerate() {
                                assert!(
                                    r.width >= 44. && r.height >= 44.,
                                    "{} {w}: {r:?}",
                                    std::any::type_name::<W>()
                                );
                                for other in &targets[i + 1..] {
                                    assert!(
                                        !r.inflate(8.).overlaps(other, 0.01),
                                        "{}: {r:?} {other:?}",
                                        std::any::type_name::<W>()
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    check::<GraphicEq>();
    check::<TapeDeck>();
    check::<Turntable>();
    check::<LoopStation>();
    check::<PatchSynth>();
    check::<Theremin>();
    check::<Kalimba>();
    check::<GuitarChords>();
    check::<FifthsWheel>();
    check::<AmpEnvelope>();
}

#[test]
fn eq_bends_and_cancels() {
    let mut h = host(GraphicEq::default());
    let r = at(&mut h, "1 kHz");
    finger(&mut h, TouchPhase::Started, r.center());
    finger(&mut h, TouchPhase::Moved, Point::new(r.center().x, r.y));
    assert_eq!(h.widget.gains()[2], 12);
    finger(&mut h, TouchPhase::Cancelled, r.center());
    assert_eq!(h.widget.gains()[2], 0);
    act(&mut h, "1 kHz", AccessAction::Increment);
    assert_eq!(h.widget.gains()[2], 1);
}
#[test]
fn the_envelope_retains_the_other_stages() {
    let mut h = host(AmpEnvelope::default());
    let before = h.widget.stages();
    act(&mut h, "Sustain", AccessAction::SetValueNumber(72.));
    assert_eq!(h.widget.stages(), [before[0], before[1], 72, before[3]]);
}
#[test]
fn a_finger_can_sweep_across_tines() {
    let mut h = host(Kalimba::default());
    let a = at(&mut h, "C4").center();
    let b = at(&mut h, "D4").center();
    finger(&mut h, TouchPhase::Started, a);
    finger(&mut h, TouchPhase::Moved, b);
    finger(&mut h, TouchPhase::Ended, b);
    assert_eq!(h.widget.take_notes(), vec![60, 62]);
}
#[test]
fn releasing_the_field_ends_the_note() {
    let mut h = host(Theremin::default());
    let r = at(&mut h, "Pitch");
    finger(&mut h, TouchPhase::Started, r.center());
    assert!(h.widget.tone().is_some());
    finger(&mut h, TouchPhase::Ended, r.center());
    assert!(h.widget.tone().is_none());
}
#[test]
fn one_loop_can_be_layered_without_stopping_another() {
    let mut h = host(LoopStation::default());
    for i in [1, 1, 2, 1] {
        h.click_on(&format!("Loop {i}")).unwrap();
        h.layout();
    }
    assert_eq!(
        h.widget.tracks(),
        [LoopMode::Overdub, LoopMode::Record, LoopMode::Empty]
    );
}
#[test]
fn patch_a_source_then_unplug_it() {
    let mut h = host(PatchSynth::default());
    for value in [Some(1), None] {
        for name in [
            "Square",
            if value.is_some() {
                "Filter"
            } else {
                "Filter from Square"
            },
        ] {
            h.click_on(name).unwrap();
            h.layout();
        }
        assert_eq!(h.widget.routes()[0], value);
    }
}
#[test]
fn playing_a_record_at_a_different_pitch() {
    let mut h = host(Turntable::default());
    act(&mut h, "Pitch percent", AccessAction::SetValueNumber(-4.));
    act(&mut h, "Needle", AccessAction::SetValueNumber(35.));
    assert_eq!(h.widget.pitch(), -4);
    assert_eq!(h.widget.position(), 35);
}
#[test]
fn tape_can_rewind_from_play() {
    let mut h = host(TapeDeck::default());
    h.click_on("Play").unwrap();
    h.layout();
    assert_eq!(h.widget.transport(), TapeMode::Play);
    act(&mut h, "Rewind", AccessAction::Press);
    assert_eq!(h.widget.transport(), TapeMode::Rewind);
}
#[test]
fn minor_chord_has_playable_frets() {
    let mut h = host(GuitarChords::default());
    act(&mut h, "Root", AccessAction::SetValueNumber(9.));
    h.click_on("Minor").unwrap();
    assert_eq!(h.widget.frets(), [-1, 0, 2, 2, 1, 0]);
}
#[test]
fn move_a_fifth_by_keyboard() {
    let mut h = host(FifthsWheel::default());
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.tonic(), 7);
    assert!(h.widget.take_changed());
    assert!(!h.widget.take_changed());
}

#[test]
fn a_patch_cable_can_be_carried_to_a_jack() {
    let mut h = host(PatchSynth::new());
    let source = at(&mut h, "Sine").center();
    let socket = at(&mut h, "Pitch").center();
    finger(&mut h, TouchPhase::Started, source);
    finger(&mut h, TouchPhase::Moved, socket);
    finger(&mut h, TouchPhase::Ended, socket);
    assert_eq!(h.widget.routes()[1], Some(0));
}

#[test]
fn compact_theremin_can_be_played_by_a_screen_reader() {
    let mut h = host(Theremin::new().with_size(GlanceSize::Small));
    act(&mut h, "Play note", AccessAction::Press);
    assert!(h.widget.tone().is_some());
    act(&mut h, "Play note", AccessAction::Press);
    assert!(h.widget.tone().is_none());
}

#[test]
fn playback_feedback_does_not_seek_again_or_steal_a_drag() {
    let mut h = host(TapeDeck::new());
    h.widget.set_position(38);
    assert!(!h.widget.take_changed());
    let r = at(&mut h, "Tape position");
    finger(&mut h, TouchPhase::Started, r.center());
    assert!(h.widget.take_changed());
    h.widget.set_position(39);
    assert_eq!(h.widget.position(), 50);
    finger(&mut h, TouchPhase::Ended, r.center());
    h.widget.set_position(51);
    assert_eq!(h.widget.position(), 51);
    assert!(!h.widget.take_changed());
}

#[test]
fn a_patch_still_has_both_ends_after_the_window_narrows() {
    let mut h = host(PatchSynth::new().with_routes([Some(2), None, None]));
    h.widget.set_size(Some(GlanceSize::Medium));
    h.height = 160;
    h.layout();
    assert!(at(&mut h, "Noise").width >= 44.);
    h.click_on("Filter from Noise").unwrap();
    assert_eq!(h.widget.routes()[0], None);
}

#[test]
fn strumming_moves_strings_then_the_neck_rests() {
    for reduced in [true, false] {
        let mut t = Theme::default_dark();
        t.motion.reduced = reduced;
        let mut h = HeadlessHost::new(GuitarChords::new(), t, 320, 360, 1., true)
            .with_padding(Insets::all(0.));
        h.layout();
        let r = at(&mut h, "Root");
        finger(&mut h, TouchPhase::Started, r.center());
        finger(
            &mut h,
            TouchPhase::Moved,
            Point::new(r.right() - 10., r.center().y),
        );
        finger(&mut h, TouchPhase::Ended, r.center());
        assert_eq!(h.widget.wants_tick(), !reduced);
        for _ in 0..20 {
            h.dispatch(&Event::Tick { dt_ms: 16. });
        }
        assert!(!h.widget.wants_tick());
    }
}
