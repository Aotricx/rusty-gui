use super::*;

fn finish(host: &mut HeadlessHost<Root>) {
    host.dispatch(&Event::Tick { dt_ms: 5000. });
    settle(host);
}

#[test]
fn returning_a_draft_does_not_write_a_note_and_accepting_only_writes_once() {
    let (mut host, store) = wide("autopilot");
    let count = store.borrow().notes.len();
    press(&mut host, "Review");
    press(&mut host, "Send back");
    assert_eq!(store.borrow().notes.len(), count);
    press(&mut host, "Tasks");
    assert!(there(&mut host, "Revising"));
    finish(&mut host);
    press(&mut host, "Review");
    assert!(host.audit().is_empty());
    press(&mut host, "Accept");
    assert_eq!(store.borrow().notes.len(), count + 1);
    assert!(
        store
            .borrow()
            .notes
            .last()
            .unwrap()
            .source
            .contains("Collect the bell")
    );
    assert!(!there(&mut host, "Accept"));
    press(&mut host, "Open note");
    assert!(there(&mut host, "Opening handover"));
}

#[test]
fn a_calendar_check_waits_for_consent_and_pause_holds_it_even_in_the_background() {
    let (mut host, _) = start("assistant", Theme::default_light(), true);
    host.width = 320;
    settle(&mut host);
    press(&mut host, "Autopilot");
    press(&mut host, "Questions");
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    press(&mut host, "Approve");
    press(&mut host, "Pause");
    finish(&mut host);
    press(&mut host, "Findings");
    assert!(!there(&mut host, "Today's schedule"));
    press(&mut host, "Resume");
    press(&mut host, "Back");
    finish(&mut host);
    press(&mut host, "Autopilot");
    press(&mut host, "Findings");
    assert!(there(&mut host, "Today's schedule"));
}

#[test]
fn stopping_cancels_work_and_does_not_restore_revoked_access() {
    let (mut host, _) = wide("autopilot");
    press(&mut host, "Questions");
    press(&mut host, "Deny");
    press(&mut host, "Review");
    press(&mut host, "Send back");
    press(&mut host, "Access");
    press(&mut host, "Read opening checklist");
    finish(&mut host);
    press(&mut host, "Review");
    assert!(!there(&mut host, "Accept"));
    press(&mut host, "Stop");
    press(&mut host, "Start");
    finish(&mut host);
    press(&mut host, "Tasks");
    assert!(there(&mut host, "Access needed"));
    press(&mut host, "Findings");
    assert!(!there(&mut host, "Today's schedule"));
}

#[test]
fn edits_survive_switching_sections_and_undo_returns_to_review() {
    let (mut host, store) = start("autopilot", Theme::default_dark(), true);
    let count = store.borrow().notes.len();
    press(&mut host, "Review");
    press(&mut host, "Handover draft");
    host.type_text("North entrance. ");
    press(&mut host, "Access");
    press(&mut host, "Show access details");
    assert!(there(&mut host, "Work calendar"));
    assert!(host.audit().is_empty());
    press(&mut host, "Review");
    press(&mut host, "Accept");
    assert!(
        store
            .borrow()
            .notes
            .last()
            .unwrap()
            .source
            .contains("North entrance.")
    );
    press(&mut host, "Undo");
    assert_eq!(store.borrow().notes.len(), count);
    assert!(there(&mut host, "Accept"));
}
