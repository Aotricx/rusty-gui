//! Behavior, accessibility and geometry of `MemoryList`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::Toggled;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use support::*;

fn memories() -> Vec<MemoryEntry> {
    vec![
        MemoryEntry::new("m1", "Prefers short answers with the result first.")
            .with_source("Chat about the release notes")
            .with_age("3 days ago")
            .with_excerpt("Just give me the answer, details after.")
            .with_pinned(true),
        MemoryEntry::new("m2", "Works in the Lisbon office, UTC+0.")
            .with_source("Profile")
            .with_age("2 months ago"),
        MemoryEntry::new("m3", "The staging database is read-only on Fridays.")
            .with_source("Chat about the migration")
            .with_age("yesterday"),
    ]
}
fn list() -> MemoryList {
    MemoryList::new(memories())
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("list", list);
    audit_all("empty", || MemoryList::new(vec![]));
    audit_all("open", || list().with_open("m1"));
    audit_all("nothing found", || list().with_query("zebra"));
    audit_all("editing", || {
        let mut l = list();
        l.edit("m2");
        l
    });
    audit_all("forgotten", || {
        let mut l = list();
        l.forget("m2");
        l
    });
    audit_all("long", || {
        MemoryList::new(
            (0..80)
                .map(|i| {
                    MemoryEntry::new(format!("{i}"), "word ".repeat(80))
                        .with_source("s".repeat(300))
                        .with_age("a long time ago".repeat(8))
                })
                .collect(),
        )
    });
}

#[test]
fn search_filters_text_and_source_and_can_be_empty() {
    let mut h = host(list());
    click_on(&mut h, "Search memory");
    type_text(&mut h, "CHAT");
    assert_eq!(h.widget.visible_ids(), ["m1", "m3"]);
    type_text(&mut h, "zz");
    assert!(
        find(&mut h, "Nothing matches “CHATzz”").is_some(),
        "{:?}",
        names(&mut h)
    );
    keys(&mut h, &[Key::Escape]);
    assert_eq!(h.widget.visible_ids().len(), 3);
}

#[test]
fn pin_moves_a_memory_up_and_reports_it() {
    let mut h = host(list());
    assert_eq!(h.widget.visible_ids(), ["m1", "m2", "m3"]);
    click_on(&mut h, "Pin: The staging");
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Pinned("m3".into(), true))
    );
    assert_eq!(h.widget.visible_ids(), ["m1", "m3", "m2"]);
    assert_eq!(
        node(&mut h, "Pin: The staging").states.pressed,
        Some(Toggled::True)
    );
}

#[test]
fn editing_saves_on_enter_and_escape_keeps_the_old_text() {
    let mut h = host(list());
    click_on(&mut h, "Works in the Lisbon");
    click_on(&mut h, "Edit");
    type_text(&mut h, " Prefers mornings.");
    keys(&mut h, &[Key::Enter]);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Edited(
            "m2".into(),
            "Works in the Lisbon office, UTC+0. Prefers mornings.".into()
        ))
    );
    click_on(&mut h, "Edit");
    type_text(&mut h, "xyz");
    keys(&mut h, &[Key::Escape]);
    assert_eq!(h.widget.take_event(), None);
    assert!(
        find(
            &mut h,
            "Works in the Lisbon office, UTC+0. Prefers mornings."
        )
        .is_some()
    );
}

