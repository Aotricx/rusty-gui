//! Touch gesture recognizer driven by synthetic timelines.
#![allow(clippy::expect_used, clippy::panic)]
use rusty_gui::{
    event::{Event, MouseButton, TouchPhase},
    geometry::Point,
    input::{GestureConfig, GestureRecognizer},
    runtime::{Clock, FakeClock},
};
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

struct Rig {
    clock: FakeClock,
    g: GestureRecognizer,
}
impl Rig {
    fn new() -> Self {
        Self::with(GestureConfig::new(false))
    }
    fn with(config: GestureConfig) -> Self {
        Self {
            clock: FakeClock::new(),
            g: GestureRecognizer::new(config),
        }
    }
    fn at(&mut self, delta: u64) {
        self.clock.advance(ms(delta));
    }
    fn touch(&mut self, id: u64, phase: TouchPhase, pos: Point) -> Vec<Event> {
        self.g.touch(id, phase, pos, self.clock.now())
    }
    fn tick(&mut self) -> Vec<Event> {
        self.g.tick(self.clock.now())
    }
    fn down(&mut self, id: u64, pos: Point) -> Vec<Event> {
        self.touch(id, TouchPhase::Started, pos)
    }
    fn mv(&mut self, id: u64, pos: Point) -> Vec<Event> {
        self.touch(id, TouchPhase::Moved, pos)
    }
    fn up(&mut self, id: u64, pos: Point) -> Vec<Event> {
        self.touch(id, TouchPhase::Ended, pos)
    }
}

fn kinds(events: &[Event]) -> Vec<&'static str> {
    events
        .iter()
        .map(|e| match e {
            Event::PointerDown { .. } => "down",
            Event::PointerUp { .. } => "up",
            Event::MultiClick { count: 2, .. } => "multi2",
            Event::MultiClick { count: 3, .. } => "multi3",
            Event::Scroll { .. } => "scroll",
            Event::LongPress { .. } => "long",
            Event::Magnify { .. } => "magnify",
            Event::Rotate { .. } => "rotate",
            _ => "other",
        })
        .collect()
}

#[test]
fn quick_tap_synthesizes_a_left_click_on_release() {
    let mut r = Rig::new();
    assert!(r.down(1, p(10., 10.)).is_empty(), "no click until release");
    r.at(80);
    let events = r.up(1, p(12., 11.));
    assert_eq!(kinds(&events), ["down", "up"]);
    assert!(matches!(
        events[0],
        Event::PointerDown {
            button: MouseButton::Left,
            pos,
            ..
        } if pos == p(12., 11.)
    ));
    assert!(!r.g.needs_tick());
}

#[test]
fn small_drift_within_slop_is_still_a_tap_but_beyond_it_is_a_pan() {
    let mut r = Rig::new();
    r.down(1, p(0., 0.));
    assert!(r.mv(1, p(6., 6.)).is_empty());
    r.at(50);
    assert_eq!(kinds(&r.up(1, p(6., 6.))), ["down", "up"]);

    let mut r = Rig::new();
    r.down(1, p(0., 0.));
    r.at(16);
    let e = r.mv(1, p(0., -30.));
    assert_eq!(kinds(&e), ["scroll"]);
    assert!(
        matches!(e[0], Event::Scroll { delta_y, .. } if delta_y == 30.),
        "finger up scrolls content down"
    );
}

#[test]
fn compact_config_widens_the_slop() {
    let mut r = Rig::with(GestureConfig::new(true));
    r.down(1, p(0., 0.));
    assert!(r.mv(1, p(0., 14.)).is_empty());
    assert_eq!(kinds(&r.mv(1, p(0., 20.))), ["scroll"]);
}

#[test]
fn double_and_triple_tap_follow_mouse_multiclick_semantics() {
    let mut r = Rig::new();
    let tap = |r: &mut Rig, gap: u64, at: Point| {
        r.at(gap);
        r.down(1, at);
        r.at(40);
        r.up(1, at)
    };
    assert_eq!(kinds(&tap(&mut r, 0, p(5., 5.))), ["down", "up"]);
    assert_eq!(
        kinds(&tap(&mut r, 120, p(8., 5.))),
        ["down", "multi2", "up"]
    );
    assert_eq!(
        kinds(&tap(&mut r, 120, p(8., 5.))),
        ["down", "multi3", "up"]
    );
    assert_eq!(
        kinds(&tap(&mut r, 120, p(8., 5.))),
        ["down", "up"],
        "count restarts after three"
    );
    // Too slow or too far apart is a fresh single tap.
    assert_eq!(kinds(&tap(&mut r, 400, p(8., 5.))), ["down", "up"]);
    assert_eq!(kinds(&tap(&mut r, 100, p(200., 5.))), ["down", "up"]);
}

