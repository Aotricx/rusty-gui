//! The saved rule and the controls that change it.
use QueryOp::*;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn fields() -> Vec<QueryField> {
    vec![
        QueryField::new("owner", "Owner", QueryKind::Text),
        QueryField::new("due", "Due", QueryKind::Date),
        QueryField::new("score", "Score", QueryKind::Number),
        QueryField::new("open", "Open", QueryKind::YesNo),
        QueryField::new(
            "team",
            "Team",
            QueryKind::Choice(vec!["Ink".into(), "Clay".into()]),
        ),
    ]
}
fn rule() -> QueryRule {
    QueryRule::All(vec![
        QueryRule::test("open", Is, "true"),
        QueryRule::Any(vec![
            QueryRule::test("owner", Empty, ""),
            QueryRule::test("due", Before, "2028-03-01"),
        ]),
    ])
}
#[test]
fn nested_rule_checks_typed_values_and_explains_the_choice() {
    let q = QueryBuilder::new(fields()).with_value(rule());
    let applies = |open, owner, due| {
        q.matches(|k| match k {
            "open" => Some(open),
            "due" => Some(due),
            "owner" => owner,
            _ => None,
        })
    };
    assert!(applies("true", None, "2028-04-10"));
    assert!(applies("true", Some("Lia"), "2028-02-29"));
    assert!(!applies("true", Some("Lia"), "2028-02-30"));
    assert!(!applies("false", None, "2028-01-01"));
    let summary = q.summary();
    assert!(
        summary.contains(" and (") && summary.contains(" or ") && !summary.contains('\n'),
        "{summary}"
    );
    let v = QueryRule::All(vec![
        QueryRule::test("score", Greater, "9"),
        QueryRule::test("owner", Contains, "in"),
        QueryRule::test("team", Is, "Ink"),
    ]);
    assert!(v.matches(&fields(), |k| Some(match k {
        "score" => "10",
        "owner" => "Lin",
        _ => "Ink",
    })));
    assert!(!v.matches(&fields(), |_| Some("2")));
}
#[test]
fn broken_or_empty_filters_never_let_a_record_through() {
    for bad in [
        QueryRule::All(vec![]),
        QueryRule::test("score", Greater, "NaN"),
        QueryRule::test("team", Is, "Retired"),
        QueryRule::test("owner", Contains, ""),
        QueryRule::test("lost", Is, "Archived"),
        QueryRule::test("due", Before, "2026-02-29"),
    ] {
        let v = QueryRule::Any(vec![QueryRule::test("open", Is, "true"), bad]);
        let mut q = QueryBuilder::new(fields());
        q.set_value(v.clone());
        assert!(!q.is_valid() && !q.matches(|_| Some("true")));
        assert!(!q.take_changed());
        assert_eq!(q.value(), &v);
        if q.summary().contains("lost") {
            assert!(q.summary().contains("Archived"));
        }
    }
}
fn host(value: QueryRule, dark: bool, compact: bool, scale: f32) -> HeadlessHost<QueryBuilder> {
    let mut theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    }
    .with_text_scale(scale);
    theme.motion.reduced = true;
    let w = if compact { 320 } else { 680 };
    let pad = theme.spacing.s3;
    let mut h = HeadlessHost::new(
        QueryBuilder::new(fields()).with_value(value),
        theme,
        w,
        850,
        2.,
        compact,
    )
    .with_padding(Insets::all(pad));
    let size = h.widget.measure(
        Constraints::loose(Size::new(w as f32 - 2. * pad, f32::INFINITY)),
        &h.context(),
    );
    h.height = (size.height + 2. * pad).ceil() as u32;
    h.layout();
    h
}
#[test]
fn large_text_empty_missing_and_thirty_conditions_fit_without_inner_scrolling() {
    for dark in [true, false] {
        for compact in [true, false] {
            for v in [
                QueryRule::All(vec![]),
                rule(),
                QueryRule::All(vec![QueryRule::test("archived", Is, "In review")]),
                QueryRule::Any(vec![QueryRule::test("owner", Contains, "Sol"); 30]),
            ] {
                let mut h = host(v, dark, compact, if compact { 2. } else { 1. });
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                if h.widget.summary().contains("archived") {
                    assert!(h.widget.summary().contains("Missing field"));
                }
                assert!(!h.widget.wants_tick());
            }
        }
    }
}
#[test]
fn keyboard_adds_a_condition_and_finishes_it() {
    let mut h = host(QueryRule::All(vec![]), false, false, 1.);
    h.height = 800;
    for k in [Key::Tab, Key::Tab, Key::ArrowDown, Key::Home, Key::Enter] {
        h.press_key(k);
    }
    assert!(h.widget.take_changed());
    assert!(!h.widget.is_valid());
    // Focus enters the new field, then the comparison and its text box.
    for k in [Key::ArrowDown, Key::Home, Key::Enter, Key::Tab, Key::Tab] {
        h.press_key(k);
    }
    h.type_text("Mira");
    assert!(h.widget.matches(|_| Some("Mira")), "{:?}", h.widget.value());
}
#[test]
fn remove_move_and_undo_preserve_the_entire_subtree() {
    for touch in [false, true] {
        let mut h = host(rule(), true, touch, 1.);
        h.height = 1200;
        h.layout();
        let press = |h: &mut HeadlessHost<QueryBuilder>, label: &str| {
            if touch {
                let pos = h
                    .accessibility_tree()
                    .find_by_name(label)
                    .unwrap_or_else(|| panic!("{label}"))
                    .bounds
                    .center();
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    h.dispatch(&Event::Touch { id: 1, phase, pos });
                }
                h.step_tick(240.);
            } else {
                h.click_on(label).unwrap();
            }
            h.layout();
        };
        for (target, action) in [
            ("Edit 2", "Move up"),
            ("Edit 2.1", "Move out"),
            ("Edit 2", "Remove"),
            ("Edit 1", "Remove"),
        ] {
            press(&mut h, target);
            press(&mut h, action);
            assert_ne!(h.widget.value(), &rule());
            press(&mut h, "Undo");
            assert_eq!(h.widget.value(), &rule());
        }
        let id = h
            .accessibility_tree()
            .find_by_name("Add to group 2")
            .unwrap()
            .id;
        assert!(
            h.perform_accessibility_action(id, &AccessAction::Expand)
                .handled
        );
        h.press_key(Key::End);
        h.press_key(Key::Enter);
        assert!(!h.widget.is_valid());
        assert!(h.widget.undo());
        assert_eq!(h.widget.value(), &rule());
    }
}

