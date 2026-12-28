//! Real input paths on the play cards.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn samples() -> Vec<Box<dyn Widget>> {
    vec![
        Box::new(PoolTable::new((0.2, 0.5), [(3, 0.7, 0.5)])),
        Box::new(DartBoard::new(301)),
        Box::new(BowlingLane::new([true; 10])),
        Box::new(ClimbingWall::new([(0.2, 0.8), (0.6, 0.4)])),
        Box::new(RaceCircuit::new([(7, 0.1), (12, 0.6)])),
        Box::new(FootballPitch::new([(1, 0.1, 0.5), (8, 0.6, 0.3)])),
        Box::new(PrizeClaw::new(["Fox", "Bear"])),
        Box::new(FireworkShow::new(3)),
        Box::new(FishingLake::new([3., 6., 2.])),
        Box::new(WineCellar::new([("Rose", 2022, 2), ("Red", 2019, 5)])),
    ]
}
#[test]
fn cards_fit_and_announce_the_move_then_let_tab_go() {
    for (i, w) in samples().into_iter().enumerate() {
        let w = shared(w);
        for (width, height) in [
            (136, 160),
            (160, 160),
            (280, 160),
            (340, 160),
            (320, 360),
            (390, 360),
        ] {
            for mut t in [Theme::default_light(), Theme::default_dark()] {
                for compact in [false, true] {
                    for d in [Density::Compact, Density::Comfortable] {
                        t.spacing = Spacing::for_density(d);
                        t.motion.reduced = compact;
                        let mut h =
                            HeadlessHost::new(w.clone(), t.clone(), width, height, 1., compact)
                                .with_padding(Insets::all(0.));
                        h.layout();
                        let faults = h.audit();
                        assert!(faults.is_empty(), "{i} {width} {faults:?}");
                        h.render();
                        assert!(!h.is_tick_armed());
                        h.press_key(Key::Tab);
                        let before = h.accessibility_tree().root.label.clone();
                        h.press_key(Key::ArrowRight);
                        h.layout();
                        assert_ne!(before, h.accessibility_tree().root.label, "card {i}");
                        h.press_key(Key::ArrowLeft);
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
fn host<W: Widget>(card: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(card, Theme::default_dark(), 340, 360, 1., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
fn field<W: Widget>(h: &mut HeadlessHost<W>) -> Rect {
    h.accessibility_tree()
        .iter()
        .find(|n| n.access_role == AccessRole::Slider)
        .unwrap()
        .bounds
}
fn tap<W: Widget>(h: &mut HeadlessHost<W>, pos: Point) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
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
}
#[test]
fn bull_and_double_twenty_report_hits_without_changing_the_remaining_score() {
    let mut h = host(DartBoard::new(301));
    let r = field(&mut h);
    tap(&mut h, r.center());
    assert_eq!(h.widget.points(), 50);
    assert!(h.widget.take_move().is_some());
    tap(&mut h, Point::new(r.center().x, r.y + r.height * 0.11));
    assert_eq!(h.widget.points(), 40);
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("301"));
}
#[test]
fn car_selection_survives_a_change_in_race_order() {
    let mut h = host(RaceCircuit::new([(4, 1.2), (6, 1.1)]));
    h.press_key(Key::Tab);
    h.press_key(Key::End);
    assert_eq!(h.widget.take_move(), Some(1));
    h.widget.set_positions([(6, 1.4), (4, 1.3)]);
    h.layout();
    assert_eq!(h.widget.value(), 0);
    assert!(h.accessibility_tree().root.label.contains("Car 6"));
    assert_eq!(h.widget.take_move(), None);
}

#[test]
fn claw_previews_the_prize_and_cancel_sends_nothing() {
    let mut h = host(PrizeClaw::new(["Fox", "Bear", "Cat"]));
    let r = field(&mut h);
    for phase in [
        TouchPhase::Started,
        TouchPhase::Moved,
        TouchPhase::Cancelled,
    ] {
        h.dispatch(&Event::Touch {
            id: 1,
            phase,
            pos: Point::new(r.right() - 10., r.center().y),
        });
        if phase == TouchPhase::Moved {
            assert_eq!(h.widget.value(), 2);
        }
    }
    assert_eq!(h.widget.value(), 0);
    assert_eq!(h.widget.take_move(), None);
    let id = h
        .accessibility_tree()
        .iter()
        .find(|n| n.access_role == AccessRole::Slider)
        .unwrap()
        .id;
    h.perform_accessibility_action(id, &AccessAction::Increment);
    assert_eq!(h.widget.take_move(), Some(1));
    h.layout();
    assert!(h.accessibility_tree().root.label.contains("Bear"));
}
#[test]
fn launching_rests_after_one_burst_or_immediately_with_reduced_motion() {
    for reduced in [false, true] {
        let mut h = host(FireworkShow::new(5));
        h.theme.motion.reduced = reduced;
        let r = field(&mut h);
        tap(&mut h, r.center());
        assert_eq!(h.widget.take_move(), Some(2));
        assert_eq!(h.is_tick_armed(), !reduced);
        for _ in 0..16 {
            h.step_tick(20.);
        }
        assert!(!h.is_tick_armed());
    }
}

#[test]
fn live_timing_does_not_take_the_keyboard_away() {
    let mut h = host(RaceCircuit::new([(1, 1.1), (2, 1.2), (3, 1.3)]));
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    h.widget.set_positions([(1, 1.2), (2, 1.3), (3, 1.4)]);
    h.layout();
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.take_move(), Some(2));
}
#[test]
fn empty_or_missing_feeds_offer_no_moves() {
    let mut h = host(FishingLake::new([]));
    for missing in [false, true] {
        if missing {
            h.widget.set_depths([1., 2.]);
            h.widget.set_state(GlanceState::Missing("Away".into()));
        }
        h.layout();
        h.render();
        assert!(h.audit().is_empty());
        h.press_key(Key::Tab);
        h.press_key(Key::End);
        assert_eq!(h.widget.take_move(), None);
        assert!(!h.accessibility_tree().iter().any(|n| n.interactive));
    }
}

#[test]
fn tapping_the_drawn_object_selects_its_feed_entry() {
    macro_rules! choose {
        ($card:expr,$x:expr,$y:expr,$expected:expr) => {{
            let mut h = host($card);
            let r = field(&mut h);
            let pos = Point::new(r.x + $x * r.width, r.y + $y * r.height);
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                h.dispatch(&Event::Touch { id: 1, phase, pos });
            }
            assert_eq!(
                h.widget.take_move(),
                Some($expected),
                "{}",
                stringify!($card)
            );
            assert_eq!(h.widget.take_move(), None);
        }};
    }
    choose!(ClimbingWall::new([(0.1, 0.9), (0.8, 0.1)]), 0.8, 0.1, 1);
    choose!(
        FootballPitch::new([(1, 0.1, 0.5), (2, 0.4, 0.7), (3, 0.8, 0.4)]),
        0.4,
        0.7,
        1
    );
    choose!(RaceCircuit::new([(3, 0.), (8, 0.5)]), 0.5, 0.15, 1);
    choose!(
        WineCellar::new([("A", 2021, 2), ("B", 2019, 0)]),
        0.5,
        0.75,
        1
    );
    choose!(FishingLake::new([2., 6., 3.]), 0.82, 0.55, 2);
    choose!(BowlingLane::new([true; 10]), 0.5, 0.67, 19);
    choose!(PoolTable::new((0.5, 0.5), []), 0.5, 0.1, 270);
}

#[test]
fn release_still_follows_the_tapped_car_after_an_overtake() {
    let mut h = host(RaceCircuit::new([(3, 0.), (8, 0.5)]));
    let r = field(&mut h);
    let pos = Point::new(r.center().x, r.y + r.height * 0.15);
    h.dispatch(&Event::Touch {
        id: 1,
        phase: TouchPhase::Started,
        pos,
    });
    h.widget.set_positions([(8, 0.51), (3, 0.01)]);
    h.layout();
    h.dispatch(&Event::Touch {
        id: 1,
        phase: TouchPhase::Ended,
        pos,
    });
    assert_eq!(h.widget.take_move(), Some(0));
}

#[test]
fn scrolling_the_claw_out_of_view_stops_frames() {
    let mut h = host(PrizeClaw::new(["Bear", "Cat"]));
    let r = field(&mut h);
    tap(&mut h, r.center());
    assert!(h.widget.wants_tick());
    let mut page = Pixmap::new(340, 720, 1.);
    let mut canvas = page.canvas();
    canvas.push_clip(Rect::new(0., 400., 340., 320.));
    h.widget.paint(&mut canvas, &h.context());
    assert!(!h.widget.wants_tick());
    assert!(!h.dispatch(&Event::Tick { dt_ms: 100. }).needs_repaint);
    canvas.pop_clip();
    h.widget.paint(&mut canvas, &h.context());
    assert!(h.widget.wants_tick());
    h.theme.motion.reduced = true;
    h.layout();
    assert!(!h.widget.wants_tick());
}

#[test]
fn the_route_names_both_ends_and_the_hold_under_your_hand() {
    let mut h = host(ClimbingWall::new([(0.3, 0.9), (0.6, 0.5), (0.4, 0.1)]));
    assert!(h.accessibility_tree().root.label.contains("Start"));
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert!(h.accessibility_tree().root.label.contains("Crimp"));
    h.press_key(Key::End);
    assert!(h.accessibility_tree().root.label.contains("Top"));
}

#[test]
fn medium_formation_shows_shirt_numbers_and_you_can_pick_them() {
    for width in [280, 340] {
        let mut h = HeadlessHost::new(
            FootballPitch::new([(1, 0.05, 0.5), (10, 0.6, 0.25), (11, 0.75, 0.75)]),
            Theme::default_dark(),
            width,
            160,
            1.,
            true,
        )
        .with_padding(Insets::all(0.));
        h.layout();
        let scene = h.record_scene();
        for (index, number) in ["1", "10", "11"].iter().enumerate() {
            let run = scene
                .commands
                .iter()
                .find_map(|command| match &command.primitive {
                    rusty_gui::scene::Primitive::TextRun(run) if run.text == *number => Some(run),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing shirt {number}"));
            let pos = Point::new(
                run.origin.x + run.font_size / 2.,
                run.origin.y + run.font_size / 2.,
            );
            tap(&mut h, pos);
            assert_eq!(h.widget.take_move(), Some(index));
        }
    }
}
