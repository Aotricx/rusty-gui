//! What a person does in the screen "mail".
use super::*;

const PLAIN: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};

/// The middle of the first thing whose name starts like this.
fn middle(host: &mut HeadlessHost<Root>, role: AccessRole, name: &str) -> Point {
    let tree = host.accessibility_tree();
    let node = tree
        .iter()
        .find(|n| n.access_role == role && n.label.starts_with(name));
    node.unwrap_or_else(|| panic!("no {name}")).bounds.center()
}
fn button(host: &mut HeadlessHost<Root>, pos: Point, down: bool, modifiers: Modifiers) {
    let button = MouseButton::Left;
    host.dispatch(&if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    });
    settle(host);
}
/// Chooses two conversations without opening the second.
fn choose_two(host: &mut HeadlessHost<Root>) {
    let more = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..PLAIN
    };
    for (name, modifiers) in [("Radia Perlman", PLAIN), ("Harbour office", more)] {
        let at = middle(host, AccessRole::ListBoxOption, name);
        button(host, at, true, modifiers);
        button(host, at, false, modifiers);
    }
    assert!(there(host, "2 chosen"));
}

#[test]
fn several_mails_are_deleted_and_come_back_together() {
    let (mut host, store) = wide("mail");
    let count = |folder: &str| mails_in(&store.borrow(), folder);
    let (inbox, trash) = (count("inbox"), count("trash"));
    choose_two(&mut host);
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Delete");
    let gone = inbox - count("inbox");
    assert!(gone >= 2);
    assert_eq!(count("trash"), trash + gone);
    assert!(there(&mut host, "Search in this folder"));
    press(&mut host, "Undo");
    assert_eq!((count("inbox"), count("trash")), (inbox, trash));
}

#[test]
fn a_dialog_asks_for_the_folder() {
    let (mut host, store) = wide("mail");
    let before = mails_in(&store.borrow(), "archive");
    choose_two(&mut host);
    press(&mut host, "Move to a folder");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    let at = middle(&mut host, AccessRole::ListBoxOption, "Archive");
    button(&mut host, at, true, PLAIN);
    button(&mut host, at, false, PLAIN);
    assert!(mails_in(&store.borrow(), "archive") >= before + 2);
}

#[test]
fn a_mail_is_dragged_onto_a_folder() {
    let (mut host, store) = wide("mail");
    let before = mails_in(&store.borrow(), "archive");
    let from = middle(&mut host, AccessRole::ListBoxOption, "Harbour office");
    let to = middle(&mut host, AccessRole::TreeItem, "Archive");
    button(&mut host, from, true, PLAIN);
    host.dispatch(&Event::PointerMove(to));
    settle(&mut host);
    button(&mut host, to, false, PLAIN);
    assert!(mails_in(&store.borrow(), "archive") > before);
    assert!(there(&mut host, "Undo"));
}

#[test]
fn the_trash_is_emptied_and_brought_back() {
    let (mut host, store) = wide("mail");
    choose_two(&mut host);
    press(&mut host, "Delete");
    press(&mut host, "Close message");
    let before = mails_in(&store.borrow(), "trash");
    assert!(before > 0);
    let at = middle(&mut host, AccessRole::TreeItem, "Trash");
    button(&mut host, at, true, PLAIN);
    button(&mut host, at, false, PLAIN);
    press(&mut host, "Empty the trash");
    assert_eq!(mails_in(&store.borrow(), "trash"), 0);
    press(&mut host, "Undo");
    assert_eq!(mails_in(&store.borrow(), "trash"), before);
}

#[test]
fn a_phone_writes_a_mail_from_the_list() {
    let (mut host, _) = start("mail", Theme::default_light(), true);
    press(&mut host, "Write a mail");
    assert!(there(&mut host, "Subject"));
}

#[test]
fn the_sending_address_survives_undo_and_reopening() {
    for compact in [false, true] {
        let (mut host, store) = start("compose", Theme::default_light(), compact);
        assert!(host.audit().is_empty());
        press(&mut host, "From");
        host.press_key(Key::End);
        host.press_key(Key::Enter);
        settle(&mut host);
        press(&mut host, "To");
        host.type_text("grace@example.com");
        host.press_key(Key::Enter);
        press(&mut host, "Send");
        let id = store.borrow().mails.last().unwrap().id;
        let check = |folder| {
            let data = store.borrow();
            let mail = data.mail(id).unwrap();
            assert_eq!(mail.folder, folder);
            assert_eq!(mail.from.1, "press@example.com");
        };
        check("sent");
        press(&mut host, "Undo");
        check("drafts");
        if compact {
            press(&mut host, "Back");
        }
        let folder = middle(&mut host, AccessRole::TreeItem, "Drafts");
        button(&mut host, folder, true, PLAIN);
        button(&mut host, folder, false, PLAIN);
        press(&mut host, "To grace@example.com");
        press(&mut host, "Send");
        check("sent");
    }
}
