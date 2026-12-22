//! Behavior, accessibility and geometry of `ResponseCompare`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use rusty_gui::{AccessRole, AccessibilityTree};
use support::*;

const A: &str =
    "Use a lock around the token cache. It is the smallest change and keeps callers as they are.";
const B: &str =
    "Use a queue for every refresh. It is the smallest change and keeps callers as they are.";

fn two() -> ResponseCompare {
    ResponseCompare::new(vec![
        ComparedAnswer::new("a", "Swift 3")
            .with_text(A)
            .with_duration_ms(1800)
            .with_cost(0.0042),
        ComparedAnswer::new("b", "Atlas Large")
            .with_text(B)
            .with_duration_ms(6400)
            .with_cost(0.021),
    ])
}
fn streaming() -> ResponseCompare {
    ResponseCompare::new(vec![
        ComparedAnswer::new("a", "Swift 3").with_text(A),
        ComparedAnswer::new("b", "Atlas Large")
            .with_text("Use a queue")
            .with_state(AnswerState::Writing),
        ComparedAnswer::new("c", "Pico")
            .with_state(AnswerState::Failed("The model is overloaded".into())),
        ComparedAnswer::new("d", "Nova").with_state(AnswerState::Waiting),
    ])
    .with_prompt("How do I fix the refresh race?")
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("two", two);
    audit_all("four", streaming);
    audit_all("none", || ResponseCompare::new(vec![]));
    audit_all("one", || {
        ResponseCompare::new(vec![ComparedAnswer::new("a", "Swift")])
    });
    audit_all("blind", || two().with_blind(true));
    audit_all("long", || {
        ResponseCompare::new(vec![
            ComparedAnswer::new(
                "a",
                "A model with a name that never seems to come to an end at all".repeat(4),
            )
            .with_text("word ".repeat(3000)),
            ComparedAnswer::new("b", "Unbroken")
                .with_text("x".repeat(4000))
                .with_cost(f64::INFINITY),
        ])
    });
}

#[test]
fn differing_passages_are_found_and_named() {
    let mut h = host(two());
    assert_eq!(h.widget.differences("a"), ["lock around the token cache"]);
    assert_eq!(h.widget.differences("b"), ["queue for every refresh"]);
    let n = node(&mut h, "Answer A, Swift 3");
    assert!(
        n.description
            .is_some_and(|d| d.contains("lock around the token cache"))
    );
    click_on(&mut h, "Mark differences");
    assert!(h.widget.differences("a").is_empty());
}

#[test]
fn answers_that_share_nothing_say_so_instead_of_marking_everything() {
    let mut h = host(ResponseCompare::new(vec![
        ComparedAnswer::new("a", "One").with_text("Boil water, add pasta and salt."),
        ComparedAnswer::new("b", "Two").with_text("Preheat oven; slice tomatoes thinly."),
    ]));
    assert!(h.widget.differences("a").is_empty());
    assert!(find(&mut h, "The answers share almost no wording").is_some());
}

#[test]
fn votes_by_pointer_keyboard_and_assistive_press_and_can_be_taken_back() {
    let mut h = host(two());
    click_on(&mut h, "Prefer A");
    assert_eq!(
        h.widget.take_event(),
        Some(CompareEvent::Voted(Some(AnswerVote::Answer("a".into()))))
    );
    assert_eq!(h.widget.vote(), Some(&AnswerVote::Answer("a".into())));
    assert_eq!(
        node(&mut h, "Prefer A").states.pressed,
        Some(rusty_gui::Toggled::True)
    );
    click_on(&mut h, "Prefer A");
    assert_eq!(h.widget.take_event(), Some(CompareEvent::Voted(None)));

    focus(&mut h);
    keys(&mut h, &[Key::End, Key::Enter]);
    assert_eq!(h.widget.vote(), Some(&AnswerVote::Neither));
    assistive_press(&mut h, "Tie");
    assert_eq!(h.widget.vote(), Some(&AnswerVote::Tie));
}

#[test]
fn blind_mode_hides_names_until_the_vote() {
    let mut h = host(two().with_blind(true));
    let shown = names(&mut h).join("\n");
    assert!(!shown.contains("Swift"), "{shown}");
    click_on(&mut h, "Prefer B");
    assert!(names(&mut h).join("\n").contains("Atlas Large"));
}