#[test]
fn an_edit_cannot_leave_a_memory_empty() {
    let mut h = host(list());
    h.widget.edit("m2");
    fit(&mut h);
    focus(&mut h);
    for _ in 0..60 {
        h.dispatch(&press(Key::Backspace));
    }
    h.layout();
    assert!(node(&mut h, "Save").states.disabled);
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn forgetting_waits_for_the_undo_time_and_pauses_under_the_pointer() {
    let mut h = host(list());
    click_on(&mut h, "Works in the Lisbon");
    click_on(&mut h, "Forget");
    assert_eq!(h.widget.take_event(), None, "nothing is final yet");
    let undo = node(&mut h, "Undo");
    // The pointer still rests on the row, which holds the clock.
    h.dispatch(&Event::PointerMove(undo.bounds.center()));
    run(&mut h, 20_000.);
    assert_eq!(h.widget.take_event(), None);
    click_on(&mut h, "Undo");
    assert!(find(&mut h, "Works in the Lisbon").is_some());

    h.widget.forget("m2");
    h.focused = None;
    h.dispatch(&Event::PointerMove(Point::new(-5., -5.)));
    fit(&mut h);
    assert!(h.is_tick_armed());
    run(&mut h, 7_900.);
    assert_eq!(h.widget.take_event(), None);
    run(&mut h, 200.);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Forgotten("m2".into()))
    );
    assert_eq!(h.widget.visible_ids(), ["m1", "m3"]);
    assert_still(&mut h);
}

#[test]
fn closing_early_settles_what_was_forgotten() {
    let mut l = list();
    l.forget("m1");
    l.forget("m3");
    l.settle();
    assert_eq!(l.take_event(), Some(MemoryEvent::Forgotten("m1".into())));
    assert_eq!(l.take_event(), Some(MemoryEvent::Forgotten("m3".into())));
    assert_eq!(l.visible_ids(), ["m2"]);
}

#[test]
fn reduced_motion_keeps_the_same_time_and_says_it_in_words() {
    let mut l = list();
    l.forget("m2");
    let mut h = reduced(l);
    assert!(
        find(&mut h, "Forgotten. Undo within 8 s").is_some(),
        "{:?}",
        names(&mut h)
    );
    run(&mut h, 3_100.);
    assert!(find(&mut h, "Forgotten. Undo within 5 s").is_some());
}

#[test]
fn keyboard_reaches_everything_and_long_lists_unfold() {
    let mut h = host(list());
    focus(&mut h);
    keys(&mut h, &[Key::Tab, Key::Enter]);
    assert!(find(&mut h, "Edit").is_some());
    keys(&mut h, &[Key::Enter]);
    assert!(find(&mut h, "Edit").is_none());
    let mut h = host(MemoryList::new(
        (0..80)
            .map(|i| MemoryEntry::new(format!("{i}"), format!("fact {i}")))
            .collect(),
    ));
    assert!(find(&mut h, "fact 70").is_none());
    click_on(&mut h, "Show 40 more");
    assert!(find(&mut h, "fact 70").is_some());
    assert_gpu(&mut h);
}

#[test]
fn a_shortened_memory_ends_in_an_ellipsis_right_behind_its_words() {
    let text = "The Atlas project is written in Rust and has no outside packages at all";
    let entry = MemoryEntry::new("a", text).with_source("Read in the project");
    for width in [300, 330, 360, 390] {
        let make = || MemoryList::new(vec![entry.clone()]);
        let mut h = host_at(make(), Theme::default_light(), width, true);
        let all = drawn(&mut h);
        let Some(dots) = all.iter().find(|t| t.0.trim() == "…") else {
            continue;
        };
        let words = all
            .iter()
            .filter(|t| t.1.y <= dots.1.y + 1. && t.1.bottom() > dots.1.center().y)
            .filter(|t| text.contains(t.0.trim()) && t.0 != dots.0)
            .map(|t| t.1.right())
            .fold(0., f32::max);
        assert!(words > 0., "{width}: {all:?}");
        // Behind the words, or over the last of them where the line is full.
        assert!(dots.1.x - words < 14., "{width}: {words} {dots:?}");
        assert!(words <= dots.1.right() + 1., "{width}: {words} {dots:?}");
    }
}

#[test]
fn a_long_title_wraps_instead_of_being_cut() {
    let make = || list().with_title("What the assistant remembers");
    let mut h = host_at(make(), Theme::default_light(), 390, true);
    let all: String = drawn(&mut h).into_iter().map(|t| t.0 + " ").collect();
    assert!(all.contains("What the assistant remembers"), "{all}");
    assert!(all.contains("3 memories"), "{all}");
}

