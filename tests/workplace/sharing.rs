//! Sharing changes apply immediately and belong to one item.
use super::*;
use app::sharing::{Recipient::*, Role};

#[test]
fn share_by_name_change_access_and_remove_a_group() {
    let (mut host, store) = wide("sharing");
    assert!(host.audit().is_empty());
    press(&mut host, "Person or group");
    host.type_text("worksh");
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Add");
    let role = || store.borrow().role(431, Group("workshop"));
    assert_eq!(role(), Some(Role::View));
    press(&mut host, "Access for Workshop");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(role(), Some(Role::Edit));
    press(&mut host, "Remove Workshop");
    assert!(role().is_none());
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(there(&mut host, "Share file"));
}

#[test]
fn folder_access_reaches_children_and_can_be_revoked_at_its_source() {
    let (mut host, store) = start("files", Theme::default_light(), true);
    press(&mut host, "Exhibition");
    press(&mut host, "Share folder");
    press(&mut host, "Person or group");
    host.type_text("barbara");
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Add");
    assert_eq!(store.borrow().access(421, 9), Some(Role::View));
    press(&mut host, "Remove Barbara Liskov");
    assert_eq!(store.borrow().access(421, 9), None);
}

#[test]
fn restricted_links_show_no_content_and_a_note_can_be_shared_read_only() {
    let (mut host, store) = wide("note");
    press(&mut host, "Share note");
    press(&mut host, "Guest view");
    assert!(there(&mut host, "Invitation required"));
    press(&mut host, "Back to sharing");
    press(&mut host, "Anyone with the link");
    let url = store.borrow().guest_link(301).unwrap();
    assert_eq!(store.borrow().linked_item(&url), Some(301));
    press(&mut host, "Guest view");
    assert!(there(&mut host, "View only"));
    assert!(host.audit().is_empty());
    press(&mut host, "Back to sharing");
    press(&mut host, "Anyone with the link");
    assert!(store.borrow().guest_link(301).is_none());
    press(&mut host, "Anyone with the link");
    assert_ne!(store.borrow().guest_link(301).unwrap(), url);
    assert!(store.borrow().linked_item(&url).is_none());
}
