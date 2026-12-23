//! `Companion`: states, looks, touch, rest, reduced motion, accessibility and geometry.
mod character_kit;
use character_kit::{down, key, pixels, run, still_theme, up};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::*;

fn host(w: Companion) -> HeadlessHost<Companion> {
    character_kit::host(w, 200, 200)
}

#[test]
fn every_state_and_species_has_its_own_picture_without_motion() {
    // Nothing may depend on movement: with reduced motion the still pictures all differ.
    for species in Species::ALL {
        let mut seen: Vec<(CompanionState, Vec<u8>)> = Vec::new();
        for state in CompanionState::ALL {
            let w = Companion::new("Juniper")
                .with_species(species)
                .with_state(state)
                .with_caption(false);
            let mut host = HeadlessHost::new(w, still_theme(), 160, 160, 1., false);
            let image = pixels(&mut host);
            for (other, picture) in &seen {
                let differing = picture
                    .chunks_exact(4)
                    .zip(image.chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(
                    differing > 60,
                    "{species:?}: {state:?} looks like {other:?} ({differing} pixels)"
                );
            }
            seen.push((state, image));
        }
    }
}

#[test]
fn the_same_name_always_gets_the_same_character() {
    for name in ["Juniper", "Atlas", "", "Ada Lovelace", "→é　"] {
        assert_eq!(
            Companion::new(name).species(),
            Companion::new(name).species()
        );
        let mut a = host(Companion::new(name));
        let mut b = host(Companion::new(name));
        assert_eq!(pixels(&mut a), pixels(&mut b));
    }
    let kinds: std::collections::HashSet<_> = (0..60)
        .map(|n| Companion::new(format!("agent {n}")).species())
        .collect();
    assert_eq!(kinds.len(), Species::ALL.len());
}

#[test]
fn a_settling_state_rests_and_an_ongoing_one_keeps_moving() {
    for state in CompanionState::ALL {
        let mut h = host(Companion::new("Juniper").with_state(state));
        h.layout();
        assert!(h.is_tick_armed(), "{state:?} does not move at all");
        run(&mut h, 12_500.);
        assert_eq!(h.is_tick_armed(), state.is_ongoing(), "{state:?}");
        let painted = run(&mut h, 500.);
        assert_eq!(painted > 0, state.is_ongoing(), "{state:?}");
    }
}

#[test]
fn loops_paint_at_most_thirty_frames_a_second() {
    let mut h = host(Companion::new("Juniper").with_state(CompanionState::Thinking));
    h.layout();
    run(&mut h, 500.);
    let painted = run(&mut h, 2_000.);
    assert!((10..=61).contains(&painted), "{painted}");
    let every = h.tick_interval_ms();
    assert!(every.is_some_and(|ms| ms > 30.), "{every:?}");
}

#[test]
fn time_alone_decides_the_picture() {
    let at = |steps: &[f32]| {
        let mut h = host(Companion::new("Juniper").with_state(CompanionState::Thinking));
        h.layout();
        for dt in steps {
            h.dispatch(&Event::Tick { dt_ms: *dt });
        }
        pixels(&mut h)
    };
    assert_eq!(at(&[400.]), at(&[100.; 4]));
    assert_ne!(at(&[400.]), at(&[700.]));
}

#[test]
fn states_blend_from_the_pose_on_screen() {
    // The caption changes at once, so only the figure is compared.
    let asleep = Companion::new("Juniper").with_state(CompanionState::Asleep);
    let mut h = host(asleep.with_caption(false));
    h.layout();
    run(&mut h, 300.);
    let before = pixels(&mut h);
    h.widget.set_state(CompanionState::Happy);
    // Nothing jumps at the change itself.
    assert_eq!(before, pixels(&mut h));
    run(&mut h, 100.);
    let halfway = pixels(&mut h);
    assert_ne!(before, halfway);
    // Reversing halfway starts from what is shown, not from an end.
    h.widget.set_state(CompanionState::Asleep);
    assert_eq!(halfway, pixels(&mut h));
}

#[test]
fn eyes_follow_the_pointer_and_a_given_point() {
    let look = |p: Point| {
        let mut h = host(Companion::new("Juniper"));
        h.layout();
        h.dispatch(&Event::PointerMove(p));
        run(&mut h, 200.);
        pixels(&mut h)
    };
    assert_ne!(look(Point::new(20., 100.)), look(Point::new(180., 100.)));
    let given = |p: Option<Point>| {
        let mut h = host(Companion::new("Juniper").with_follow_pointer(false));
        h.widget.look_at(p);
        h.layout();
        h.dispatch(&Event::PointerMove(Point::new(20., 100.)));
        run(&mut h, 300.);
        pixels(&mut h)
    };
    assert_ne!(given(None), given(Some(Point::new(900., 0.))));
    // Nonsense coordinates are ignored.
    assert_eq!(given(None), given(Some(Point::new(f32::NAN, 0.))));
}

#[test]
fn petting_reacts_to_pointer_keyboard_and_assistive_press() {
    let mut h = host(Companion::new("Juniper"));
    let c = h.layout().bounds.center();
    run(&mut h, 100.);
    let rest = pixels(&mut h);
    assert!(h.dispatch(&down(c)).request_focus);
    run(&mut h, 200.);
    assert_ne!(rest, pixels(&mut h));
    h.dispatch(&up(c));
    assert!(h.widget.take_petted());
    assert!(!h.widget.take_petted());
    run(&mut h, 1_500.);

    // Focus came with the press, so Enter and Space work now.
    for k in [Key::Enter, Key::Character(' ')] {
        h.dispatch(&key(k));
        assert!(h.widget.take_petted(), "{k:?}");
    }
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(h.widget.take_petted());

    // A press outside and a right press do nothing.
    h.dispatch(&down(Point::new(1., 1.)));
    assert!(!h.widget.take_petted());

    let mut quiet = host(Companion::new("Juniper").with_interactive(false));
    quiet.layout();
    quiet.dispatch(&down(c));
    assert!(!quiet.widget.take_petted());
}

#[test]
fn reduced_motion_is_still_and_petting_ends_on_time() {
    let mut h = HeadlessHost::new(
        Companion::new("Juniper").with_state(CompanionState::Thinking),
        still_theme(),
        200,
        200,
        2.,
        false,
    );
    let c = h.layout().bounds.center();
    assert!(!h.is_tick_armed());
    let still = pixels(&mut h);
    h.dispatch(&Event::PointerMove(Point::new(10., 10.)));
    assert_eq!(still, pixels(&mut h));
    assert!(!h.is_tick_armed());
    // A state changes at once.
    h.widget.set_state(CompanionState::Happy);
    h.layout();
    assert!(!h.is_tick_armed());
    let happy = pixels(&mut h);
    assert_ne!(still, happy);
    // The reaction to a touch is one other picture for a second.
    h.dispatch(&down(c));
    h.dispatch(&up(c));
    assert_ne!(happy, pixels(&mut h));
    assert!(h.is_tick_armed());
    run(&mut h, 1_100.);
    assert!(!h.is_tick_armed());
    assert_eq!(happy, pixels(&mut h));
}

#[test]
fn a_resting_character_wakes_when_the_pointer_comes() {
    let mut h = host(Companion::new("Juniper"));
    let c = h.layout().bounds.center();
    run(&mut h, 12_500.);
    assert!(!h.is_tick_armed());
    assert!(h.dispatch(&Event::PointerMove(c)).request_tick);
    run(&mut h, 1_000.);
    assert!(h.is_tick_armed());
}

#[test]
fn assistive_technology_hears_name_state_and_status() {
    let mut w = Companion::new("Juni\u{202E}per").with_state(CompanionState::Waiting);
    w.set_status(Some("Pick a \u{202E}date"));
    let mut h = host(w);
    let node = h.layout();
    let s = node.semantics.as_ref().expect("semantics");
    assert_eq!(s.role, Some(AccessRole::Button));
    assert_eq!(s.name.as_deref(), Some("Juni<U+202E>per"));
    assert_eq!(
        s.value.as_ref().map(AccessValue::display).as_deref(),
        Some("Pick a <U+202E>date")
    );
    assert_eq!(s.live, LivePoliteness::Polite);
    let mut picture = host(Companion::new("Juniper").with_interactive(false));
    let node = picture.layout();
    assert!(!node.interactive);
    assert_eq!(node.semantics.and_then(|s| s.role), Some(AccessRole::Image));
}

#[test]
fn audits_pass_in_every_mode_size_and_preset() {
    for preset in 0..BUILTIN_PRESETS.len() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = ThemeSelection {
                preset_index: preset,
                mode,
                ..ThemeSelection::default()
            }
            .build_theme();
            for compact in [false, true] {
                for size in [
                    CompanionSize::Xs,
                    CompanionSize::Sm,
                    CompanionSize::Md,
                    CompanionSize::Lg,
                ] {
                    for name in ["Juniper", "Atlas", "Wren", "Moss"] {
                        let mut w = Companion::new(name).with_size(size);
                        w.set_status(Some("A status that is far too long for this ".repeat(9)));
                        let mut row = Row::new().push(w);
                        let ctx = UiContext {
                            theme: &theme,
                            focused: None,
                            scale_factor: 1.,
                            compact,
                            focus_visible: false,
                        };
                        let area = Rect::new(0., 0., 240., 240.);
                        let findings = audit_tree(&row.layout(area, &ctx), area, compact);
                        assert!(findings.is_empty(), "{size:?} {compact}: {findings:#?}");
                    }
                }
            }
        }
    }
}

