//! Behavior, accessibility and geometry of `PromptTemplate`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{AccessAction, AccessRole};
use support::*;

const TEXT: &str = "Write a {{tone}} reply to {{name}} about {{topic}} in at most {{words}} words. Sign it as {{name}}'s host.";

fn template() -> PromptTemplate {
    PromptTemplate::new(TEXT)
        .with_title("Reply to a guest")
        .with_variable(
            PromptVariable::new("tone")
                .with_label("Tone")
                .with_choices(["friendly", "formal", "short"]),
        )
        .with_variable(
            PromptVariable::new("name")
                .with_label("Guest")
                .with_hint("First name is enough"),
        )
        .with_variable(
            PromptVariable::new("topic")
                .with_label("Topic")
                .with_max_chars(20),
        )
        .with_variable(
            PromptVariable::new("words")
                .with_label("Length")
                .with_number(20, 400)
                .with_value("120"),
        )
}
fn filled() -> PromptTemplate {
    let mut t = template();
    t.set_value("tone", "friendly");
    t.set_value("name", "Ada");
    t.set_value("topic", "a late arrival");
    t
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("empty", template);
    audit_all("filled", filled);
    audit_all("invalid", || {
        let mut t = filled();
        t.set_value("words", "9000");
        t.set_value("topic", "a topic that is much longer than it may be");
        t
    });
    audit_all("no variables", || PromptTemplate::new("Say hello."));
    audit_all("nothing", || PromptTemplate::new(""));
    audit_all("long", || {
        PromptTemplate::new(format!(
            "{} {{{{x}}}} {}",
            "y".repeat(900),
            "word ".repeat(300)
        ))
        .with_variable(
            PromptVariable::new("x")
                .with_label("A label that is far too long for a small inline field to hold")
                .with_value("v".repeat(500)),
        )
    });
}

#[test]
fn tab_moves_through_the_variables_and_typing_edits_in_place() {
    let mut h = host(template());
    focus(&mut h);
    keys(&mut h, &[Key::Tab]);
    type_text(&mut h, "Ada");
    assert_eq!(h.widget.value("name"), Some("Ada"));
    assert!(h.widget.take_changed());
    keys(&mut h, &[Key::Tab]);
    type_text(&mut h, "a late train");
    h.dispatch(&shift(Key::Tab));
    type_text(&mut h, "!");
    assert_eq!(h.widget.value("name"), Some("Ada!"));
    assert_eq!(h.widget.value("topic"), Some("a late train"));
}

#[test]
fn enter_goes_on_and_ends_at_the_button() {
    let mut h = host(filled());
    focus(&mut h);
    keys(&mut h, &[Key::Enter, Key::Enter, Key::Enter, Key::Enter]);
    assert_eq!(h.widget.take_submitted(), None);
    keys(&mut h, &[Key::Enter]);
    assert_eq!(
        h.widget.take_submitted().as_deref(),
        Some(
            "Write a friendly reply to Ada about a late arrival in at most 120 words. Sign it as Ada's host."
        )
    );
}

#[test]
fn arrows_and_chips_pick_a_choice() {
    let mut h = host(template());
    focus(&mut h);
    keys(&mut h, &[Key::ArrowDown]);
    assert_eq!(h.widget.value("tone"), Some("friendly"));
    keys(&mut h, &[Key::ArrowDown]);
    assert_eq!(h.widget.value("tone"), Some("formal"));
    keys(&mut h, &[Key::ArrowUp]);
    assert_eq!(h.widget.value("tone"), Some("friendly"));
    click_on(&mut h, "short");
    assert_eq!(h.widget.value("tone"), Some("short"));
    let n = node(&mut h, "Tone");
    assert_eq!(n.access_role, AccessRole::ComboBox);
    h.perform_accessibility_action(n.id, &AccessAction::Decrement);
    assert_eq!(h.widget.value("tone"), Some("formal"));
}

#[test]
fn a_prompt_with_gaps_or_wrong_values_is_not_sent() {
    let mut h = host(template());
    click_on(&mut h, "Use prompt");
    assert_eq!(h.widget.take_submitted(), None);
    assert!(
        find(&mut h, "Tone is needed").is_some(),
        "{:?}",
        names(&mut h)
    );
    let mut t = filled();
    t.set_value("words", "9000");
    let mut h = host(t);
    assert_eq!(h.widget.rendered(), None);
    click_on(&mut h, "Use prompt");
    assert!(find(&mut h, "Length must be between 20 and 400").is_some());
    let mut t = filled();
    t.set_value("topic", "123456789012345678901234");
    assert_eq!(
        t.problem("topic").as_deref(),
        Some("Topic is 4 characters too long")
    );
}