#[test]
fn a_forgotten_memory_is_not_counted_until_it_is_brought_back() {
    let mut h = host(list());
    h.widget.forget("m2");
    let says = |h: &mut HeadlessHost<MemoryList>, text: &str| {
        h.layout();
        drawn(h).iter().any(|t| t.0 == text)
    };
    assert!(says(&mut h, "2 memories"), "{:?}", drawn(&mut h));
    click_on(&mut h, "Undo");
    assert!(says(&mut h, "3 memories"), "{:?}", drawn(&mut h));
}

#[test]
fn an_expiry_above_leaves_focus_and_clock_with_their_memory() {
    let mut h = host(list());
    h.widget.forget("m1");
    fit(&mut h);
    run(&mut h, 4_000.);
    h.widget.forget("m2");
    fit(&mut h);
    let undo = |h: &mut HeadlessHost<MemoryList>| {
        let tree = h.accessibility_tree();
        let about = "Brings back: Works in the Lisbon";
        let of = |d: &Option<String>| d.as_ref().is_some_and(|d| d.starts_with(about));
        tree.iter().find(|n| of(&n.description)).cloned()
    };
    let at = undo(&mut h).map(|n| n.bounds.center());
    h.dispatch(&Event::PointerMove(at.unwrap_or(Point::ZERO)));
    run(&mut h, 4_100.);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Forgotten("m1".into()))
    );
    // The pointer is still on the second one, whose clock stands however long it takes.
    h.layout();
    assert!(undo(&mut h).is_some());
    h.widget.push(MemoryEntry::new("m4", "New"));
    run(&mut h, 9_000.);
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn an_untouched_edit_changes_nothing_and_lines_stay_apart() {
    let text = "likes tea\nhates coffee";
    let mut h = host(MemoryList::new(vec![MemoryEntry::new("a", text)]).with_open("a"));
    click_on(&mut h, "Edit");
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.take_event(), None);
    assert!(find(&mut h, text).is_some());
    click_on(&mut h, "Edit");
    type_text(&mut h, "!");
    keys(&mut h, &[Key::Enter]);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Edited(
            "a".into(),
            "likes tea hates coffee!".into()
        ))
    );
}

#[test]
fn a_memory_longer_than_the_editor_allows_can_be_shortened() {
    let long = "a".repeat(6_000);
    let mut h = host(MemoryList::new(vec![MemoryEntry::new("a", &long)]).with_open("a"));
    click_on(&mut h, "Edit");
    assert!(find(&mut h, "This text is too long.").is_none());
    keys(&mut h, &[Key::Backspace, Key::Enter]);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Edited("a".into(), long[1..].into()))
    );
}

