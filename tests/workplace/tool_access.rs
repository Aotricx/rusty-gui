use super::*;

#[test]
fn an_assistant_can_write_once_or_until_access_is_revoked() {
    let (mut host, store) = wide("assistant");
    press(&mut host, "Tool access");
    let count = || store.borrow().files_in(Some(401)).len();
    let start = count();
    press(&mut host, "Save checklist");
    assert_eq!(count(), start);
    press(&mut host, "Approve");
    assert_eq!(count(), start + 1);
    press(&mut host, "Save checklist");
    press(&mut host, "Always allow");
    press(&mut host, "Save checklist");
    assert_eq!(count(), start + 3);
    press(&mut host, "Revoke");
    press(&mut host, "Save checklist");
    press(&mut host, "Deny");
    assert_eq!(count(), start + 3);
    assert!(there(&mut host, "Denied"));
}

#[test]
fn permission_to_list_a_folder_does_not_authorize_writing_or_another_folder() {
    let (mut host, _) = start("tool-access", Theme::default_light(), true);
    press(&mut host, "List files");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Always allow");
    assert!(there(&mut host, "Rooms"));
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Save checklist");
    assert!(there(&mut host, "Approve"));
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Folder");
    press(&mut host, "Press");
    press(&mut host, "List files");
    assert!(there(&mut host, "Approve"));
}
