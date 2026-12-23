//! `CompanionPeek`: the child keeps working, ducking, covered eyes, gaze and stillness.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

fn field() -> CompanionPeek<TextBox> {
    CompanionPeek::new(
        "Juniper",
        TextBox::new()
            .with_label("Message")
            .with_placeholder("Message Juniper"),
    )
}

#[test]
fn the_field_below_keeps_every_event_and_its_place() {
    let mut h = host(field(), 360, 120);
    let root = h.layout();
    let child = h.widget.child().id();
    assert_eq!(h.widget.id(), child);
    let area = |n: &LayoutNode| {
        n.children
            .iter()
            .find(|c| c.id == child)
            .map(|c| c.bounds)
            .expect("child")
    };
    let before = area(&root);
    click(&mut h, before.center());
    h.dispatch(&Event::TextInput("hello".into()));
    assert_eq!(h.widget.child().value(), "hello");
    h.widget.set_ducked(true);
    run(&mut h, 600.);
    let after = h.layout();
    assert_eq!(before, area(&after));
}

#[test]
fn ducking_takes_it_out_of_sight_and_lets_the_window_sleep() {
    let mut h = host(field().with_state(CompanionState::Thinking), 360, 120);
    h.layout();
    run(&mut h, 200.);
    let up = pixels(&mut h);
    h.widget.set_ducked(true);
    run(&mut h, 600.);
    let gone = pixels(&mut h);
    assert_ne!(up, gone);
    assert!(!h.is_tick_armed());
    assert_eq!(value(&node(&mut h, "Juniper")), "Out of sight");
    let mut other = host(field().with_ducked(true), 360, 120);
    assert_eq!(gone, pixels(&mut other));
    h.widget.set_ducked(false);
    h.layout();
    assert!(h.is_tick_armed());
}

#[test]
fn pressing_it_makes_it_duck_for_a_moment() {
    let mut h = host(field(), 360, 120);
    let at = node(&mut h, "Juniper").bounds.center();
    click(&mut h, at);
    assert!(h.widget.is_ducked());
    run(&mut h, 2_000.);
    assert!(!h.widget.is_ducked());
}

#[test]
fn covered_eyes_never_follow_anything() {
    let mut h = host(field().with_eyes_covered(true), 360, 120);
    h.layout();
    run(&mut h, 13_000.);
    let calm = pixels(&mut h);
    let status = value(&node(&mut h, "Juniper"));
    assert_eq!(status, "Not looking");
    let mut open = host(field(), 360, 120);
    open.layout();
    run(&mut open, 13_000.);
    assert_ne!(calm, pixels(&mut open));
}

#[test]
fn eyes_follow_the_pointer_and_a_given_point() {
    let look = |x: f32| {
        let mut h = host(field().with_position(0.5), 360, 120);
        h.layout();
        h.dispatch(&Event::PointerMove(Point::new(x, 100.)));
        run(&mut h, 300.);
        pixels(&mut h)
    };
    assert_ne!(look(2.), look(358.));
}

#[test]
fn reduced_motion_shows_each_state_at_once() {
    let mut h = still(field(), 360, 120);
    h.layout();
    assert!(!h.is_tick_armed());
    let up = pixels(&mut h);
    h.widget.set_eyes_covered(true);
    h.layout();
    assert!(!h.is_tick_armed());
    let covered = pixels(&mut h);
    assert_ne!(up, covered);
    h.widget.set_ducked(true);
    h.layout();
    let gone = pixels(&mut h);
    assert_ne!(covered, gone);
    assert!(!h.is_tick_armed());
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[120, 360], 160, field);
}

#[test]
fn hostile_input_is_bounded() {
    abuse(
        CompanionPeek::new(
            "→é　\u{202E}".repeat(9_000),
            TextBox::new().with_label("Message"),
        )
        .with_position(f32::NAN),
    );
}

#[test]
fn it_stops_looking_when_the_pointer_leaves() {
    let play = |steps: &[Point]| {
        let mut h = host(field().with_position(0.5), 360, 120);
        h.layout();
        for at in steps {
            h.dispatch(&Event::PointerMove(*at));
            run(&mut h, 400.);
        }
        run(&mut h, 800. - 400. * steps.len() as f32);
        pixels(&mut h)
    };
    let near = Point::new(2., 60.);
    assert_ne!(play(&[near, near]), play(&[]));
    assert!(play(&[near, Point::new(-1., -1.)]) == play(&[]));
}

#[test]
fn a_new_state_is_read_out_only_when_its_pose_is_complete() {
    let mut h = host(field(), 360, 120);
    h.layout();
    h.widget.set_state(CompanionState::Thinking);
    assert_eq!(value(&node(&mut h, "Juniper")), "Idle");
    run(&mut h, 400.);
    assert_eq!(value(&node(&mut h, "Juniper")), "Thinking");
}
