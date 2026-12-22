//! `CompanionBubble`: streaming, wrapping, answers, focus, stillness and hostile text.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

fn bubble() -> CompanionBubble {
    CompanionBubble::new(Companion::new("Juniper"))
}
const ANSWERS: [&str; 3] = ["Yes", "No", "Show me first"];

#[test]
fn text_arrives_at_a_reading_pace_and_then_rests() {
    let mut w = bubble();
    w.say("All tests pass. Shall I open the pull request now?");
    let mut h = host(w, 420, 200);
    h.layout();
    assert!(h.widget.is_speaking());
    let first = pixels(&mut h);
    run(&mut h, 300.);
    let middle = pixels(&mut h);
    assert_ne!(first, middle);
    run(&mut h, 4_000.);
    assert!(!h.widget.is_speaking());
    // Everything comes to rest, the character included.
    run(&mut h, 13_000.);
    assert!(!h.is_tick_armed());
    assert_eq!(run(&mut h, 200.), 0);
}

#[test]
fn words_already_said_are_there_from_the_first_frame() {
    let w = bubble()
        .with_text("All tests pass. Open it?")
        .with_answers(["Yes", "No"]);
    let mut h = host(w, 420, 200);
    let l = h.layout();
    assert!(!h.widget.is_speaking());
    assert!(named(&l, "Yes").is_some());
    // The next line is spoken as usual.
    h.widget.say("Done.");
    assert!(h.widget.is_speaking());
}

#[test]
fn a_stream_grows_and_ends_when_told() {
    let mut w = bubble();
    w.begin();
    let mut h = host(w, 420, 240);
    h.layout();
    assert!(h.widget.is_speaking());
    for word in ["One ", "two ", "three"] {
        h.widget.push(word);
        run(&mut h, 200.);
    }
    assert_eq!(h.widget.text(), "One two three");
    run(&mut h, 3_000.);
    // Still open: more could come.
    assert!(h.widget.is_speaking());
    h.widget.finish();
    run(&mut h, 200.);
    assert!(!h.widget.is_speaking());
}

#[test]
fn reduced_motion_shows_all_text_at_once() {
    let mut w = bubble();
    w.say("All tests pass.");
    let mut h = still(w, 420, 200);
    h.layout();
    assert!(!h.is_tick_armed());
    let shown = pixels(&mut h);
    run(&mut h, 2_000.);
    assert_eq!(shown, pixels(&mut h));
}

#[test]
fn an_answer_is_given_by_pointer_keyboard_and_assistive_press() {
    let make = || {
        let mut w = bubble().with_answers(ANSWERS);
        w.say("Go?");
        let mut h = still(w, 420, 260);
        h.layout();
        h
    };
    let mut h = make();
    let at = node(&mut h, "No").bounds.center();
    click(&mut h, at);
    assert_eq!(h.widget.take_answer().as_deref(), Some("No"));
    assert_eq!(h.widget.take_answer(), None);
    // The question is answered, so the choices are gone.
    let root = h.layout();
    assert!(named(&root, "Yes").is_none());

    let mut h = make();
    let mut given = None;
    for _ in 0..6 {
        press(&mut h, Key::Tab);
        press(&mut h, Key::Enter);
        given = h.widget.take_answer();
        if given.is_some() {
            break;
        }
    }
    assert_eq!(given.as_deref(), Some("Yes"));

    let mut h = make();
    let id = node(&mut h, "Show me first").id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(h.widget.take_answer().as_deref(), Some("Show me first"));
}

#[test]
fn answers_wait_until_the_question_is_complete() {
    let mut w = bubble().with_answers(ANSWERS);
    w.say("Shall I open the pull request for this change now?");
    let mut h = host(w, 420, 260);
    let before = h.layout();
    run(&mut h, 5_000.);
    let after = h.layout();
    assert!(named(&after, "Yes").is_some());
    // The room is reserved from the start: nothing below jumps.
    assert_eq!(before.bounds, after.bounds);
}

