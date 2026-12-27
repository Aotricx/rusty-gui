//! Following a run in the AI workbench.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use support::*;

fn exercise<W: Widget>(make: impl Fn() -> W, name: &str, opened: impl Fn(&W) -> bool) {
    audit_all(name, &make);
    for compact in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = true;
        let mut h = host_at(make(), theme, if compact { 320 } else { 720 }, compact);
        assert!(!opened(&h.widget));
        click_on(&mut h, name);
        assert!(opened(&h.widget));
        let findings = h.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        keys(&mut h, &[Key::Enter]);
        assert!(!opened(&h.widget));
        assistive_press(&mut h, name);
        assert!(opened(&h.widget));
        assert_still(&mut h);
    }
}

#[test]
fn plan_revision_keeps_the_reader_in_control() {
    let make = || {
        let mut plan = Plan::new("Survey").with_open(false);
        plan.revise(
            vec![
                PlanStep::new("Collect", ActivityState::Done),
                PlanStep::new("Resample", ActivityState::Working),
            ],
            "Wind changed",
        );
        plan
    };
    exercise(make, "Survey", Plan::is_open);
    let mut h = reduced(make());
    h.widget.set_open(true);
    fit(&mut h);
    node(&mut h, "Plan changed");
    assert_eq!(h.widget.progress_label(), "1 of 2");
    h.widget.revise(vec![], "No sites left");
    assert_eq!(h.widget.completed(), 0);
    assert!(h.widget.is_open());
    fit(&mut h);
    assert!(h.audit().is_empty());
}

#[test]
fn follow_one_sentence_even_when_citations_change() {
    let make = || {
        RetrievalView::new(
            "Rain",
            vec![
                Passage::new("n", "North", "Dry").with_use(PassageUse::Used(1)),
                Passage::new("s", "South", "Rain").with_use(PassageUse::Used(2)),
            ],
        )
        .with_claim("It rained in the south.", [2])
    };
    exercise(make, "South", |v| v.open() == Some("s"));
    let mut h = reduced(make());
    assert_eq!(h.widget.visible_ids(), ["s"]);
    h.widget.set_use("s", PassageUse::Used(3));
    assert!(h.widget.visible_ids().is_empty());
    fit(&mut h);
    node(&mut h, "No matching evidence");
    click_on(&mut h, "Used");
    assert_eq!(h.widget.visible_ids().len(), 2);
    click_on(&mut h, "Evidence 0");
    assert!(h.widget.visible_ids().is_empty());
    audit_all("unverified", || {
        RetrievalView::new("", vec![]).with_claim("Rain", [])
    });
}

#[test]
fn revision_marks_last_delta_and_folds_dropped_work() {
    let step = |s: &str| PlanStep::new(s, ActivityState::Queued);
    let make = || {
        let mut p = Plan::new("Visit").with_steps(vec![
            PlanStep::new("Read", ActivityState::Done),
            step("Ask"),
            step("One"),
            step("Two"),
            step("Three"),
            step("Four"),
        ]);
        p.revise(
            vec![step("Ask"), step("Check"), step("Read")],
            "Route closed",
        );
        p
    };
    audit_all("revision", make);
    let mut h = reduced(make());
    assert_eq!(h.widget.completed(), 1);
    let first = node(&mut h, "Read, Done");
    assert!(first.bounds.y > node(&mut h, "Ask, Queued").bounds.y);
    node(&mut h, "Check, Queued, New");
    node(&mut h, "No longer planned");
    assert!(find(&mut h, "Four").is_none());
    click_on(&mut h, "Show 1 more");
    node(&mut h, "Four");
    keys(&mut h, &[Key::Enter]);
    assert!(find(&mut h, "Four").is_none());
    h.widget
        .revise(vec![step("Read"), step("Ask"), step("Check")], "Proceed");
    fit(&mut h);
    assert!(find(&mut h, "No longer planned").is_none());
    assert!(find(&mut h, "Check, Queued, New").is_none());
    h.widget.revise(vec![step("Next")], "");
    fit(&mut h);
    assert!(find(&mut h, "Plan changed").is_none());
    assert!(find(&mut h, "Next, Queued, New").is_none());
}