#[test]
fn streaming_shimmers_then_settles_and_a_stopped_answer_reports() {
    let mut h = host_at(streaming(), Theme::default_dark(), 1200, false);
    assert!(h.is_tick_armed());
    assert!(
        find(&mut h, "Prefer B").is_none(),
        "no vote while an answer is being written"
    );
    assert_eq!(run(&mut h, 160.), 10);
    click_on(&mut h, "Stop B");
    assert_eq!(h.widget.take_event(), Some(CompareEvent::Stop("b".into())));
    click_on(&mut h, "Try C again");
    assert_eq!(h.widget.take_event(), Some(CompareEvent::Retry("c".into())));
    h.widget.push_text("b", " for every refresh.");
    h.widget.set_state("b", AnswerState::Done);
    h.widget.set_state("d", AnswerState::Stopped);
    fit(&mut h);
    run(&mut h, 32.);
    assert_still(&mut h);
    assert!(find(&mut h, "Prefer B").is_some());
}

#[test]
fn reduced_motion_is_still_and_says_the_same() {
    let mut h = reduced(streaming());
    assert_still(&mut h);
    assert!(find(&mut h, "Writing").is_some());
}

#[test]
fn narrow_layout_shows_one_answer_behind_tabs() {
    let mut h = host_at(two(), Theme::default_light(), 390, true);
    let tab = node(&mut h, "B, Atlas Large");
    assert_eq!(tab.access_role, AccessRole::Tab);
    assert!(find(&mut h, "Answer B").is_none());
    focus(&mut h);
    // The first stop is the difference switch, then the tabs.
    keys(&mut h, &[Key::Tab, Key::ArrowRight]);
    assert!(find(&mut h, "Answer B, Atlas Large").is_some());
    keys(&mut h, &[Key::ArrowLeft]);
    assert!(find(&mut h, "Answer A, Swift 3").is_some());
}

#[test]
fn long_answers_fold_and_say_so() {
    let mut h = host(ResponseCompare::new(vec![
        ComparedAnswer::new("a", "One").with_text("line\n".repeat(60)),
        ComparedAnswer::new("b", "Two").with_text("line\n"),
    ]));
    let short = h.height;
    click_on(&mut h, "Show whole answers");
    assert!(h.height > short + 400);
    click_on(&mut h, "Show less");
    assert_eq!(h.height, short);
}

#[test]
fn text_from_a_model_cannot_disguise_itself() {
    let mut h = host(ResponseCompare::new(vec![
        ComparedAnswer::new("a", "good\u{202E}lived").with_text("run \u{202E}gpj.exe"),
        ComparedAnswer::new("b", "x\ny").with_text("é→\u{3000}\u{feff} fine"),
    ]));
    h.render();
    let tree: AccessibilityTree = h.accessibility_tree();
    assert!(tree.iter().all(|n| !n.label.contains('\u{202E}')));
}

#[test]
fn stays_on_the_gpu_path() {
    assert_gpu(&mut host(two()));
    assert_gpu(&mut host(streaming()));
}

#[test]
fn a_vote_does_not_survive_a_retry() {
    let mut h = host(two().with_blind(true));
    click_on(&mut h, "Prefer A");
    while h.widget.take_event().is_some() {}
    h.widget.set_state("a", AnswerState::Waiting);
    assert_eq!(h.widget.vote(), None);
    assert_eq!(h.widget.take_event(), Some(CompareEvent::Voted(None)));
    assert!(!names(&mut h).join("\n").contains("Swift"));
    h.widget.set_state("a", AnswerState::Waiting);
    assert_eq!(h.widget.take_event(), None, "only once");
    h.widget.push_text("a", "Better.");
    assert_eq!(h.widget.text("a"), Some("Better."));
    assert_eq!(h.widget.text("z"), None);
}

#[test]
fn small_amounts_keep_the_digits_that_tell_them_apart() {
    let shown = |cost| {
        let a = ComparedAnswer::new("a", "A").with_text("x").with_cost(cost);
        let b = ComparedAnswer::new("b", "B").with_text("x").with_cost(9.);
        let mut h = host(ResponseCompare::new(vec![a, b]));
        drawn(&mut h).into_iter().map(|d| d.0).collect::<Vec<_>>()
    };
    for (cost, text) in [
        (0., "$0.00"),
        (0.00001, "under $0.0001"),
        (0.0042, "$0.0042"),
        (0.021, "$0.021"),
        (0.5, "$0.50"),
    ] {
        let all = shown(cost);
        assert!(all.iter().any(|t| t.starts_with(text)), "{text}: {all:?}");
    }
}