#[test]
fn extreme_input_neither_panics_nor_spills() {
    let mut w = Companion::new("→é　\u{FEFF}".repeat(20_000));
    w.set_status(Some("word\n\t".repeat(20_000)));
    w.set_level(Some(f32::NAN));
    let mut h = host(w);
    for dt in [f32::NAN, f32::INFINITY, -5., 0., 1e12] {
        h.dispatch(&Event::Tick { dt_ms: dt });
        h.layout();
    }
    h.render();
    // No room at all.
    let mut tiny = Companion::new("Juniper");
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: false,
        focus_visible: false,
    };
    tiny.layout(Rect::new(0., 0., 0., 0.), &ctx);
    let mut p = Pixmap::new(8, 8, 2.);
    tiny.paint(&mut p.canvas(), &ctx);
    // Nothing leaves the bounds.
    for state in CompanionState::ALL {
        let mut w = Companion::new("Juniper").with_state(state);
        let area = Rect::new(40., 40., 96., 116.);
        w.layout(area, &ctx);
        let mut p = Pixmap::new(180, 200, 1.);
        w.paint(&mut p.canvas(), &ctx);
        for y in 0..200 {
            for x in 0..180 {
                if !area.inflate(1.).contains(Point::new(x as f32, y as f32)) {
                    assert_eq!(p.pixel(x, y).a, 0, "{state:?} painted at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn no_pose_is_cut_off_at_the_edge_of_its_box() {
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let mut cut = Vec::new();
    for species in Species::ALL {
        for state in CompanionState::ALL {
            for moment in [0., 130., 390., 900., 2_100., 13_000.] {
                let mut w = Companion::new("Juniper")
                    .with_species(species)
                    .with_state(state)
                    .with_caption(false);
                let area = Rect::new(4., 4., 96., 96.);
                w.layout(area, &ctx);
                w.handle_event(&Event::Tick { dt_ms: moment }, &ctx);
                let mut p = Pixmap::new(104, 104, 1.);
                w.paint(&mut p.canvas(), &ctx);
                let edge = (4..100).any(|n| {
                    [(n, 4), (4, n), (99, n)]
                        .into_iter()
                        .any(|(x, y)| p.pixel(x, y).a > 40)
                });
                if edge {
                    cut.push(format!("{species:?} {state:?} at {moment}"));
                }
            }
        }
    }
    assert!(cut.is_empty(), "{cut:#?}");
}

#[test]
fn eyes_stay_on_a_resting_pointer_through_every_layout() {
    let look = |x: f32| {
        let mut h = host(Companion::new("Juniper").with_state(CompanionState::Waiting));
        h.layout();
        h.dispatch(&Event::PointerMove(Point::new(x, 60.)));
        // A window lays out again for every frame it paints.
        run(&mut h, 1_000.);
        pixels(&mut h)
    };
    let (left, right) = (look(1.), look(199.));
    assert_ne!(left, right);
    // Out of the window it is not looked at any more.
    let mut h = host(Companion::new("Juniper").with_state(CompanionState::Waiting));
    h.layout();
    h.dispatch(&Event::PointerMove(Point::new(1., 60.)));
    run(&mut h, 500.);
    h.dispatch(&Event::PointerMove(Point::new(-1., -1.)));
    run(&mut h, 500.);
    let away = pixels(&mut h);
    assert_ne!(away, left);
    let mut never = host(Companion::new("Juniper").with_state(CompanionState::Waiting));
    never.layout();
    run(&mut never, 1_000.);
    assert_eq!(away, pixels(&mut never));
}

#[test]
fn only_the_press_that_pets_it_is_claimed() {
    let mut h = host(Companion::new("Juniper"));
    h.layout();
    let at = h.widget.figure_bounds().center();
    h.dispatch(&down(at));
    let other = Event::PointerUp {
        pos: at,
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    };
    assert!(!h.dispatch(&other).handled);
    assert!(h.dispatch(&up(at)).handled);
    // Still smiling, but a release elsewhere belongs to somebody else.
    assert!(!h.dispatch(&up(Point::new(1., 1.))).handled);
}

#[test]
fn a_character_without_a_name_is_still_an_agent() {
    let mut h = host(Companion::new("  "));
    let shown = character_kit::node(&mut h, "Agent");
    assert_eq!(character_kit::value(&shown), "Idle");
    let long = Companion::new("e\u{301}".repeat(9_000));
    assert!(long.name().len() < 500 && long.name().ends_with("e\u{301}…"));
}

/// What the layout tree reads out, and the caption's strip of the picture.
fn said(h: &mut HeadlessHost<Companion>) -> String {
    character_kit::value(&character_kit::node(h, "Juniper"))
}
fn caption_pixels(h: &mut HeadlessHost<Companion>) -> Vec<u8> {
    let figure = h.widget.figure_bounds();
    let scale = 2.;
    let top = ((figure.bottom() + 1.) * scale).round() as usize;
    let image = h.render();
    image.data[top * image.data.len() / image.height as usize..].to_vec()
}
/// A character that stands idle and has been on screen.
fn shown() -> HeadlessHost<Companion> {
    let mut h = host(Companion::new("Juniper"));
    h.layout();
    h
}

#[test]
fn the_caption_changes_only_when_the_new_pose_is_complete() {
    let mut h = shown();
    let before = caption_pixels(&mut h);
    h.widget.set_state(CompanionState::Thinking);
    h.layout();
    assert_eq!(said(&mut h), "Idle");
    assert_eq!(caption_pixels(&mut h), before);
    run(&mut h, 120.);
    assert_eq!(said(&mut h), "Idle", "half way");
    assert_eq!(caption_pixels(&mut h), before, "half way");
    run(&mut h, 200.);
    assert_eq!(said(&mut h), "Thinking");
    assert_ne!(caption_pixels(&mut h), before);
}

#[test]
fn own_words_for_the_new_state_arrive_with_its_pose_in_either_order() {
    for words_first in [false, true] {
        let mut h = shown();
        if words_first {
            h.widget.set_status(Some("Reading the survey"));
            h.widget.set_state(CompanionState::Working);
        } else {
            h.widget.set_state(CompanionState::Working);
            h.widget.set_status(Some("Reading the survey"));
        }
        h.layout();
        assert_eq!(said(&mut h), "Idle", "words first: {words_first}");
        run(&mut h, 320.);
        assert_eq!(said(&mut h), "Reading the survey");
        // Words without a new pose are news at once.
        h.widget.set_status(Some("Reading the plan"));
        h.layout();
        assert_eq!(said(&mut h), "Reading the plan");
    }
}

#[test]
fn several_changes_in_a_row_show_only_where_they_end() {
    let mut h = shown();
    for state in [
        CompanionState::Thinking,
        CompanionState::Working,
        CompanionState::Happy,
    ] {
        h.widget.set_state(state);
        h.layout();
        run(&mut h, 50.);
        assert_eq!(said(&mut h), "Idle", "{state:?}");
    }
    run(&mut h, 320.);
    assert_eq!(said(&mut h), "Happy");
}

#[test]
fn a_change_cut_off_near_its_end_keeps_the_words_of_the_pose_it_nearly_reached() {
    let mut h = shown();
    h.widget.set_state(CompanionState::Thinking);
    h.layout();
    run(&mut h, 200.);
    assert_eq!(said(&mut h), "Idle");
    h.widget.set_state(CompanionState::Working);
    h.layout();
    assert_eq!(said(&mut h), "Thinking");
    run(&mut h, 320.);
    assert_eq!(said(&mut h), "Working");
}

#[test]
fn going_back_before_the_change_is_done_brings_nothing_new() {
    let mut h = shown();
    h.widget.set_state(CompanionState::Thinking);
    h.layout();
    run(&mut h, 50.);
    h.widget.set_state(CompanionState::Idle);
    h.widget.set_status(Some("Back again"));
    h.layout();
    assert_eq!(said(&mut h), "Back again");
}

#[test]
fn without_motion_pose_and_caption_change_together_at_once() {
    let mut h = character_kit::still(Companion::new("Juniper"), 200, 200);
    h.layout();
    h.widget.set_state(CompanionState::Thinking);
    h.layout();
    assert_eq!(said(&mut h), "Thinking");
}

#[test]
fn a_state_set_before_it_was_ever_shown_is_complete_at_once() {
    let mut late = host(Companion::new("Juniper"));
    late.widget.set_state(CompanionState::Thinking);
    late.layout();
    assert_eq!(said(&mut late), "Thinking");
    let mut early = host(Companion::new("Juniper").with_state(CompanionState::Thinking));
    early.layout();
    assert_eq!(pixels(&mut late), pixels(&mut early));
}

#[test]
fn its_own_ticks_bring_the_caption_and_repaint_it() {
    let mut h = shown();
    h.widget.set_state(CompanionState::Happy);
    h.layout();
    assert!(h.is_tick_armed());
    let mut waited = 0.;
    while said(&mut h) == "Idle" {
        let r = h.step_tick(16.).expect("another frame was asked for");
        waited += 16.;
        if said(&mut h) != "Idle" {
            assert!(r.needs_repaint, "the new caption must be painted");
        }
        assert!(waited < 500.);
    }
    assert_eq!(said(&mut h), "Happy");
    assert!(waited >= 240., "{waited}");
}
