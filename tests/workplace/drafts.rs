//! Recovering two edits of one mail.
use super::*;

#[test]
fn both_copies_can_be_kept_as_independent_drafts() {
    let (mut host, store) = start("drafts", Theme::default_dark(), true);
    let original = store.borrow().mail(11).unwrap().body.clone();
    press(&mut host, "Keep both");
    assert!(there(&mut host, "Send"));
    let data = store.borrow();
    assert_eq!(data.mail(11).unwrap().body, original);
    assert!(data.mails.iter().any(|m| m.folder == "drafts"
        && m.id != 11
        && m.from.1 == "press@example.com"
        && !m.files.is_empty()));
    assert!(data.other_draft.is_none());
}

#[test]
fn cancellation_keeps_both_edits_and_a_confirmed_choice_opens_the_right_one() {
    let (mut host, store) = wide("mail");
    let tree = host.accessibility_tree();
    let folder = tree
        .iter()
        .find(|n| n.access_role == AccessRole::TreeItem && n.label.starts_with("Drafts"))
        .unwrap();
    press(&mut host, &folder.label);
    settle(&mut host);
    press(&mut host, "To culture@news.example.com");
    press(&mut host, "Use server copy");
    host.press_key(Key::Escape);
    settle(&mut host);
    let original = store.borrow().other_draft.clone().unwrap();
    press(&mut host, "Use server copy");
    press(&mut host, "Continue");
    assert!(there(&mut host, "Send"));
    let data = store.borrow();
    let mail = data.mail(11).unwrap();
    assert_eq!(mail.body, original.body);
    assert_eq!(mail.from, original.from);
    assert_eq!(mail.files, original.files);
    assert!(data.other_draft.is_none());
}
