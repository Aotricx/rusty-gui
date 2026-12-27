//! Behavior, accessibility and geometry of `HandoffGraph`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use support::*;

fn graph() -> HandoffGraph {
    HandoffGraph::new(
        vec![
            HandoffAgent::new("plan", "Planner")
                .with_task("Wrote the plan")
                .with_state(ActivityState::Done),
            HandoffAgent::new("api", "Builder")
                .with_task("Adds the endpoint")
                .with_state(ActivityState::Working),
            HandoffAgent::new("docs", "Writer")
                .with_task("Updates the guide")
                .with_state(ActivityState::Queued),
            HandoffAgent::new("review", "Reviewer")
                .with_task("Checks the change")
                .with_state(ActivityState::NeedsInput),
        ],
        vec![
            Handoff::new("plan", "api", "Endpoint plan").with_state(HandoffState::Accepted),
            Handoff::new("plan", "docs", "Outline").with_state(HandoffState::Waiting),
            Handoff::new("api", "review", "Patch").with_state(HandoffState::Passing),
            Handoff::new("review", "api", "Two remarks").with_state(HandoffState::Returned),
        ],
    )
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("graph", graph);
    audit_all("selected", || graph().with_selected("api"));
    audit_all("empty", || HandoffGraph::new(vec![], vec![]));
    audit_all("one", || {
        HandoffGraph::new(
            vec![HandoffAgent::new("a", "Solo")],
            vec![Handoff::new("a", "a", "itself")],
        )
    });
    audit_all("ring", || {
        let n = 7;
        HandoffGraph::new(
            (0..n)
                .map(|i| HandoffAgent::new(format!("{i}"), format!("Agent {i}")))
                .collect(),
            (0..n)
                .map(|i| Handoff::new(format!("{i}"), format!("{}", (i + 1) % n), "x"))
                .collect(),
        )
    });
    audit_all("dense", || {
        HandoffGraph::new(
            (0..12)
                .map(|i| {
                    HandoffAgent::new(
                        format!("{i}"),
                        "An agent with a very long name indeed".repeat(3),
                    )
                    .with_task("t".repeat(200))
                })
                .collect(),
            (0..12)
                .flat_map(|i| {
                    (i + 1..12).map(move |k| {
                        Handoff::new(format!("{i}"), format!("{k}"), "work ".repeat(30))
                    })
                })
                .collect(),
        )
    });
}

#[test]
fn arrows_move_along_the_picture_and_select() {
    let mut h = host(graph());
    focus(&mut h);
    keys(&mut h, &[Key::ArrowRight]);
    let first = h.widget.selected().map(str::to_owned);
    assert!(
        matches!(first.as_deref(), Some("api" | "docs")),
        "{first:?}"
    );
    keys(&mut h, &[Key::ArrowRight]);
    assert_eq!(h.widget.selected(), Some("review"));
    keys(&mut h, &[Key::ArrowLeft]);
    assert_eq!(h.widget.selected(), Some("api"));
    keys(&mut h, &[Key::ArrowDown]);
    assert_eq!(h.widget.selected(), Some("docs"));
    keys(&mut h, &[Key::Home]);
    assert_eq!(h.widget.selected(), Some("plan"));
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.take_opened().as_deref(), Some("plan"));
}

#[test]
fn a_screen_reader_hears_who_passed_what_to_whom() {
    let mut h = host(graph());
    let n = node(&mut h, "Builder");
    let about = n.description.unwrap_or_default();
    for part in [
        "Working",
        "Adds the endpoint",
        "Got “Endpoint plan” from Planner",
        "Passing “Patch” to Reviewer",
        "“Two remarks” returned by Reviewer",
    ] {
        assert!(about.contains(part), "{part:?} not in {about:?}");
    }
    assert!(
        find(&mut h, "Builder is passing “Patch” to Reviewer").is_some(),
        "{:?}",
        names(&mut h)
    );
}

#[test]
fn a_click_selects_and_shows_the_handoffs() {
    let mut h = host(graph());
    click_on(&mut h, "Reviewer");
    assert_eq!(h.widget.selected(), Some("review"));
    click_on(&mut h, "Open Reviewer");
    assert_eq!(h.widget.take_opened().as_deref(), Some("review"));
}

#[test]
fn only_work_on_its_way_moves() {
    let mut h = host(graph());
    assert!(h.is_tick_armed());
    let a = h.render();
    run(&mut h, 500.);
    assert!(!same_pixels(&a, &h.render()));
    h.widget
        .set_handoff_state("api", "review", HandoffState::Accepted);
    h.layout();
    run(&mut h, 32.);
    assert_still(&mut h);
    let mut still = reduced(graph());
    assert_still(&mut still);
    assert_gpu(&mut host(graph()));
}

