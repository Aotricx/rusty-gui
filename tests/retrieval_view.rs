//! Behavior, accessibility and geometry of `RetrievalView`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use support::*;

fn passages() -> Vec<Passage> {
    vec![
        Passage::new(
            "a",
            "Refund policy",
            "A refund is paid within five days. Refund requests need an order number.",
        )
        .with_place("Section 2")
        .with_score(0.91)
        .with_use(PassageUse::Used(1)),
        Passage::new(
            "b",
            "Order handbook",
            "Orders older than ninety days cannot be refunded online.",
        )
        .with_score(0.84)
        .with_use(PassageUse::Used(2)),
        Passage::new("c", "Old policy", "A refund is paid within ten days.")
            .with_score(0.8)
            .with_use(PassageUse::Read)
            .with_reason("Older than the refund policy"),
        Passage::new("d", "Parking", "Guests park behind the house.").with_score(0.31),
        Passage::new("e", "Breakfast", "Breakfast is served until ten.").with_score(0.22),
    ]
}
fn view() -> RetrievalView {
    RetrievalView::new("refund order", passages())
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("used", view);
    audit_all("all", || {
        view().with_filter(PassageUse::Found).with_open("c")
    });
    audit_all("searching", || {
        RetrievalView::new("refund", vec![]).with_searching(true)
    });
    audit_all("nothing", || RetrievalView::new("refund", vec![]));
    audit_all("extreme", || {
        RetrievalView::new(
            "q".repeat(5000),
            (0..300)
                .map(|i| {
                    Passage::new(format!("{i}"), "source ".repeat(60), "text ".repeat(900))
                        .with_place("place ".repeat(40))
                        .with_score(f32::NAN)
                        .with_use(PassageUse::Used(i))
                })
                .collect(),
        )
        .with_open("0")
    });
}

#[test]
fn the_filter_goes_from_used_to_everything_found() {
    let mut h = host(view());
    assert_eq!(h.widget.visible_ids(), ["a", "b"]);
    assert!(
        find(&mut h, "5 found, 3 read, 2 used").is_some(),
        "{:?}",
        names(&mut h)
    );
    click_on(&mut h, "Read 3");
    assert_eq!(h.widget.visible_ids(), ["a", "b", "c"]);
    click_on(&mut h, "Found 5");
    assert_eq!(h.widget.visible_ids(), ["a", "b", "c", "d", "e"]);
}

#[test]
fn a_passage_opens_and_offers_its_source() {
    let mut h = host(view());
    focus(&mut h);
    let first = node(&mut h, "Refund policy");
    assert!(
        first
            .description
            .is_some_and(|d| d.contains("Used as source 1") && d.contains("91%"))
    );
    click_on(&mut h, "Refund policy");
    click_on(&mut h, "Open source");
    assert_eq!(
        h.widget.take_event(),
        Some(RetrievalEvent::Open("a".into()))
    );
    click_on(&mut h, "Leave out");
    assert_eq!(
        h.widget.take_event(),
        Some(RetrievalEvent::Exclude("a".into(), true))
    );
    assert!(
        node(&mut h, "Refund policy")
            .description
            .is_some_and(|d| d.contains("Left out"))
    );
    click_on(&mut h, "Allow again");
    assert_eq!(
        h.widget.take_event(),
        Some(RetrievalEvent::Exclude("a".into(), false))
    );
}

#[test]
fn arrows_walk_the_passages() {
    let mut h = host(view().with_filter(PassageUse::Found));
    focus(&mut h);
    keys(&mut h, &[Key::End, Key::Enter]);
    fit(&mut h);
    assert!(find(&mut h, "Open source").is_some());
    assert_eq!(h.widget.open(), Some("e"));
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.open(), None);
}

#[test]
fn searching_shimmers_and_results_arrive() {
    let mut h = host(RetrievalView::new("refund", vec![]).with_searching(true));
    assert!(h.is_tick_armed());
    assert!(find(&mut h, "Searching").is_some());
    for p in passages() {
        h.widget.push(p);
    }
    h.widget.set_searching(false);
    fit(&mut h);
    run(&mut h, 32.);
    assert_still(&mut h);
    assert_eq!(h.widget.visible_ids().len(), 2);
    assert_still(&mut reduced(
        RetrievalView::new("refund", vec![]).with_searching(true),
    ));
    assert_gpu(&mut host(view()));
}

#[test]
fn results_that_nobody_used_yet_are_still_shown() {
    let found = vec![Passage::new("a", "Policy", "Text").with_score(0.5)];
    let mut h = host(RetrievalView::new("x", found));
    assert_eq!(
        h.widget.visible_ids(),
        ["a"],
        "the default filter must not hide everything"
    );
    assert!(find(&mut h, "Policy").is_some());
}

#[test]
fn an_id_counts_once() {
    let mut twice = passages();
    let id = twice.len();
    twice.push(Passage::new("a", "", "Newer text").with_use(PassageUse::Used(1)));
    let mut view = RetrievalView::new("q", twice).with_open("a");
    view.push(Passage::new("a", "", "Newest text").with_use(PassageUse::Used(1)));
    let mut h = host(view.with_filter(PassageUse::Found));
    assert_distinct(&mut h);
    assert_eq!(h.widget.visible_ids().len(), id);
    assert!(find(&mut h, "Unnamed source").is_some());
}
