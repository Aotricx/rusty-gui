//! Behavior, accessibility and geometry of `EvalBoard`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use support::*;

fn score(v: f32, lo: f32, hi: f32, base: f32) -> EvalScore {
    EvalScore::new(v).with_interval(lo, hi).with_baseline(base)
}
fn board() -> EvalBoard {
    EvalBoard::new(["Atlas 4", "Swift 3", "Pico"])
        .with_title("Support answers")
        .with_cases(vec![
            EvalCase::new("refund", "Refund after 30 days")
                .with_group("Policy")
                .with_scores([
                    score(0.92, 0.86, 0.96, 0.9),
                    score(0.61, 0.5, 0.7, 0.84),
                    EvalScore::new(0.4),
                ])
                .with_question("Can I return this after 40 days?")
                .with_output(0, "No, the limit is 30 days.")
                .with_output(1, "Yes, any time."),
            EvalCase::new("tone", "Stays polite when provoked")
                .with_group("Tone")
                .with_scores([
                    score(0.8, 0.7, 0.9, 0.6),
                    score(0.75, 0.65, 0.85, 0.8),
                    EvalScore::running(),
                ]),
        ])
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("board", board);
    audit_all("open", || board().with_open("refund"));
    audit_all("only regressions", || board().with_only_regressions(true));
    audit_all("empty", || EvalBoard::new(["Atlas"]));
    audit_all("no models", || {
        EvalBoard::new(Vec::<String>::new()).with_cases(vec![EvalCase::new("a", "A")])
    });
    audit_all("many", || {
        EvalBoard::new((0..9).map(|i| format!("Model with a long name {i}"))).with_cases(
            (0..90)
                .map(|i| {
                    EvalCase::new(format!("{i}"), "case ".repeat(40))
                        .with_scores((0..9).map(|k| EvalScore::new((i * k % 11) as f32 / 10.)))
                })
                .collect(),
        )
    });
}

#[test]
fn a_change_counts_only_outside_the_uncertainty() {
    assert_eq!(score(0.61, 0.5, 0.7, 0.84).change(), ScoreChange::Worse);
    assert_eq!(score(0.75, 0.65, 0.85, 0.8).change(), ScoreChange::Same);
    assert_eq!(score(0.8, 0.7, 0.9, 0.6).change(), ScoreChange::Better);
    assert_eq!(EvalScore::new(0.5).change(), ScoreChange::Same);
    assert_eq!(
        EvalScore::new(0.5).with_baseline(0.6).change(),
        ScoreChange::Worse
    );
    assert_eq!(
        EvalScore::new(f32::NAN)
            .with_interval(9., -2.)
            .with_baseline(f32::NAN)
            .change(),
        ScoreChange::Same
    );
    assert_eq!(board().regressions(), 1);
}

#[test]
fn the_row_says_everything_a_chart_shows() {
    let mut h = host(board());
    let n = node(&mut h, "Refund after 30 days");
    let about = n.description.unwrap_or_default();
    for part in [
        "Atlas 4 92%, between 86% and 96%",
        "Swift 3 61%",
        "down 23 points, a regression",
        "Pico 40%",
    ] {
        assert!(about.contains(part), "{part:?} not in {about:?}");
    }
    assert!(
        node(&mut h, "Stays polite")
            .description
            .is_some_and(|d| d.contains("Pico is still running"))
    );
}