#[test]
fn text_is_read_as_a_whole_and_shown_as_plain_text() {
    let mut w = bubble();
    w.say("Hello \u{202E}evil\u{0007}");
    let mut h = still(w, 420, 200);
    let root = h.layout();
    let all = format!("{root:?}");
    assert!(!all.contains('\u{202E}'), "{all}");
    assert!(all.contains("<U+202E>"), "{all}");
    assert_eq!(h.widget.text(), "Hello <U+202E>evil<U+0007>");
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[240, 480], 400, || {
        let mut w = bubble().with_answers(ANSWERS);
        w.say(
            "I read the three reports. Two of them agree. "
                .repeat(4)
                .as_str(),
        );
        w
    });
    audit_everywhere(&[320], 200, bubble);
}

#[test]
fn hostile_input_is_bounded() {
    let mut w = bubble().with_answers((0..200).map(|n| format!("{n} ").repeat(400)));
    w.say(&"→é　\u{FEFF}word\n".repeat(50_000));
    abuse(w);
    let mut w = bubble();
    w.say(&"a".repeat(1 << 20));
    let mut h = still(w, 320, 400);
    let root = h.layout();
    // A page of text never fills the window; it scrolls in its own place.
    assert!(root.bounds.height <= 400.);
    h.render();
}

#[test]
fn reading_back_holds_its_place_while_words_arrive() {
    let mut h = host(CompanionBubble::new(Companion::new("Juniper")), 420, 400);
    let line = "One more line of a long reply that goes on.\n";
    h.widget.push(&line.repeat(30));
    h.layout();
    run(&mut h, 8_000.);
    let words = node(&mut h, "Says").bounds;
    h.dispatch(&Event::PointerMove(words.center()));
    h.dispatch(&Event::Scroll {
        pos: words.center(),
        delta_x: 0.,
        delta_y: -200.,
        modifiers: Modifiers::default(),
    });
    h.layout();
    let text = |h: &mut rusty_gui::platform::headless::HeadlessHost<CompanionBubble>| {
        let image = h.render();
        let row = image.width as usize * 4;
        // Only the words: the thumb moves, and so may the character.
        let (x0, x1) = (words.x as usize * 2, words.right() as usize * 2);
        (words.y as usize * 2..words.bottom() as usize * 2)
            .flat_map(|y| image.data[y * row + x0 * 4..y * row + x1 * 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let before = text(&mut h);
    h.widget.push(&line.repeat(6));
    run(&mut h, 3_000.);
    assert!(before == text(&mut h), "the lines being read moved");
}

#[test]
fn the_keyboard_goes_on_after_an_answer() {
    let make = |interactive| {
        let who = Companion::new("Juniper").with_interactive(interactive);
        let talk = CompanionBubble::new(who).with_text("Shall I?");
        let mut h = host(talk.with_answers(["Yes", "", "No"]), 420, 240);
        h.layout();
        h
    };
    let mut h = make(true);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.take_answer().as_deref(), Some("Yes"));
    press(&mut h, Key::Enter);
    assert!(h.widget.companion_mut().take_petted());
    // A picture is no stop: the first Tab reaches the answers, and with them goes the focus.
    let mut h = make(false);
    press(&mut h, Key::Tab);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.take_answer().as_deref(), Some("No"));
    assert_eq!(h.focused, None);
}

#[test]
fn the_same_answers_again_do_not_break_a_press() {
    let talk = bubble().with_text("Shall I?").with_answers(ANSWERS);
    let mut h = host(talk, 420, 240);
    let at = node(&mut h, ANSWERS[0]).bounds.center();
    h.dispatch(&down(at));
    h.widget.set_answers(ANSWERS);
    h.layout();
    h.dispatch(&up(at));
    assert_eq!(h.widget.take_answer().as_deref(), Some(ANSWERS[0]));
}

#[test]
fn assistive_technology_can_focus_words_that_scroll() {
    let who = Companion::new("Juniper").with_interactive(false);
    let mut h = host(
        CompanionBubble::new(who).with_text(&"A line.\n".repeat(40)),
        420,
        400,
    );
    let id = node(&mut h, "Says").id;
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Focus)
            .handled
    );
    let before = pixels(&mut h);
    press(&mut h, Key::Home);
    assert_ne!(before, pixels(&mut h));
}
