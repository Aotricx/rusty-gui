use super::*;

#[test]
fn the_same_filter_follows_a_session_into_the_other_layout() {
    let (mut host, _) = wide("sessions");
    press(&mut host, "Find a session");
    host.type_text("evening");
    settle(&mut host);
    press(&mut host, "Cards");
    assert!(!there(&mut host, "How loud the storm may be"));
    press(&mut host, "Waiting");
    assert!(there(&mut host, "No matching sessions"));
    press(&mut host, "All");
    assert!(host.audit().is_empty());
    press(&mut host, "Names for the evening");
    assert!(there(&mut host, "Ask the assistant"));
}

#[test]
fn phone_returns_to_assistant_and_starts_a_session() {
    let (mut host, store) = start("assistant", Theme::default_light(), true);
    host.width = 320;
    settle(&mut host);
    press(&mut host, "Sessions");
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    press(&mut host, "Back");
    press(&mut host, "Sessions");
    let n = store.borrow().threads.len();
    press(&mut host, "New session");
    assert_eq!(store.borrow().threads.len(), n + 1);
    assert!(there(&mut host, "Ask the assistant"));
}
