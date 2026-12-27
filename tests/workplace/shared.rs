//! Follow an invitation into the original item.
use super::*;

#[test]
fn search_invitations_by_sender_then_open_a_note() {
    let (mut host, _) = start("files", Theme::default_light(), true);
    press(&mut host, "Shared with me");
    press(&mut host, "Search shared items");
    host.type_text("grace");
    settle(&mut host);
    assert!(!there(&mut host, "Prices.csv"));
    press(&mut host, "Tides, the text for room 7");
    assert!(there(&mut host, "Find in note"));
}

#[test]
fn the_list_tracks_renames_deletions_and_undo() {
    let (mut host, store) = wide("shared");
    store.borrow_mut().rename_file(404, "Budget.csv").unwrap();
    settle(&mut host);
    assert!(there(&mut host, "Budget.csv"));
    let undo = store.borrow_mut().delete_file(404).unwrap();
    settle(&mut host);
    assert!(!there(&mut host, "Budget.csv"));
    store.borrow_mut().undo(undo);
    settle(&mut host);
    press(&mut host, "Budget.csv");
    assert!(there(&mut host, "Share file"));
}