#[test]
fn long_press_fires_once_at_the_deadline_and_suppresses_the_tap() {
    let mut r = Rig::new();
    r.down(1, p(30., 40.));
    let due = r.g.next_deadline().expect("pending");
    assert!(r.g.needs_tick());
    r.at(499);
    assert!(r.tick().is_empty());
    r.at(1);
    assert!(r.clock.now() >= due);
    let e = r.tick();
    assert_eq!(kinds(&e), ["long"]);
    assert!(matches!(e[0], Event::LongPress { pos } if pos == p(30., 40.)));
    assert!(r.tick().is_empty(), "fires once");
    assert!(!r.g.needs_tick() && r.g.next_deadline().is_none());
    r.at(100);
    assert!(r.up(1, p(30., 40.)).is_empty(), "no click after long press");
}

#[test]
fn a_held_finger_carries_what_the_long_press_took() {
    let mut r = Rig::new();
    r.down(1, p(30., 40.));
    r.at(500);
    assert_eq!(kinds(&r.tick()), ["long"]);
    assert!(
        r.mv(1, p(32., 41.)).is_empty(),
        "a finger is never quite still"
    );
    assert_eq!(r.mv(1, p(90., 40.)), [Event::PointerMove(p(90., 40.))]);
    assert_eq!(r.mv(1, p(91., 40.)), [Event::PointerMove(p(91., 40.))]);
    assert_eq!(kinds(&r.up(1, p(95., 40.))), ["up"]);
}

#[test]
fn long_press_due_at_release_is_delivered_before_the_release_resolves() {
    let mut r = Rig::new();
    r.down(1, p(1., 1.));
    r.at(600);
    assert_eq!(kinds(&r.up(1, p(1., 1.))), ["long"]);
}

#[test]
fn moving_before_the_deadline_cancels_the_long_press() {
    let mut r = Rig::new();
    r.down(1, p(0., 0.));
    r.at(100);
    r.mv(1, p(40., 0.));
    r.at(600);
    assert!(r.tick().is_empty());
}

fn fling(r: &mut Rig) -> Vec<Event> {
    r.down(1, p(100., 300.));
    let mut y = 300.;
    for _ in 0..6 {
        r.at(16);
        y -= 16.;
        r.mv(1, p(100., y));
    }
    r.at(16);
    r.up(1, p(100., y))
}

