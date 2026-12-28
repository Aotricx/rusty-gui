//! Real input paths on the play cards.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn samples() -> Vec<Box<dyn Widget>> {
    vec![
        Box::new(PoolTable::new((0.2, 0.5), [(3, 0.7, 0.5)])),
        Box::new(DartBoard::new(301)),
        Box::new(BowlingLane::new([true; 10])),
        Box::new(ClimbingWall::new([(0.2, 0.8), (0.6, 0.4)])),
        Box::new(RaceCircuit::new([(7, 0.1), (12, 0.6)])),
        Box::new(FootballPitch::new([(1, 0.1, 0.5), (8, 0.6, 0.3)])),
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