#[test]
fn a_draft_date_and_a_missing_field_survive_edits_elsewhere() {
    let v = QueryRule::All(vec![
        QueryRule::test("due", Before, "12/"),
        QueryRule::test("retired", Is, "Oak"),
    ]);
    let mut h = host(v.clone(), false, false, 1.);
    h.height = 850;
    for _ in 0..5 {
        h.press_key(Key::Tab);
    }
    assert_eq!(h.widget.value(), &v);
    h.click_on("Edit 1").unwrap();
    h.click_on("Move down").unwrap();
    assert!(h.widget.summary().contains("Oak"));
    assert!(h.widget.undo());
    assert_eq!(h.widget.value(), &v);
}
#[test]
fn a_restricted_field_uses_the_apps_comparisons_and_words() {
    let f = QueryField::new("qty", "Copies", QueryKind::Number).with_comparisons([Greater, Before]);
    let q = QueryBuilder::new([f])
        .with_value(QueryRule::All(vec![QueryRule::test("qty", Greater, "2")]))
        .with_words(|w| {
            if w == "is above" {
                "exceed".into()
            } else {
                w.into()
            }
        });
    assert_eq!(q.summary(), "Copies exceed 2");
    assert!(q.matches(|_| Some("12")));
}

#[test]
fn long_rules_leave_the_first_control_in_reach_and_can_be_read_in_full() {
    let mut h = host(
        QueryRule::All(vec![QueryRule::test("owner", Contains, "Lee"); 30]),
        true,
        true,
        2.,
    );
    let field = |h: &mut HeadlessHost<QueryBuilder>| {
        h.accessibility_tree()
            .find_by_name("Field 1")
            .unwrap()
            .bounds
            .y
    };
    let y = field(&mut h);
    assert!(y < 640.);
    h.click_on("Full rule").unwrap();
    assert!(field(&mut h) > y);
    h.click_on("Less").unwrap();
    assert_eq!(field(&mut h), y);
    assert!(!h.widget.take_changed());
}

#[test]
fn moving_a_condition_into_the_next_group_changes_the_logic_and_can_be_undone() {
    let mut h = host(rule(), false, false, 1.);
    h.height = 1000;
    h.click_on("Edit 1").unwrap();
    h.click_on("Into group below").unwrap();
    assert!(
        h.widget
            .matches(|key| if key == "open" { Some("false") } else { None })
    );
    assert!(h.widget.undo());
    assert!(
        !h.widget
            .matches(|key| if key == "open" { Some("false") } else { None })
    );
}
