//! Link cards follow the original items and never fetch an address.
use super::*;

#[test]
fn the_conversation_opens_a_note_and_a_linked_picture() {
    let (mut host, _) = start("files", Theme::default_dark(), true);
    press(&mut host, "Exhibition");
    press(&mut host, "Path");
    press(&mut host, "Links");
    press(&mut host, "Tides, the text for room 7");
    assert!(there(&mut host, "Find in note"));
    let (mut host, _) = wide("links");
    press(&mut host, "Room 7.png");
    assert!(there(&mut host, "Share file"));
}

#[test]
fn a_new_link_reflects_a_rename_and_loses_its_action_after_deletion() {
    let (mut host, store) = wide("links");
    store.borrow_mut().send(
        "exhibition",
        "Please check https://example.com/files/431.",
        None,
        vec![],
    );
    settle(&mut host);
    assert!(there(&mut host, "Announcement.md"));
    store.borrow_mut().rename_file(431, "News.md").unwrap();
    settle(&mut host);
    assert!(there(&mut host, "News.md"));
    store.borrow_mut().delete_file(431);
    settle(&mut host);
    assert!(!there(&mut host, "News.md"));
    settle(&mut host);
    assert!(!there(&mut host, "Announcement.md"));
    assert!(host.audit().is_empty());
}

#[test]
fn an_address_must_be_a_web_link() {
    let (_, store) = wide("links");
    let data = store.borrow();
    for text in [
        "no link",
        "javascript:alert(1)",
        "file:///tmp/a",
        "mailto:office@example.com",
    ] {
        assert!(app::links::preview(&data, text).is_none());
    }
    assert!(app::links::preview(&data, "[Office](https://office.example.com)").is_some());
}