#[test]
fn a_live_run_grows() {
    let mut h = host(HandoffGraph::new(vec![], vec![]));
    assert!(find(&mut h, "No agents yet").is_some());
    h.widget.push_agent(HandoffAgent::new("a", "One"));
    h.widget.push_handoff(Handoff::new("a", "b", "too early"));
    h.widget.push_agent(HandoffAgent::new("b", "Two"));
    h.widget
        .set_agent("b", ActivityState::Working, "Reads the brief");
    fit(&mut h);
    assert!(
        node(&mut h, "Two")
            .description
            .is_some_and(|d| d.contains("Reads the brief") && d.contains("too early"))
    );
}

#[test]
fn too_many_agents_say_what_is_missing() {
    let agents = (0..70)
        .map(|i| HandoffAgent::new(format!("{i}"), format!("Agent {i}")))
        .collect();
    let mut h = host(HandoffGraph::new(agents, vec![]));
    assert!(
        find(&mut h, "22 more agents are not shown").is_some(),
        "{:?}",
        names(&mut h)
    );
}

#[test]
fn a_busy_agent_is_described_by_its_last_handoffs() {
    let agents = vec![
        HandoffAgent::new("a", "Hub"),
        HandoffAgent::new("b", "Spoke"),
    ];
    let pass = |i| Handoff::new("a", "b", format!("part {i}."));
    let mut h = host(HandoffGraph::new(agents, (0..300).map(pass).collect()));
    let about = node(&mut h, "Hub").description.unwrap_or_default();
    assert!(about.contains("294 earlier handoffs"), "{about}");
    assert!(about.contains("part 299.") && about.contains("part 294."));
    assert!(!about.contains("part 293."));
}

#[test]
fn an_agent_without_room_is_counted_once() {
    let agents = (0..48).map(|i| HandoffAgent::new(format!("{i}"), format!("Agent {i}")));
    let mut graph = HandoffGraph::new(agents.collect(), vec![]);
    for _ in 0..10 {
        graph.push_agent(HandoffAgent::new("late", "Late"));
    }
    let mut h = host(graph);
    assert!(find(&mut h, "1 more agent is not shown").is_some());
}

#[test]
fn rests_at_once_when_the_last_parcel_arrives() {
    let mut h = host(graph());
    assert!(h.widget.wants_tick());
    h.widget
        .set_handoff_state("api", "review", HandoffState::Accepted);
    h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(!h.widget.wants_tick());
}

#[test]
fn a_join_tracks_missing_work_and_opens_the_contributor() {
    let make = || {
        let mut g = graph().with_join("review", ["api", "docs", "api"]);
        g.push_handoff(
            Handoff::new("api", "review", "Revision").with_state(HandoffState::Accepted),
        );
        g
    };
    audit_all("join", make);
    audit_all("empty join", || {
        HandoffGraph::new(vec![], vec![]).with_join("review", ["api"])
    });
    for compact in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = true;
        let mut h = host_at(make(), theme, if compact { 320 } else { 720 }, compact);
        node(&mut h, "Reviewer received 1 of 2");
        focus(&mut h);
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.selected(), Some("docs"));
        keys(&mut h, &[Key::Enter]);
        assert_eq!(h.widget.take_opened().as_deref(), Some("docs"));
        h.widget.select("api");
        click_on(&mut h, "Inspect Writer");
        assert_eq!(h.widget.selected(), Some("docs"));
        h.widget.push_handoff(
            Handoff::new("docs", "review", "Outline").with_state(HandoffState::Returned),
        );
        fit(&mut h);
        assert!(
            node(&mut h, "Reviewer received")
                .label
                .contains("Writer sent “Outline” back")
        );
        h.widget.select("api");
        assistive_press(&mut h, "Inspect Writer");
        assert_eq!(h.widget.selected(), Some("docs"));
        let updates = announced(&mut h, |h| {
            h.widget
                .set_handoff_state("docs", "review", HandoffState::Accepted)
        });
        assert!(
            updates.iter().any(|text| text.contains("received 2 of 2")),
            "{updates:?}"
        );
        assert!(find(&mut h, "Inspect Writer").is_none());
        assert_still(&mut h);
    }
    // The older patch in transit has been superseded on this wire.
    assert_still(&mut host(make()));
}

#[test]
fn a_failed_agent_is_counted_and_its_long_name_shows_whole_on_a_phone() {
    let name = "North Coast Passenger Services and Accessible Travel Coordinator";
    let graph = HandoffGraph::new(
        vec![
            HandoffAgent::new("plan", "Planner"),
            HandoffAgent::new("coast", name).with_state(ActivityState::Failed),
        ],
        vec![Handoff::new("plan", "coast", "Times").with_state(HandoffState::Accepted)],
    )
    .with_selected("coast");
    let mut h = host_at(graph, Theme::default_light(), 320, true);
    node(&mut h, "2 agents, 0 working, 1 failed");
    assert!(h.audit().is_empty());
    let shown: Vec<String> = drawn(&mut h).into_iter().map(|(text, _)| text).collect();
    assert!(shown.join(" ").contains("Coordinator, failed"), "{shown:?}");
}
