//! `CompanionCrew`: members, selection, hand-offs, wrapping, rest and hostile input.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

const NAMES: [&str; 5] = ["Juniper", "Marlow", "Wisp", "Lumen", "Hazel"];
fn crew() -> CompanionCrew {
    CompanionCrew::new(NAMES.map(|n| CrewMember::new(n.to_lowercase(), n)))
}
fn events(w: &mut CompanionCrew) -> Vec<CrewEvent> {
    std::iter::from_fn(|| w.take_event()).collect()
}

#[test]
fn pointer_selects_and_a_second_press_opens() {
    let mut h = host(crew(), 700, 200);
    let at = node(&mut h, "Wisp").bounds.center();
    click(&mut h, at);
    assert_eq!(h.widget.selected(), Some("wisp"));
    click(&mut h, at);
    assert_eq!(
        events(&mut h.widget),
        [
            CrewEvent::Selected("wisp".into()),
            CrewEvent::Opened("wisp".into())
        ]
    );
    let s = node(&mut h, "Wisp").semantics.expect("semantics");
    assert_eq!(s.role, Some(AccessRole::ListBoxOption));
    assert_eq!(s.states.selected, Some(true));
}

#[test]
fn arrows_move_by_cell_and_row_and_letters_jump() {
    // Three in a row, then two.
    let mut h = host(crew(), 420, 400);
    h.layout();
    h.focused = Some(h.widget.id());
    let expect = [
        (Key::ArrowRight, "marlow"),
        (Key::ArrowDown, "hazel"),
        (Key::ArrowUp, "marlow"),
        (Key::End, "hazel"),
        (Key::Home, "juniper"),
        (Key::Character('w'), "wisp"),
        (Key::ArrowLeft, "marlow"),
    ];
    for (k, id) in expect {
        assert!(press(&mut h, k).handled, "{k:?}");
        assert_eq!(h.widget.selected(), Some(id), "{k:?}");
    }
    events(&mut h.widget);
    press(&mut h, Key::Enter);
    assert_eq!(events(&mut h.widget), [CrewEvent::Opened("marlow".into())]);
}

#[test]
fn assistive_press_selects() {
    let mut h = host(crew(), 700, 200);
    let id = node(&mut h, "Lumen").id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(h.widget.selected(), Some("lumen"));
}

#[test]
fn a_hand_off_flies_arrives_and_is_told() {
    let mut h = host(crew(), 700, 200);
    h.layout();
    run(&mut h, 13_000.);
    assert!(!h.is_tick_armed());
    let rest = pixels(&mut h);
    assert!(h.widget.hand_off("juniper", "wisp", "Survey notes"));
    h.layout();
    assert!(h.is_tick_armed());
    run(&mut h, 300.);
    assert!(h.widget.is_handing_off());
    assert_ne!(rest, pixels(&mut h));
    assert!(events(&mut h.widget).is_empty());
    run(&mut h, 600.);
    assert!(!h.widget.is_handing_off());
    let item = HandOff {
        from: "juniper".into(),
        to: "wisp".into(),
        what: "Survey notes".into(),
    };
    assert_eq!(events(&mut h.widget), [CrewEvent::Arrived(item)]);
    assert_eq!(
        value(&node(&mut h, "Last hand-off")),
        "Juniper gave Survey notes to Wisp"
    );
    // The receiver's own state is untouched by its moment of joy, and all come to rest.
    assert!(h.widget.members().all(|m| m.state == CompanionState::Idle));
    run(&mut h, 20_000.);
    assert!(!h.is_tick_armed());
}

#[test]
fn hand_offs_follow_each_other_and_wrong_ones_are_refused() {
    let mut h = host(crew(), 700, 200);
    h.layout();
    assert!(!h.widget.hand_off("juniper", "juniper", "x"));
    assert!(!h.widget.hand_off("juniper", "nobody", "x"));
    assert!(!h.widget.is_handing_off());
    for n in 0..3 {
        h.widget.hand_off("juniper", "wisp", format!("{n}"));
    }
    h.layout();
    run(&mut h, 1_000.);
    assert_eq!(events(&mut h.widget).len(), 1);
    run(&mut h, 2_000.);
    assert_eq!(events(&mut h.widget).len(), 2);
    // A flood stays bounded, and nothing is lost but the flight.
    for n in 0..50 {
        h.widget.hand_off("juniper", "wisp", format!("{n}"));
    }
    run(&mut h, 8_000.);
    assert_eq!(events(&mut h.widget).len(), 50);
}

#[test]
fn a_member_may_leave_while_something_is_on_its_way() {
    let mut h = host(crew(), 700, 200);
    h.layout();
    h.widget.hand_off("juniper", "wisp", "Notes");
    run(&mut h, 200.);
    h.widget
        .set_members([CrewMember::new("juniper", "Juniper")]);
    h.layout();
    run(&mut h, 1_500.);
    h.render();
    assert!(!h.widget.is_handing_off());
}

#[test]
fn reduced_motion_delivers_at_once_with_words_only() {
    let mut h = still(crew(), 700, 200);
    h.layout();
    let before = pixels(&mut h);
    h.widget.hand_off("juniper", "wisp", "Notes");
    h.layout();
    assert!(!h.widget.is_handing_off());
    assert_eq!(
        value(&node(&mut h, "Last hand-off")),
        "Juniper gave Notes to Wisp"
    );
    assert_ne!(before, pixels(&mut h));
    // Only the line has to go away again.
    run(&mut h, 4_200.);
    assert!(!h.is_tick_armed());
    assert_eq!(before, pixels(&mut h));
}

#[test]
fn members_keep_their_pose_and_selection_when_the_list_changes() {
    let mut h = host(crew().with_selected("wisp"), 700, 200);
    h.layout();
    run(&mut h, 500.);
    let before = pixels(&mut h);
    h.widget
        .set_members(NAMES.map(|n| CrewMember::new(n.to_lowercase(), n)));
    assert_eq!(before, pixels(&mut h));
    assert_eq!(h.widget.selected(), Some("wisp"));
    h.widget.set_members([CrewMember::new("a", "Ada")]);
    assert_eq!(h.widget.selected(), None);
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[120, 390, 800], 900, crew);
    audit_everywhere(&[320], 200, || CompanionCrew::new([]));
}

#[test]
fn hostile_input_is_bounded() {
    abuse(CompanionCrew::new((0..60).map(|n| {
        CrewMember::new(format!("{}", n % 7), "→é　\u{202E}".repeat(5_000))
            .with_status("word\n".repeat(5_000))
    })));
    abuse(CompanionCrew::new([]));
}
