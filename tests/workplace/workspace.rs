use super::*;

#[test]
fn a_private_edit_only_reaches_the_note_after_review() {
    let (mut host, store) = start("sessions", Theme::default_light(), true);
    let text = || store.borrow().note(302).unwrap().source.clone();
    let initial = text();
    press(&mut host, "Work on a copy");
    press(&mut host, "Prepare draft");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    assert_eq!(text(), initial);
    press(&mut host, "Back");
    press(&mut host, "Work on a copy");
    press(&mut host, "Discard draft");
    assert_eq!(text(), initial);
    press(&mut host, "Prepare draft");
    press(&mut host, "Apply changes");
    assert_ne!(text(), initial);
    press(&mut host, "Undo");
    assert_eq!(text(), initial);
}

#[test]
fn a_newer_note_cannot_be_overwritten_by_an_old_draft() {
    let (mut host, store) = wide("workspace");
    press(&mut host, "Prepare draft");
    store.borrow_mut().write_note(302, "A later change");
    settle(&mut host);
    press(&mut host, "Apply changes");
    assert_eq!(store.borrow().note(302).unwrap().source, "A later change");
    assert!(there(&mut host, "The note changed. Prepare a fresh draft."));
}
