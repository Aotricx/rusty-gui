use super::*;

#[test]
fn transcript_opens_at_the_question_and_jumps_to_the_end() {
    let (mut host, _) = start("answer", Theme::default_dark(), true);
    press(&mut host, "Transcript");
    assert!(!there(&mut host, "Ask the assistant"));
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.starts_with("How should the storm"))
    );
    assert!(host.audit().is_empty());
    press(&mut host, "Jump to latest");
    assert!(!there(&mut host, "Jump to latest"));
    press(&mut host, "Back");
    assert!(there(&mut host, "Ask the assistant"));
}

#[test]
fn transcript_shows_a_request_without_offering_to_send_mail() {
    let (mut host, _) = wide("assistant");
    press(&mut host, "Transcript");
    assert!(there(&mut host, "Accept the offer?"));
    assert!(!there(&mut host, "Approve"));
}
