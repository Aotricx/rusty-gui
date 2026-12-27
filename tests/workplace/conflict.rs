//! The two sides remain safe until the user resolves the conflict.
use super::*;

#[test]
fn leave_then_keep_both_changes_without_duplicate_paragraphs() {
    let (mut host, store) = wide("notes");
    press(&mut host, "Meetings");
    press(&mut host, "Round table, 15 June");
    press(&mut host, "Resolve edits");
    press(&mut host, "Back");
    assert!(there(&mut host, "Resolve edits"));
    press(&mut host, "Resolve edits");
    press(&mut host, "Keep both");
    press(&mut host, "Save note");
    assert!(!there(&mut host, "Resolve edits"));
    let data = store.borrow();
    let note = data.note(304).unwrap();
    assert_eq!(note.source.matches("The hall").count(), 1);
    assert!(note.source.contains("Grace collects the bell\n- Bring"));
    assert!(
        note.versions
            .iter()
            .any(|v| v.2.contains("Bring") && !v.2.contains("Grace collects"))
    );
    assert!(
        note.versions
            .iter()
            .any(|v| v.2.contains("Grace collects") && !v.2.contains("Bring"))
    );
}

#[test]
fn the_choice_survives_reconnecting_and_the_local_copy_stays_in_history() {
    let (mut host, store) = start("conflict", Theme::default_light(), true);
    let old = store.borrow().note(304).unwrap().source.clone();
    store.borrow_mut().set_online(false);
    settle(&mut host);
    press(&mut host, "Grace Hopper");
    assert_eq!(store.borrow().note(304).unwrap().source, old);
    store.borrow_mut().set_online(true);
    settle(&mut host);
    press(&mut host, "Save note");
    assert!(there(&mut host, "Note history"));
    let data = store.borrow();
    let note = data.note(304).unwrap();
    assert!(note.source.contains("Bring"));
    assert!(!note.source.contains("Grace collects"));
    assert_eq!(note.versions.last().unwrap().2, old);
}