#[test]
fn values_are_never_read_as_a_template() {
    let mut t = filled();
    t.set_value("name", "{{topic}}");
    assert!(
        t.rendered()
            .is_some_and(|r| r.contains("reply to {{topic}} about a late arrival"))
    );
}

#[test]
fn broken_braces_stay_text() {
    for text in [
        "{{",
        "}}",
        "{{}}",
        "{{a",
        "{{ a b? }}",
        "{ {a} }",
        "é{{\u{3000}}}",
    ] {
        let t = PromptTemplate::new(text);
        assert_eq!(t.rendered().as_deref(), Some(text));
    }
    let t = PromptTemplate::new("{".repeat(200_000));
    assert!(t.rendered().is_some());
}

#[test]
fn an_optional_variable_may_stay_empty() {
    let t =
        PromptTemplate::new("Hi {{name}}!").with_variable(PromptVariable::new("name").optional());
    assert_eq!(t.rendered().as_deref(), Some("Hi !"));
}

#[test]
fn a_screen_reader_sets_a_value_and_clear_empties_all() {
    let mut h = host(filled());
    let n = node(&mut h, "Guest");
    assert_eq!(n.access_role, AccessRole::TextBox);
    h.perform_accessibility_action(n.id, &AccessAction::SetValueText("Grace".into()));
    assert_eq!(h.widget.value("name"), Some("Grace"));
    click_on(&mut h, "Clear");
    assert_eq!(h.widget.value("name"), Some(""));
    assert_eq!(
        h.widget.value("words"),
        Some("120"),
        "back to the starting value"
    );
}

#[test]
fn only_the_caret_ticks() {
    let mut h = host(filled());
    assert_still(&mut h);
    click_on(&mut h, "Guest");
    assert!(h.is_tick_armed());
    let mut h = reduced(filled());
    click_on(&mut h, "Guest");
    assert_still(&mut h);
}

#[test]
fn the_focus_ring_keeps_clear_of_the_words_beside_it() {
    let mut h = host(filled());
    let slot = node(&mut h, "Guest").bounds;
    let ctx = h.context();
    let ring = ctx.theme.focus_offset + ctx.theme.focus_width;
    let size = ctx.theme.type_scale.copy;
    let mut compared = 0;
    for (text, r) in drawn(&mut h) {
        let same_row = r.y < slot.bottom() && r.bottom() > slot.y;
        let words = rusty_gui::font::measure_text(text.trim_end(), size, FontWeight::Medium).width;
        if same_row && r.x < slot.x {
            let gap = slot.x - (r.x + words);
            assert!(gap >= ring + 2., "{text:?} ends {gap} before the gap");
            compared += 1;
        }
    }
    assert!(compared > 0);
}

#[test]
fn its_height_stays_right_while_a_gap_has_the_keyboard() {
    let mut h = host(template());
    focus(&mut h);
    let height = |h: &mut HeadlessHost<PromptTemplate>| {
        let room = Constraints::loose(Size::new(600., f32::INFINITY));
        h.widget.measure(room, &h.context()).height
    };
    let with_options = height(&mut h);
    h.dispatch(&press(Key::Tab));
    // Before anything is laid out again, as a host measures it.
    let at_once = height(&mut h);
    h.layout();
    assert_eq!(at_once, height(&mut h));
    assert!(at_once < with_options, "a text has no row of options");
}

#[test]
fn the_prompt_says_exactly_what_the_gaps_show() {
    let start = PromptVariable::new("b").with_value("one\r\ntwo");
    let mut t = PromptTemplate::new("{{a}} and {{b}}").with_variable(start);
    t.set_value("a", "x\ny\u{202e}z");
    let shown = "x y<U+202E>z and one two";
    assert_eq!(t.rendered().as_deref(), Some(shown));
    assert_eq!(t.value("a"), Some("x y<U+202E>z"));
    let mut h = host(t);
    assert!(drawn(&mut h).iter().all(|(t, _)| !t.contains('\u{202e}')));
}

#[test]
fn a_gap_without_words_still_has_a_name() {
    let empty = PromptVariable::new("tone")
        .with_label(" ")
        .with_choices(["", "formal"]);
    let mut h = host(PromptTemplate::new("Be {{tone}}").with_variable(empty));
    assert!(find(&mut h, "tone").is_some());
    assert!(h.audit().is_empty());
    assert!(find(&mut h, "formal").is_some());
}

#[test]
fn enter_while_composing_stays_in_the_gap() {
    let mut h = host(template());
    click_on(&mut h, "Guest");
    h.dispatch(&Event::Ime(rusty_gui::ImeEvent::Preedit {
        text: "に".into(),
        selection: None,
        replacement: None,
    }));
    keys(&mut h, &[Key::Enter]);
    type_text(&mut h, "Ada");
    assert!(h.widget.value("name").is_some_and(|v| v.contains("Ada")));
    assert_eq!(h.widget.value("topic"), Some(""));
}
