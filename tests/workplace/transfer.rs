use super::*;

#[test]
fn preview_cancel_and_import_only_the_missing_threads() {
    let (mut host, store) = wide("sessions");
    let before = store.borrow().threads.len();
    press(&mut host, "Import sessions");
    assert!(there(&mut host, "Archive contents"));
    assert!(host.audit().is_empty());
    press(&mut host, "Back");
    assert_eq!(store.borrow().threads.len(), before);
    press(&mut host, "Import sessions");
    press(&mut host, "Import 2 sessions");
    assert_eq!(store.borrow().threads.len(), before + 2);
    assert!(there(&mut host, "Nothing new to import"));
    press(&mut host, "Undo");
    assert_eq!(store.borrow().threads.len(), before);
    assert!(there(&mut host, "Import 2 sessions"));
}