#[test]
fn escape_and_enter_belong_to_an_input_method_while_it_composes() {
    let mut h = host(list().with_open("m2"));
    click_on(&mut h, "Edit");
    let compose = |h: &mut HeadlessHost<MemoryList>| {
        h.dispatch(&Event::Ime(rusty_gui::ImeEvent::Preedit {
            text: "に".into(),
            selection: None,
            replacement: None,
        }));
        h.layout();
    };
    compose(&mut h);
    keys(&mut h, &[Key::Escape]);
    assert!(find(&mut h, "Save").is_some(), "the edit goes on");
    compose(&mut h);
    keys(&mut h, &[Key::Enter]);
    assert!(find(&mut h, "Save").is_some(), "the edit goes on");
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn forgetting_is_announced_once() {
    let mut h = host(list());
    let said = announced(&mut h, |h| h.widget.forget("m1"));
    assert_eq!(said, ["2 memories. Undo brings back 1 forgotten memory"]);
    h.dispatch(&Event::PointerMove(Point::new(-5., -5.)));
    let said = announced(&mut h, |h| {
        run(h, 3_000.);
    });
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn an_id_counts_once_and_a_long_list_unfolds_by_pages() {
    let mut twice = memories();
    twice.push(MemoryEntry::new("m2", ""));
    let mut h = host(MemoryList::new(twice).with_open("m2"));
    assert_distinct(&mut h);
    assert_eq!(h.widget.visible_ids().len(), 3);
    assert!(find(&mut h, "Empty memory").is_some());
    let many = (0..200).map(|i| MemoryEntry::new(format!("{i}"), format!("fact {i}.")));
    let mut h = host(MemoryList::new(many.collect()));
    click_on(&mut h, "Show 40 more");
    assert!(find(&mut h, "fact 79.").is_some());
    assert!(find(&mut h, "fact 80.").is_none());
}

#[test]
fn retry_without_one_memory_preserves_the_saved_list() {
    use rusty_gui::input::{PointerInfo, PointerKind};
    let make = || {
        list()
            .with_answer("Here is the short version.", ["m1", "m3", "m1"])
            .with_open("m1")
    };
    audit_all("memories behind an answer", make);
    audit_all("without a source quote", || {
        list().with_answer("Second reply", ["m3"]).with_open("m3")
    });
    audit_all("none reported", || {
        MemoryList::new(vec![]).with_answer("No preferences", [])
    });
    for compact in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = true;
        let mut h = host_at(make(), theme, if compact { 320 } else { 720 }, compact);
        assert_eq!(h.widget.visible_ids(), ["m1", "m3"]);
        node(&mut h, "Here is the short version.");
        node(&mut h, "Used here 2");
        let retry = node(&mut h, "Try without this");
        assert!(
            retry
                .description
                .is_some_and(|s| s.contains("Prefers short answers"))
        );
        if compact {
            let pos = retry.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for e in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(&e, PointerInfo::new(1, PointerKind::Touch));
            }
        } else {
            click_on(&mut h, "Try without this");
        }
        assert_eq!(h.widget.take_retry_without().as_deref(), Some("m1"));
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.take_retry_without(), None);
        assert_eq!(h.widget.take_event(), None);
        h.widget.retry_failed("Offline");
        fit(&mut h);
        node(&mut h, "Offline");
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.take_retry_without().as_deref(), Some("m1"));
        h.widget.set_answer("The long version", ["m3"]);
        fit(&mut h);
        assert_eq!(h.widget.visible_ids(), ["m3"]);
        assistive_press(&mut h, "All 3");
        assert_eq!(h.widget.visible_ids(), ["m1", "m2", "m3"]);
        assert_still(&mut h);
    }
}

#[test]
fn older_answers_never_credit_missing_or_replaced_memories() {
    let mut h = reduced(list().with_answer("First reply", ["missing", "m1"]));
    node(&mut h, "1 memory changed or unavailable");
    h.widget.push(MemoryEntry::new("m1", "New preference"));
    fit(&mut h);
    node(&mut h, "2 memories changed or unavailable");
    assert!(h.widget.visible_ids().is_empty());
    click_on(&mut h, "All 3");
    node(&mut h, "New preference");
    h.widget.set_answer("No records", []);
    fit(&mut h);
    node(&mut h, "No memories reported");
    assert!(h.audit().is_empty());
}

#[test]
fn put_back_restores_the_previous_answer_and_its_memories() {
    let after = || {
        let mut h = reduced(
            list()
                .with_answer("Brief answer", ["m1", "m3"])
                .with_open("m1"),
        );
        click_on(&mut h, "Try without this");
        assert_eq!(h.widget.take_retry_without().as_deref(), Some("m1"));
        h.widget.set_answer("Detailed answer", ["m3"]);
        h.widget
    };
    audit_all("successful retry", after);
    let mut h = reduced(after());
    node(&mut h, "Without: Prefers short");
    assert_eq!(node(&mut h, "Used here 1").access_role, AccessRole::Radio);
    click_on(&mut h, "All 3");
    keys(&mut h, &[Key::ArrowLeft]);
    assert_eq!(h.widget.visible_ids(), ["m3"]);
    assistive_press(&mut h, "Put back");
    node(&mut h, "Brief answer");
    assert_eq!(h.widget.visible_ids(), ["m1", "m3"]);
    assert!(find(&mut h, "Put back").is_none());
    assert_eq!(h.widget.take_event(), None);
    let mut h = reduced(after());
    h.widget.push(MemoryEntry::new("m1", "A different fact"));
    fit(&mut h);
    assert!(find(&mut h, "Put back").is_none());
    assert!(find(&mut h, "Without:").is_none());
}
