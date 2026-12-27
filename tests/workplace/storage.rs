//! Storage changes along with the actual files.
use super::*;

#[test]
fn the_last_upload_fills_storage_and_cleanup_can_be_undone() {
    let (mut host, store) = start("files", Theme::default_dark(), true);
    press(&mut host, "Storage");
    assert!(there(&mut host, "Almost full"));
    press(&mut host, "Upload proofs");
    assert!(there(&mut host, "Storage full"));
    assert!(!store.borrow().can_store(1));
    press(&mut host, "Delete Opening film.mov");
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(!store.borrow().can_store(1));
    press(&mut host, "Delete Opening film.mov");
    press(&mut host, "Delete file");
    assert!(store.borrow().can_store(1));
    assert!(!there(&mut host, "Almost full"));
    press(&mut host, "Undo");
    assert!(there(&mut host, "Storage full"));
    assert!(!store.borrow().can_store(1));
}

#[test]
fn when_full_an_upload_leads_to_cleanup_and_can_be_retried() {
    let (mut host, store) = wide("files");
    press(&mut host, "Storage");
    press(&mut host, "Upload proofs");
    press(&mut host, "Back");
    press(&mut host, "Upload");
    assert!(there(&mut host, "Storage full"));
    assert!(!there(&mut host, "Cancel upload"));
    press(&mut host, "Delete Opening film.mov");
    press(&mut host, "Delete file");
    press(&mut host, "Back");
    press(&mut host, "Upload");
    host.dispatch(&Event::Tick { dt_ms: 5000. });
    settle(&mut host);
    assert!(
        store
            .borrow()
            .files
            .iter()
            .any(|f| f.name == "Visitor guide.md")
    );
}
