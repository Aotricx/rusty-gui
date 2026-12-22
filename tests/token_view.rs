//! Behavior, accessibility and geometry of `TokenView`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use rusty_gui::{AccessAction, AccessRole, AccessValue};
use support::*;

fn tokens() -> Vec<ScoredToken> {
    vec![
        ScoredToken::new("Use", 0.97),
        ScoredToken::new(" a", 0.93),
        ScoredToken::new(" lock", 0.41).with_alternatives([
            (" queue", 0.33),
            (" mutex", 0.12),
            (" lock", 0.41),
        ]),
        ScoredToken::new(" around", 0.72),
        ScoredToken::new(" the", 0.99),
        ScoredToken::new(" token", 0.88),
        ScoredToken::new(" cache", 0.18).with_alternatives([(" store", 0.44)]),
        ScoredToken::new(".", 0.95),
        ScoredToken::new("\n", 0.5),
        ScoredToken::new("Then", 0.61),
    ]
}
fn view() -> TokenView {
    TokenView::new(tokens()).with_branching(true)
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("tokens", view);
    audit_all("plain", || TokenView::new(tokens()));
    audit_all("empty", || TokenView::new(vec![]));
    audit_all("one", || {
        TokenView::new(vec![ScoredToken::new("Hi", f32::NAN)])
    });
    audit_all("long", || {
        TokenView::new(
            (0..900)
                .map(|i| ScoredToken::new(format!(" w{i}"), (i % 100) as f32 / 100.))
                .collect(),
        )
    });
}

#[test]
fn starts_at_the_first_uncertain_token_and_steps_with_the_keyboard() {
    let mut h = host(view());
    assert_eq!(h.widget.current(), Some(2));
    focus(&mut h);
    // The first stop is the button, the second the text.
    keys(&mut h, &[Key::Tab, Key::ArrowRight]);
    assert_eq!(h.widget.current(), Some(3));
    keys(&mut h, &[Key::ArrowLeft, Key::ArrowLeft]);
    assert_eq!(h.widget.current(), Some(1));
    keys(&mut h, &[Key::End]);
    assert_eq!(h.widget.current(), Some(9));
    keys(&mut h, &[Key::ArrowUp]);
    assert_eq!(
        h.widget.current(),
        Some(0),
        "the token above the last line's start"
    );
    keys(&mut h, &[Key::ArrowDown, Key::ArrowDown]);
    assert_eq!(h.widget.current(), Some(9));
    keys(&mut h, &[Key::Home]);
    assert_eq!(h.widget.current(), Some(0));
}

#[test]
fn next_uncertain_wraps_around() {
    let mut h = host(view());
    let mut seen = vec![h.widget.current()];
    for _ in 0..3 {
        click_on(&mut h, "Next uncertain");
        seen.push(h.widget.current());
    }
    assert_eq!(seen, [Some(2), Some(6), Some(8), Some(2)]);
}

#[test]
fn hover_previews_and_a_click_stays() {
    let mut h = host(view());
    let at = h.widget.token_bounds(6, &h.context())[0].center();
    h.dispatch(&Event::PointerMove(at));
    assert!(find(&mut h, "“store”").is_some(), "{:?}", names(&mut h));
    h.dispatch(&Event::PointerMove(Point::new(-9., -9.)));
    assert!(find(&mut h, "“queue”").is_some());
    click(&mut h, at);
    h.dispatch(&Event::PointerMove(Point::new(-9., -9.)));
    assert_eq!(h.widget.current(), Some(6));
}

#[test]
fn choosing_an_alternative_reports_the_branch_only_when_asked_for() {
    let mut h = host(view());
    click_on(&mut h, "“queue”");
    assert_eq!(
        h.widget.take_event(),
        Some(TokenEvent::Branch {
            token: 2,
            text: " queue".into()
        })
    );
    let mut h = host(TokenView::new(tokens()));
    assert!(!node(&mut h, "“queue”").interactive);
}

#[test]
fn a_screen_reader_steps_through_tokens() {
    let mut h = host(view());
    let n = node(&mut h, "Tokens");
    assert_eq!(n.access_role, AccessRole::Slider);
    let Some(AccessValue::Number {
        now,
        min,
        max,
        text,
        ..
    }) = n.value
    else {
        panic!("no value");
    };
    assert_eq!((now, min, max), (3., 1., 10.));
    assert_eq!(text.as_deref(), Some("“lock”, 41%, unsure"));
    h.perform_accessibility_action(n.id, &AccessAction::Increment);
    assert_eq!(h.widget.current(), Some(3));
    h.perform_accessibility_action(n.id, &AccessAction::Decrement);
    assert_eq!(h.widget.current(), Some(2));
}

#[test]
fn tokens_stream_in_without_asking_for_frames() {
    let mut h = host(TokenView::new(vec![]));
    assert!(find(&mut h, "No tokens yet").is_some());
    for t in tokens() {
        h.widget.push_token(t);
    }
    fit(&mut h);
    assert_still(&mut h);
    assert_eq!(h.widget.average(), 0.714);
}

#[test]
fn hostile_and_odd_tokens_stay_readable() {
    let mut h = host(TokenView::new(vec![
        ScoredToken::new("a\u{202E}b", 2.),
        ScoredToken::new("   ", -1.),
        ScoredToken::new("\t\r\n", 0.2),
        ScoredToken::new("", 0.2),
        ScoredToken::new("é→\u{3000}\u{feff}", 0.2),
    ]));
    focus(&mut h);
    keys(
        &mut h,
        &[
            Key::Tab,
            Key::Home,
            Key::ArrowRight,
            Key::ArrowRight,
            Key::ArrowRight,
            Key::ArrowDown,
            Key::ArrowUp,
        ],
    );
    h.render();
    assert!(names(&mut h).iter().all(|n| !n.contains('\u{202E}')));
    assert_gpu(&mut h);
}

#[test]
fn a_very_long_text_says_what_is_left_out() {
    let mut h = host(TokenView::new(
        (0..9000).map(|_| ScoredToken::new(" x", 0.9)).collect(),
    ));
    assert!(find(&mut h, "Only the first 5000 of 9000 tokens are shown").is_some());
}
