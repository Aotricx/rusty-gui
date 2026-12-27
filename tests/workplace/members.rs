//! A group roster also determines who can see the group's files.
use super::*;
use app::sharing::Role;

#[test]
fn invite_change_role_and_remove_a_space_member() {
    let (mut host, store) = wide("members");
    assert_eq!(store.borrow().access(421, 9), None);
    press(&mut host, "Find a person");
    host.type_text("barbara");
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Invite");
    assert!(host.audit().is_empty());
    assert_eq!(store.borrow().access(421, 9), Some(Role::View));
    press(&mut host, "Role for Barbara Liskov");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(store.borrow().manages("exhibition", 9));
    press(&mut host, "Remove Barbara Liskov");
    assert_eq!(store.borrow().access(421, 9), None);
    press(&mut host, "Undo");
    assert_eq!(store.borrow().access(421, 9), Some(Role::View));
    assert!(store.borrow().manages("exhibition", 9));
}

#[test]
fn the_space_owner_stays_and_back_returns_to_the_folder() {
    let (mut host, _) = start("files", Theme::default_dark(), true);
    press(&mut host, "Exhibition");
    press(&mut host, "Path");
    press(&mut host, "Members");
    assert!(!there(&mut host, "Remove Ada Lovelace"));
    assert!(there(&mut host, "Find a person"));
    press(&mut host, "Back");
    assert!(there(&mut host, "Rooms"));
}