#[test]
fn context_reserves_space_without_discarding_pinned_sections() {
    let make = || {
        ContextMap::new(
            100,
            vec![
                ContextPart::new("Rules", 20).pinned(),
                ContextPart::new("Notes", 40).with_preview("First note"),
                ContextPart::new("Draft", 35),
            ],
        )
        .with_reserve(25)
    };
    exercise(make, "Notes", |v| v.open() == Some(1));
    let mut h = reduced(make());
    click_on(&mut h, "Rules");
    assert_eq!(h.widget.open(), None);
    node(&mut h, "The oldest 20 tokens of Notes will be left out.");
    click_on(&mut h, "Notes");
    node(&mut h, "First note");
    let mut map = make();
    assert_eq!(map.evicted(0), 0);
    assert_eq!(map.evicted(1), 20);
    map.set_reserve(95);
    assert_eq!(map.evicted(2), 35);
    assert_eq!(map.shortfall(), 15);
    audit_all("empty map", || ContextMap::new(0, vec![]));
}

#[test]
fn a_reordered_plan_follows_the_new_sequence_and_keeps_progress() {
    let mut p = Plan::new("Prepare").with_steps(vec![
        PlanStep::new("Read", ActivityState::Done),
        PlanStep::new("Check", ActivityState::Working),
    ]);
    p.revise(
        vec![
            PlanStep::new("Check", ActivityState::Queued),
            PlanStep::new("Read", ActivityState::Queued),
        ],
        "Check first",
    );
    let mut h = reduced(p);
    assert!(node(&mut h, "Check, Working").bounds.y < node(&mut h, "Read, Done").bounds.y);
    assert_eq!(h.widget.completed(), 1);
}

#[test]
fn overlapping_calls_share_a_clock_and_keep_their_parent() {
    let make = || {
        ToolWaterfall::new(vec![
            ToolSpan::new("Collect", 100, 900, ToolState::Running),
            ToolSpan::new("Read", 200, 400, ToolState::Completed).under(0),
            ToolSpan::new("Check", 300, 500, ToolState::Error).under(0),
        ])
    };
    exercise(make, "Read", |v| v.open() == Some(1));
    let mut h = reduced(make());
    h.widget.set_wait(0, "Waiting on a field report");
    fit(&mut h);
    node(&mut h, "Collect, Waiting · 900\u{a0}ms");
    assert!(
        names(&mut h)
            .iter()
            .any(|s| s.contains("Waiting on a field report"))
    );
    click_on(&mut h, "Check");
    node(&mut h, "Inside Collect");
    h.widget.update(0, 1100, ToolState::Completed);
    fit(&mut h);
    node(&mut h, "Collect, Completed");
    assert_eq!(h.widget.elapsed_ms(), 1200);
    assert_eq!(h.widget.open(), Some(2));
    audit_all("no calls", || ToolWaterfall::new(vec![]));
}

#[test]
fn handoff_waits_for_confirmation_and_can_be_taken_back() {
    let make = || {
        HandoffCard::new("Scout", "Choose a route")
            .with_progress("The coast is blocked")
            .with_next("Pick a crossing")
    };
    audit_all("handoff", make);
    audit_all("empty", || HandoffCard::new("", ""));
    for touch in [false, true] {
        let mut theme = Theme::default_dark();
        theme.motion.reduced = true;
        let mut h = host_at(make(), theme, if touch { 320 } else { 720 }, touch);
        node(&mut h, "From Scout");
        click_on(&mut h, "Take over");
        assert_eq!(h.widget.take_request(), Some(HandoffRequest::TakeOver));
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.take_request(), None);
        h.widget.resolve(Err("Offline"));
        fit(&mut h);
        node(&mut h, "Offline");
        assistive_press(&mut h, "Take over");
        assert_eq!(h.widget.take_request(), Some(HandoffRequest::TakeOver));
        h.widget.resolve(Ok(()));
        fit(&mut h);
        assert!(h.widget.is_mine());
        assert!(h.audit().is_empty());
        focus(&mut h);
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.take_request(), Some(HandoffRequest::HandBack));
        h.widget.resolve(Ok(()));
        assert!(!h.widget.is_mine());
        assert_still(&mut h);
    }
}

