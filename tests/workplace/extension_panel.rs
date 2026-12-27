use super::*;

#[test]
fn opening_a_panel_requires_a_running_extension_and_actions_stay_local() {
    let (mut host, store) = start("extensions", Theme::default_dark(), true);
    press(&mut host, "Tide clock");
    press(&mut host, "Turn off");
    assert!(!there(&mut host, "Open panel"));
    press(&mut host, "Turn on");
    press(&mut host, "Open panel");
    press(&mut host, "West pier");
    press(&mut host, "Reminder name");
    host.type_text("Meet at the boat");
    press(&mut host, "Add reminder");
    assert!(there(&mut host, "Meet at the boat · West pier"));
    press(&mut host, "Back");
    press(&mut host, "Open panel");
    assert!(there(&mut host, "Meet at the boat · West pier"));
    store.borrow_mut().extensions[0].on = false;
    store.borrow_mut().changed();
    settle(&mut host);
    assert!(!there(&mut host, "Add reminder"));
    assert!(there(&mut host, "Panel unavailable"));
}

#[test]
fn a_damaged_part_leaves_the_rest_of_the_panel_usable() {
    let (mut host, _) = wide("extensions");
    press(&mut host, "Quick polls");
    press(&mut host, "Try again");
    press(&mut host, "Open panel");
    assert!(there(&mut host, "Some parts could not be displayed."));
    press(&mut host, "Question");
    host.type_text("Open after lunch?");
    press(&mut host, "Create poll");
    assert!(there(&mut host, "Open after lunch?"));
    assert!(host.audit().is_empty());
}

#[test]
fn a_poll_shows_turnout_and_results_even_when_live_counts_are_missing() {
    let (mut host, _) = wide("extensions");
    press(&mut host, "Quick polls");
    press(&mut host, "Try again");
    press(&mut host, "Open panel");
    assert!(there(&mut host, "Turnout"));
    assert!(there(&mut host, "Votes by day"));
    assert!(there(&mut host, "Result data"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn the_host_asks_before_showing_the_harbour_guide() {
    let (mut host, _) = wide("extension-panel");
    press(&mut host, "Harbour guide");
    assert!(there(&mut host, "https://example.com/harbour"));
    press(&mut host, "Cancel");
    assert!(!there(&mut host, "Guide to the harbour"));
    press(&mut host, "Harbour guide");
    press(&mut host, "Open guide");
    assert!(there(&mut host, "Guide to the harbour"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn refreshing_results_keeps_the_question_in_progress() {
    let (mut host, _) = wide("extensions");
    press(&mut host, "Quick polls");
    press(&mut host, "Try again");
    press(&mut host, "Open panel");
    press(&mut host, "Question");
    host.type_text("Thursday");
    host.press_key(Key::Enter);
    host.type_text("or Friday?");
    press(&mut host, "Refresh results");
    assert!(there(&mut host, "Results up to date"));
    press(&mut host, "Create poll");
    assert!(there(&mut host, "Thursday\nor Friday?"));
}

#[test]
fn tapping_the_pier_picture_enlarges_it_without_losing_a_reminder() {
    let (mut host, _) = start("extension-panel", Theme::default_light(), true);
    press(&mut host, "Reminder name");
    host.type_text("Check the ramp");
    press(&mut host, "Water marks on the harbour posts");
    assert!(host.accessibility_tree().iter().any(|n| {
        n.value
            .as_ref()
            .is_some_and(|v| v.display() == "Actual pixels")
    }));
    press(&mut host, "Add reminder");
    assert!(there(&mut host, "Check the ramp · East pier"));
}

#[test]
fn a_picture_can_finish_loading_after_the_connection_returns() {
    let (mut host, store) = wide("extension-panel");
    store.borrow_mut().online = false;
    host.click_on("Refresh picture").unwrap();
    host.layout();
    assert!(there(&mut host, "Loading picture…"));
    host.step_tick(1000.);
    settle(&mut host);
    assert!(there(&mut host, "Picture unavailable"));
    store.borrow_mut().online = true;
    press(&mut host, "Refresh picture");
    host.step_tick(1000.);
    settle(&mut host);
    assert!(!there(&mut host, "Picture unavailable"));
    assert!(there(&mut host, "Water marks on the harbour posts"));
}