#[test]
fn fast_release_coasts_with_monotonic_decay_and_stops() {
    let mut r = Rig::new();
    assert!(fling(&mut r).is_empty());
    assert!(r.g.is_coasting() && r.g.needs_tick());
    let mut deltas = Vec::new();
    for _ in 0..400 {
        r.at(16);
        for e in r.tick() {
            match e {
                Event::Scroll {
                    delta_y, delta_x, ..
                } => {
                    assert_eq!(delta_x, 0.);
                    deltas.push(delta_y);
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        if !r.g.is_coasting() {
            break;
        }
    }
    assert!(!r.g.is_coasting(), "inertia ends");
    assert!(deltas.len() > 5, "coasted for several frames");
    assert!(deltas.iter().all(|d| *d > 0.), "same direction, no bounce");
    assert!(
        deltas.windows(2).all(|w| w[1] <= w[0] + 1e-3),
        "monotonically decelerating: {deltas:?}"
    );
}

#[test]
fn coasting_distance_is_independent_of_frame_rate() {
    let total = |step: u64| {
        let mut r = Rig::new();
        fling(&mut r);
        let mut sum = 0.;
        for _ in 0..(2000 / step) {
            r.at(step);
            for e in r.tick() {
                if let Event::Scroll { delta_y, .. } = e {
                    sum += delta_y;
                }
            }
        }
        sum
    };
    let (a, b) = (total(8), total(33));
    assert!((a - b).abs() / a < 0.08, "{a} vs {b}");
}

#[test]
fn reduced_motion_and_disabled_momentum_stop_dead() {
    let mut r = Rig::new();
    r.g.set_reduced_motion(true);
    fling(&mut r);
    assert!(!r.g.is_coasting() && !r.g.needs_tick());
    let mut r = Rig::with(GestureConfig {
        momentum: false,
        ..GestureConfig::new(false)
    });
    fling(&mut r);
    assert!(!r.g.is_coasting());
    // Switching reduced motion on mid-fling ends the inertia.
    let mut r = Rig::new();
    fling(&mut r);
    r.g.set_reduced_motion(true);
    assert!(!r.g.is_coasting());
}

#[test]
fn held_still_or_slow_release_does_not_fling() {
    let mut r = Rig::new();
    r.down(1, p(0., 100.));
    r.at(16);
    r.mv(1, p(0., 60.));
    r.at(300); // rests before lifting
    r.up(1, p(0., 60.));
    assert!(!r.g.is_coasting());

    let mut r = Rig::new();
    r.down(1, p(0., 100.));
    for i in 1..=6 {
        r.at(50);
        r.mv(1, p(0., 100. - 2. * i as f32 - 12.));
    }
    r.at(10);
    r.up(1, p(0., 80.));
    assert!(!r.g.is_coasting(), "below the minimum fling speed");
}

#[test]
fn touching_a_coasting_list_stops_it_without_clicking() {
    let mut r = Rig::new();
    fling(&mut r);
    r.at(32);
    r.tick();
    assert!(r.g.is_coasting());
    assert!(r.down(2, p(50., 50.)).is_empty());
    assert!(!r.g.is_coasting());
    r.at(40);
    assert!(r.up(2, p(50., 50.)).is_empty(), "stop-touch is not a click");
    r.at(40);
    r.down(3, p(50., 50.));
    r.at(40);
    assert_eq!(
        kinds(&r.up(3, p(50., 50.))),
        ["down", "up"],
        "next tap clicks"
    );
}

#[test]
fn two_finger_pinch_and_twist_emit_magnify_and_rotate() {
    let mut r = Rig::new();
    r.down(1, p(100., 100.));
    r.down(2, p(200., 100.));
    r.at(16);
    let e = r.mv(2, p(300., 100.)); // distance 100 -> 200
    assert_eq!(kinds(&e), ["magnify"]);
    assert!(
        matches!(e[0], Event::Magnify { delta, pos } if (delta - 1.).abs() < 1e-5 && pos == p(200., 100.))
    );
    r.at(16);
    let e = r.mv(2, p(100., 300.)); // swings from +x to +y: quarter turn clockwise on screen
    let turn = e
        .iter()
        .find_map(|e| match e {
            Event::Rotate { delta, .. } => Some(*delta),
            _ => None,
        })
        .expect("rotate");
    assert!((turn - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "{turn}");
    // A pinch never clicks, scrolls or coasts.
    r.at(16);
    assert!(r.up(2, p(100., 300.)).is_empty());
    assert!(r.up(1, p(100., 100.)).is_empty());
    assert!(!r.g.is_touching() && !r.g.is_coasting());
}

#[test]
fn rotation_wraps_across_the_branch_cut() {
    let mut r = Rig::new();
    r.down(1, p(0., 0.));
    r.down(2, p(-100., 1.)); // angle just under +pi
    let e = r.mv(2, p(-100., -1.)); // crosses to just over -pi
    let turn = e
        .iter()
        .find_map(|e| match e {
            Event::Rotate { delta, .. } => Some(*delta),
            _ => None,
        })
        .expect("rotate");
    assert!(
        turn.abs() < 0.05,
        "small turn, not a full revolution: {turn}"
    );
}

#[test]
fn second_finger_cancels_pending_tap_and_pan_without_momentum() {
    let mut r = Rig::new();
    r.down(1, p(0., 0.));
    r.down(2, p(50., 0.));
    r.at(40);
    assert!(r.up(2, p(50., 0.)).is_empty());
    assert!(r.up(1, p(0., 0.)).is_empty(), "no tap after a multi-touch");

    let mut r = Rig::new();
    r.down(1, p(0., 200.));
    for i in 1..=4 {
        r.at(16);
        r.mv(1, p(0., 200. - 20. * i as f32));
    }
    r.down(2, p(80., 100.));
    r.up(2, p(80., 100.));
    r.at(10);
    r.up(1, p(0., 120.));
    assert!(!r.g.is_coasting());
}

#[test]
fn cancelled_contacts_produce_nothing_and_reset() {
    let mut r = Rig::new();
    r.down(1, p(3., 3.));
    assert!(r.touch(1, TouchPhase::Cancelled, p(3., 3.)).is_empty());
    assert!(!r.g.is_touching() && !r.g.needs_tick());
    r.at(40);
    assert!(r.up(1, p(3., 3.)).is_empty());
    r.down(1, p(0., 0.));
    r.g.cancel();
    assert!(!r.g.is_touching());
}

#[test]
fn unknown_or_duplicate_contacts_are_ignored() {
    let mut r = Rig::new();
    assert!(r.mv(9, p(1., 1.)).is_empty());
    assert!(r.up(9, p(1., 1.)).is_empty());
    r.down(1, p(0., 0.));
    assert!(r.down(1, p(0., 0.)).is_empty());
    r.at(30);
    assert_eq!(kinds(&r.up(1, p(0., 0.))), ["down", "up"]);
}
