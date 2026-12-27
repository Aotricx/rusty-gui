//! Restoring content is a new change. No copy is lost.
use super::*;

#[test]
fn compare_an_older_file_cancel_then_restore_and_reverse_it() {
    let (mut host, store) = wide("files");
    press(&mut host, "Press");
    press(&mut host, "Announcement.md");
    let original = store.borrow().file(431).unwrap().clone();
    press(&mut host, "File history");
    press(&mut host, "Earlier version");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Restore");
    host.press_key(Key::Escape);
    settle(&mut host);
    assert_eq!(store.borrow().file(431).unwrap().what, original.what);
    press(&mut host, "Restore");
    press(&mut host, "Restore version");
    assert_ne!(store.borrow().file(431).unwrap().what, original.what);
    press(&mut host, "Restore");
    press(&mut host, "Restore version");
    let data = store.borrow();
    let restored = data.file(431).unwrap();
    assert_eq!(
        (restored.what.clone(), restored.bytes),
        (original.what, original.bytes)
    );
    assert!(host.audit().is_empty());
}

#[test]
fn restoring_a_note_keeps_even_two_changes_in_the_same_minute() {
    let (mut host, store) = start("note", Theme::default_light(), true);
    store
        .borrow_mut()
        .write_note(301, "# A new title\n\nFirst edit");
    settle(&mut host);
    press(&mut host, "Note history");
    for _ in 0..2 {
        press(&mut host, "Restore");
        press(&mut host, "Restore version");
    }
    press(&mut host, "Back");
    assert!(there(&mut host, "Find in note"));
    let data = store.borrow();
    let note = data.note(301).unwrap();
    assert_eq!(note.title, "A new title");
    assert_eq!(note.source, "# A new title\n\nFirst edit");
    assert!(note.versions.last().unwrap().2.contains("checklist"));
}