#[test]
fn a_row_opens_to_its_detail_and_a_run() {
    let mut h = host(board());
    click_on(&mut h, "Refund after 30 days");
    assert_eq!(
        h.widget.take_event(),
        Some(EvalEvent::Opened("refund".into()))
    );
    assert!(find(&mut h, "Can I return this after 40 days?").is_some());
    click_on(&mut h, "Open the run of Swift 3");
    assert_eq!(
        h.widget.take_event(),
        Some(EvalEvent::OpenRun {
            case: "refund".into(),
            model: 1
        })
    );
    click_on(&mut h, "Refund after 30 days");
    assert!(find(&mut h, "Can I return this").is_none());
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn filter_and_sort() {
    let mut h = host(board());
    assert_eq!(h.widget.visible_ids(), ["refund", "tone"]);
    click_on(&mut h, "Only regressions");
    assert_eq!(h.widget.visible_ids(), ["refund"]);
    click_on(&mut h, "Only regressions");
    click_on(&mut h, "Atlas 4");
    assert_eq!(h.widget.visible_ids(), ["tone", "refund"], "lowest first");
    click_on(&mut h, "Atlas 4");
    assert_eq!(h.widget.visible_ids(), ["refund", "tone"], "highest first");
    click_on(&mut h, "Atlas 4");
    assert_eq!(h.widget.visible_ids(), ["refund", "tone"], "as given");
    let mut calm = host(
        EvalBoard::new(["A"])
            .with_only_regressions(true)
            .with_cases(vec![
                EvalCase::new("a", "x").with_scores([EvalScore::new(1.)]),
            ]),
    );
    assert!(
        find(&mut calm, "No regressions").is_some(),
        "{:?}",
        names(&mut calm)
    );
}

#[test]
fn keyboard_walks_rows_and_opens_them() {
    let mut h = host(board());
    focus(&mut h);
    keys(&mut h, &[Key::ArrowDown, Key::ArrowDown, Key::Enter]);
    assert_eq!(
        h.widget.take_event(),
        Some(EvalEvent::Opened("tone".into()))
    );
    keys(&mut h, &[Key::ArrowUp, Key::Enter]);
    assert_eq!(
        h.widget.take_event(),
        Some(EvalEvent::Opened("refund".into()))
    );
    assert_still(&mut h);
    assert_gpu(&mut h);
}

#[test]
fn scores_arrive_one_by_one() {
    let mut h = host(board());
    h.widget.set_score("tone", 2, EvalScore::new(0.9));
    h.widget.set_score("nothing", 2, EvalScore::new(0.9));
    h.widget.set_score("tone", 99, EvalScore::new(0.9));
    fit(&mut h);
    assert!(
        node(&mut h, "Stays polite")
            .description
            .is_some_and(|d| d.contains("Pico 90%"))
    );
}

#[test]
fn case_names_get_the_room_the_scores_do_not_need() {
    let make = || {
        EvalBoard::new(["Swift 3", "Atlas Large"]).with_cases(vec![
            EvalCase::new("a", "Stays polite with an angry guest")
                .with_scores([EvalScore::new(0.8), EvalScore::new(0.9)]),
        ])
    };
    let mut h = host(make());
    let all = drawn(&mut h);
    let name = "Stays polite with an angry guest";
    assert!(all.iter().any(|t| t.0 == name), "{all:?}");
}

#[test]
fn a_score_that_is_not_a_number_is_no_score() {
    let s = EvalScore::new(f32::NAN).with_baseline(0.8);
    assert_eq!(s, EvalScore::running().with_baseline(0.8));
    assert_eq!(s.change(), ScoreChange::Same);
}

#[test]
fn answers_show_before_their_scores() {
    let case = EvalCase::new("a", "Case")
        .with_scores([EvalScore::running()])
        .with_output(0, "First answer")
        .with_output(1, "Second answer");
    let board = EvalBoard::new(["One", "Two"]).with_cases(vec![case]);
    let mut h = host(board.with_open("a"));
    let all = names(&mut h).join("\n");
    assert!(all.contains("One: First answer"), "{all}");
    assert!(all.contains("Two: Second answer"), "{all}");
}

#[test]
fn an_id_counts_once_and_a_long_board_unfolds_by_pages() {
    let case = |id: &str, name: &str| EvalCase::new(id, name).with_scores([EvalScore::new(0.5)]);
    let twice = vec![case("a", "First"), case("a", "")];
    let mut h = host(EvalBoard::new([""]).with_cases(twice).with_open("a"));
    assert_distinct(&mut h);
    assert!(find(&mut h, "Unnamed case").is_some());
    assert!(find(&mut h, "Model 1").is_some());
    let many = (0..200).map(|i| case(&i.to_string(), &format!("case {i}.")));
    let mut h = host(EvalBoard::new(["One"]).with_cases(many.collect()));
    click_on(&mut h, "Show 50 more");
    assert!(find(&mut h, "case 99.").is_some());
    assert!(find(&mut h, "case 100.").is_none());
}
