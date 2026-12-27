//! Linking a service changes the same folders and calendars the rest of the app uses.
use super::*;

#[test]
fn a_different_browser_account_cannot_be_linked_by_mistake() {
    let (mut host, store) = start("connections", Theme::default_dark(), true);
    let before = store.borrow().connections.len();
    press(&mut host, "Add account");
    press(&mut host, "Quay Post");
    press(&mut host, "Browser account");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Allow access");
    assert!(there(&mut host, "Switch account"));
    assert_eq!(store.borrow().connections.len(), before);
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Allow access");
    press(&mut host, "Switch account");
    press(&mut host, "Allow access");
    assert_eq!(store.borrow().connections.len(), before);
    press(&mut host, "Connect");
    let data = store.borrow();
    assert_eq!(data.connections.len(), before + 1);
    assert_eq!(
        data.connections.last().unwrap().account,
        "studio@quay.example.com"
    );
    assert!(there(&mut host, "Add account"));
}

#[test]
fn test_the_server_again_after_edits_and_after_reconnecting() {
    let (mut host, store) = wide("account-server");
    let before = store.borrow().connections.len();
    press(&mut host, "Test connection");
    assert!(there(&mut host, "Connection ready"));
    press(&mut host, "Server address");
    host.press_key(Key::End);
    host.type_text("x");
    assert!(!there(&mut host, "Connection ready"));
    press(&mut host, "Test connection");
    assert!(there(&mut host, "Server not found"));
    press(&mut host, "Server address");
    host.press_key(Key::End);
    host.press_key(Key::Backspace);
    store.borrow_mut().set_online(false);
    settle(&mut host);
    assert!(there(&mut host, "Offline"));
    assert_eq!(store.borrow().connections.len(), before);
    store.borrow_mut().set_online(true);
    settle(&mut host);
    press(&mut host, "Test connection");
    press(&mut host, "Continue");
    press(&mut host, "Studio orders");
    press(&mut host, "Print dates");
    press(&mut host, "Connect");
    let data = store.borrow();
    assert_eq!(data.connections.len(), before + 1);
    assert!(data.folders.iter().any(|f| f.name == "Studio orders"));
    assert!(
        data.calendars
            .iter()
            .any(|c| c.name == "Print dates" && c.shown)
    );
}

#[test]
fn a_bad_outgoing_host_can_be_repaired_without_retyping_other_settings() {
    let (mut host, store) = wide("accounts");
    press(&mut host, "Open standards");
    press(&mut host, "Outgoing mail");
    host.press_key(Key::End);
    host.type_text("x");
    press(&mut host, "Test connection");
    assert!(there(&mut host, "Check outgoing mail"));
    press(&mut host, "Outgoing mail");
    host.press_key(Key::End);
    host.press_key(Key::Backspace);
    press(&mut host, "Test connection");
    press(&mut host, "Continue");
    press(&mut host, "Back");
    assert!(there(&mut host, "Outgoing mail"));
    press(&mut host, "Continue");
    press(&mut host, "Connect");
    assert_eq!(
        store.borrow().connections.last().unwrap().name,
        "Mail and calendar"
    );
}

#[test]
fn mailbox_and_calendar_choices_apply_only_after_saving() {
    let (mut host, store) = wide("connections");
    press(&mut host, "Manage");
    press(&mut host, "Gallery desk");
    press(&mut host, "Work");
    press(&mut host, "Back");
    assert!(store.borrow().calendars[0].shown);
    assert!(
        !store
            .borrow()
            .folders
            .iter()
            .any(|f| f.name == "Gallery desk")
    );
    press(&mut host, "Manage");
    press(&mut host, "Gallery desk");
    press(&mut host, "Work");
    press(&mut host, "Save changes");
    assert!(!store.borrow().calendars[0].shown);
    assert!(store.borrow().calendars[1].shown);
    press(&mut host, "Mail");
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.starts_with("Gallery desk"))
    );
    let review_visible = |host: &mut HeadlessHost<Root>| {
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.starts_with("Lighting review,"))
    };
    press(&mut host, "Calendar");
    assert!(!review_visible(&mut host));
    press(&mut host, "Settings");
    press(&mut host, "Manage");
    press(&mut host, "Work");
    press(&mut host, "Save changes");
    press(&mut host, "Calendar");
    assert!(review_visible(&mut host));
}

#[test]
fn removing_and_undoing_a_connection_preserves_local_work() {
    let (mut host, store) = start("connections", Theme::default_light(), true);
    let before = store.borrow().connections.len();
    let drafts = mails_in(&store.borrow(), "drafts");
    press(&mut host, "Manage");
    press(&mut host, "Remove account");
    press(&mut host, "Cancel");
    assert_eq!(store.borrow().connections.len(), before);
    press(&mut host, "Remove account");
    press(&mut host, "Remove from device");
    assert_eq!(store.borrow().connections.len(), before - 1);
    assert!(!store.borrow().calendars[0].shown);
    assert_eq!(mails_in(&store.borrow(), "drafts"), drafts);
    press(&mut host, "Undo");
    assert_eq!(store.borrow().connections.len(), before);
    assert!(store.borrow().calendars[0].shown);
    assert!(host.audit().is_empty());
}

#[test]
fn a_mailbox_with_saved_messages_becomes_local_when_disconnected() {
    let (mut host, store) = wide("connections");
    press(&mut host, "Manage");
    press(&mut host, "Gallery desk");
    press(&mut host, "Save changes");
    let id = store
        .borrow()
        .folders
        .iter()
        .find(|f| f.name == "Gallery desk")
        .unwrap()
        .id;
    store.borrow_mut().move_mail(&[1], id);
    settle(&mut host);
    press(&mut host, "Manage");
    press(&mut host, "Remove account");
    press(&mut host, "Remove from device");
    let data = store.borrow();
    assert_eq!(data.mail(1).unwrap().folder, id);
    assert!(
        data.folders
            .iter()
            .any(|f| f.id == id && f.name.contains("local"))
    );
}

#[test]
fn trying_the_same_address_twice_does_not_duplicate_the_account() {
    let (mut host, store) = wide("connections");
    press(&mut host, "Add account");
    press(&mut host, "Quay Post");
    press(&mut host, "Allow access");
    press(&mut host, "Connect");
    let count = store.borrow().connections.len();
    press(&mut host, "Add account");
    press(&mut host, "Quay Post");
    press(&mut host, "Allow access");
    assert!(there(&mut host, "Already connected"));
    assert_eq!(store.borrow().connections.len(), count);
    press(&mut host, "Back");
    press(&mut host, "Back");
    assert!(there(&mut host, "Manage"));
}