#[test]
fn a_late_price_updates_the_total_and_largest_charge() {
    let make = || {
        UsageStream::new(vec![
            UsageTurn::new("Search", 1300, 25, Some(5500)),
            UsageTurn::new("Draft", 40, 510, None),
        ])
    };
    exercise(make, "Draft", |v| v.open() == Some(1));
    let mut h = reduced(make());
    node(&mut h, "Input tokens");
    node(&mut h, "Output tokens");
    assert_eq!(h.widget.total_micros(), None);
    assert!(names(&mut h).iter().any(|s| s.contains("1 price pending")));
    h.widget.set_price(1, Some(8000));
    fit(&mut h);
    assert_eq!(h.widget.total_micros(), Some(13500));
    node(&mut h, "Draft, Largest charge");
    h.widget.push(UsageTurn::new("Check", 5, 8, Some(0)));
    assert_eq!(h.widget.total_micros(), Some(13500));
    audit_all("no usage", || UsageStream::new(vec![]));
}

#[test]
fn replay_an_interruption_without_guessing_from_overlap() {
    let make = || {
        VoiceTurns::new(vec![
            VoiceTurn::agent(0, 2400, "Take the east road"),
            VoiceTurn::person(2000, 800, "Wait").interrupting(),
            VoiceTurn::agent(2600, 1500, "I will pause"),
        ])
    };
    audit_all("no speech", || VoiceTurns::new(vec![]));
    audit_all("overlapping speech", make);
    for compact in [false, true] {
        let mut t = Theme::default_light();
        t.motion.reduced = true;
        let mut h = host_at(make(), t, 320, compact);
        node(&mut h, "3 turns · 1 interruption");
        node(&mut h, "Agent · 0:00 · Cut off. Take the east road");
        click_on(&mut h, "You · Interrupted · 0:02");
        assert_eq!(h.widget.take_seek(), Some(2000));
        assert_eq!(h.widget.take_seek(), None);
        keys(&mut h, &[Key::ArrowDown, Key::Enter]);
        assert_eq!(h.widget.take_seek(), Some(2600));
        assistive_press(&mut h, "Agent");
        assert_eq!(h.widget.take_seek(), Some(0));
        assert_still(&mut h);
    }
}

#[test]
fn inspect_exact_voice_offset_without_replaying() {
    use rusty_gui::input::{PointerInfo, PointerKind};
    for compact in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = true;
        let mut h = host_at(
            VoiceTurns::new(vec![VoiceTurn::agent(2345, 800, "Wait")]),
            theme,
            320,
            compact,
        );
        let row = node(&mut h, "Agent · 0:02.");
        assert!(row.description.is_some_and(|s| s.contains("0:02.345")));
        let pos = row.bounds.center();
        if compact {
            let info = PointerInfo::new(7, PointerKind::Touch);
            h.dispatch_pointer(
                &Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                info,
            );
            h.dispatch(&Event::LongPress { pos });
            h.dispatch_pointer(
                &Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                info,
            );
        } else {
            h.dispatch(&Event::PointerMove(pos));
        }
        fit(&mut h);
        node(&mut h, "0:02.345");
        assert_eq!(h.widget.take_seek(), None);
        h.dispatch(&Event::FocusLost);
        fit(&mut h);
        assert!(find(&mut h, "0:02.345").is_none());
        assert_still(&mut h);
    }
}
