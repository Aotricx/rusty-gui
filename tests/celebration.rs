//! `Celebration`: plays once, ends in its still form, and is one with reduced motion.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

fn done() -> Celebration {
    Celebration::new("Release is out")
        .with_detail("All 214 checks passed")
        .with_action("Open the notes")
}

#[test]
fn it_plays_once_and_stops() {
    let mut h = host(done(), 420, 380);
    h.layout();
    assert!(h.is_tick_armed());
    assert!(!h.widget.is_settled());
    run(&mut h, 400.);
    let middle = pixels(&mut h);
    run(&mut h, 1_300.);
    assert!(h.widget.is_settled());
    assert!(!h.is_tick_armed());
    let end = pixels(&mut h);
    assert_ne!(middle, end);
    assert_eq!(run(&mut h, 500.), 0);
    // An earlier goal starts where a new one ends.
    let mut old = host(done().settled(), 420, 380);
    assert_eq!(end, pixels(&mut old));
    h.widget.replay();
    h.layout();
    assert!(h.is_tick_armed());
}

#[test]
fn reduced_motion_is_the_final_picture() {
    let mut h = still(done(), 420, 380);
    h.layout();
    assert!(!h.is_tick_armed());
    assert!(h.widget.is_settled());
    let mut moving = host(done().settled(), 420, 380);
    assert_eq!(pixels(&mut h), pixels(&mut moving));
}

#[test]
fn seeds_repeat_and_differ() {
    let at = |seed, ms| {
        let mut h = host(done().with_seed(seed), 420, 380);
        h.layout();
        run(&mut h, ms);
        pixels(&mut h)
    };
    assert_eq!(at(1, 500.), at(1, 500.));
    assert_ne!(at(1, 500.), at(2, 500.));
}

#[test]
fn an_agent_takes_part_and_comes_to_rest() {
    let mut h = host(done().with_agent("Juniper"), 420, 380);
    h.layout();
    run(&mut h, 1_000.);
    let mut medal = host(done(), 420, 380);
    medal.layout();
    run(&mut medal, 1_000.);
    assert_ne!(pixels(&mut medal), pixels(&mut h));
    run(&mut h, 13_000.);
    assert!(!h.is_tick_armed());
}

#[test]
fn the_button_works_with_pointer_keyboard_and_assistive_press() {
    let mut h = host(done(), 420, 380);
    let n = node(&mut h, "Open the notes");
    click(&mut h, n.bounds.center());
    assert!(h.widget.take_action());
    assert!(!h.widget.take_action());
    let mut h = host(done(), 420, 380);
    h.layout();
    press(&mut h, Key::Tab);
    press(&mut h, Key::Enter);
    assert!(h.widget.take_action());
    let mut h = host(done(), 420, 380);
    let n = node(&mut h, "Open the notes");
    h.perform_accessibility_action(n.id, &AccessAction::Press);
    assert!(h.widget.take_action());
}

#[test]
fn the_goal_is_announced_as_one_message() {
    let mut h = host(done(), 420, 380);
    let root = h.layout();
    let all = format!("{root:?}");
    assert!(all.contains("Release is out") && all.contains("All 214 checks passed"));
    assert!(all.contains("Polite"));
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[140, 420], 460, done);
    audit_everywhere(&[320], 400, || done().with_agent("Juniper"));
}

#[test]
fn hostile_input_is_bounded() {
    abuse(
        Celebration::new("→é　\u{202E}".repeat(9_000))
            .with_detail("word\n".repeat(20_000))
            .with_agent("")
            .with_action("x".repeat(20_000)),
    );
}

#[test]
fn the_character_rests_with_the_picture() {
    let made = || Celebration::new("Done").with_agent("Juniper");
    let mut h = host(made(), 400, 400);
    h.layout();
    assert!(h.is_tick_armed());
    run(&mut h, 2_200.);
    assert!(!h.is_tick_armed(), "two seconds are enough");
    let end = pixels(&mut h);
    // Starting at the end is the same picture, whichever way it is built, and never moves.
    for w in [
        made().settled(),
        Celebration::new("Done").settled().with_agent("Juniper"),
    ] {
        let mut done = host(w, 400, 400);
        done.layout();
        assert!(!done.is_tick_armed());
        assert!(end == pixels(&mut done));
    }
}

#[test]
fn a_button_without_a_word_is_left_out() {
    let mut h = host(Celebration::new("Done").with_action(" "), 400, 400);
    assert_eq!(h.layout().children.len(), 1);
}
