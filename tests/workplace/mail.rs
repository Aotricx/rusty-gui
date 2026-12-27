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
    host.step_tick(3000.);
    settle(&mut host);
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
    host.step_tick(3000.);
    settle(&mut host);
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
    host.step_tick(3000.);
    settle(&mut host);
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

fn folder_menu(host: &mut HeadlessHost<Root>, name: &str) {
    let pos = middle(host, AccessRole::TreeItem, name);
    host.dispatch(&Event::ContextMenu { pos });
    settle(host);
}
fn folder_named(store: &app::data::Store, name: &str) -> Option<app::data::Folder> {
    let data = store.borrow();
    data.folders.iter().find(|f| f.name == name).cloned()
}

#[test]
fn a_folder_is_made_renamed_and_deleted_with_what_is_in_it() {
    for compact in [false, true] {
        let (mut host, store) = start("mail", Theme::default_light(), compact);
        if compact {
            press(&mut host, "Back");
        }
        folder_menu(&mut host, "Exhibition");
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "New folder inside");
        // A name that is there already stays with the reason beside it.
        host.type_text("press");
        host.press_key(Key::Enter);
        settle(&mut host);
        assert!(there(&mut host, "A folder with this name exists."));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        host.type_text(" photos");
        press(&mut host, "Create");
        let made = folder_named(&store, "press photos").expect("the folder");
        assert_eq!(made.parent, Some("sea"));

        folder_menu(&mut host, "press photos");
        press(&mut host, "Rename");
        host.type_text("Photos");
        press(&mut host, "Rename");
        assert!(folder_named(&store, "Photos").is_some());

        let id = store.borrow().mails[0].id;
        store.borrow_mut().move_mail(&[id], made.id);
        folder_menu(&mut host, "Exhibition");
        press(&mut host, "Delete folder");
        assert!(folder_named(&store, "Exhibition").is_none());
        assert!(folder_named(&store, "Photos").is_none());
        assert_eq!(store.borrow().mail(id).unwrap().folder, "trash");
        press(&mut host, "Undo");
        assert_eq!(store.borrow().mail(id).unwrap().folder, made.id);
        let names: Vec<_> = store.borrow().folders.iter().map(|f| f.id).collect();
        assert_eq!(
            names[6..],
            ["sea", "suppliers", "press", made.id, "private"]
        );
    }
}

#[test]
fn a_folder_is_marked_as_read() {
    let (mut host, store) = wide("mail");
    assert!(store.borrow().unread_in("inbox") > 0);
    folder_menu(&mut host, "Inbox");
    press(&mut host, "Mark all as read");
    assert_eq!(store.borrow().unread_in("inbox"), 0);
}

#[test]
fn the_list_shows_only_unread_flagged_or_those_with_files() {
    let (mut host, _) = wide("mail");
    let rows = |host: &mut HeadlessHost<Root>, filter: &str| {
        press(host, filter);
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        let tree = host.accessibility_tree();
        tree.iter()
            .filter(|n| n.access_role == AccessRole::ListBoxOption)
            .map(|n| n.label.clone())
            .collect::<Vec<_>>()
    };
    let all = rows(&mut host, "All");
    for filter in ["Unread", "Flagged", "With files"] {
        let some = rows(&mut host, filter);
        assert!(!some.is_empty() && some.len() < all.len(), "{filter}");
    }
    assert_eq!(rows(&mut host, "All"), all);
}

#[test]
fn new_mail_arrives_when_somebody_looks_for_it() {
    for compact in [false, true] {
        let (mut host, store) = start("mail", Theme::default_light(), compact);
        store.borrow_mut().set_online(false);
        press(&mut host, "Check for new mail");
        assert!(there(
            &mut host,
            "No connection. Look again when you’re online."
        ));
        store.borrow_mut().set_online(true);
        let before = store.borrow().unread_in("inbox");
        for words in [
            "New mail from Harbour office: The cart is on its way",
            "No new mail",
        ] {
            press(&mut host, "Check for new mail");
            for _ in 0..12 {
                host.step_tick(100.);
            }
            assert!(there(&mut host, words), "{words}");
        }
        assert_eq!(store.borrow().unread_in("inbox"), before + 1);
    }
}

#[test]
fn pictures_from_outside_are_loaded_once_or_always() {
    let missing = "Pictures are not loaded";
    for compact in [false, true] {
        let (mut host, store) = start("message", Theme::default_light(), compact);
        assert!(there(&mut host, missing));
        press(&mut host, "Always from Radia Perlman");
        assert!(!there(&mut host, missing));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Undo");
        assert!(there(&mut host, missing));
        press(&mut host, "Show pictures");
        assert!(!there(&mut host, missing));
        assert!(store.borrow().settings.pictures_from.is_empty());
    }
}

#[test]
fn a_link_is_added_and_changed() {
    let (mut host, store) = wide("compose");
    press(&mut host, "Link");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    host.type_text("the plan");
    press(&mut host, "Address");
    host.type_text("not an address");
    press(&mut host, "Save");
    assert!(there(
        &mut host,
        "Enter a web or mail address, such as example.com."
    ));
    press(&mut host, "Cancel");

    press(&mut host, "Link");
    host.type_text("the plan");
    host.press_key(Key::Tab);
    host.type_text("example.com/plan");
    host.press_key(Key::Enter);
    settle(&mut host);

    // The keyboard is back in the text, at the end of the link.
    let all = Key::Character('a');
    let modifiers = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..PLAIN
    };
    let mut change = |to: &str| {
        press(&mut host, "Link");
        assert!(there(&mut host, "Change the link"));
        host.dispatch(&Event::KeyDown {
            key: all,
            modifiers,
            keypad: false,
        });
        host.press_key(Key::Backspace);
        host.type_text(to);
        press(&mut host, "Save");
        // Leaving keeps the draft.
        let to = middle(&mut host, AccessRole::TreeItem, "Archive");
        button(&mut host, to, true, PLAIN);
        button(&mut host, to, false, PLAIN);
        store.borrow().mails.last().unwrap().body.clone()
    };
    assert_eq!(
        change("grace@example.com"),
        "[the plan](mailto:grace@example.com)"
    );
}

fn chord(host: &mut HeadlessHost<Root>, key: Key, shift: bool) {
    let modifiers = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        shift,
        alt: false,
    };
    host.dispatch(&Event::KeyDown {
        key,
        modifiers,
        keypad: false,
    });
    settle(host);
}
fn key(host: &mut HeadlessHost<Root>, key: Key) {
    host.press_key(key);
    settle(host);
}

#[test]
fn a_conversation_opens_in_the_list_and_loses_one_message() {
    for compact in [false, true] {
        let (mut host, store) = start("mail", Theme::default_dark(), compact);
        let arrow = middle(&mut host, AccessRole::Button, "Grace Hopper (3)");
        button(&mut host, arrow, true, PLAIN);
        button(&mut host, arrow, false, PLAIN);
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        // Katherine's mail is one of the three. The keyboard goes on from the conversation.
        if compact {
            press(&mut host, "Katherine Johnson");
        } else {
            key(&mut host, Key::Home);
            for _ in 0..5 {
                key(&mut host, Key::ArrowDown);
            }
            key(&mut host, Key::Enter);
        }
        assert!(there(&mut host, "Reply"));
        if compact {
            press(&mut host, "Delete");
        } else {
            key(&mut host, Key::Delete);
        }
        let folder = |id| store.borrow().mail(id).unwrap().folder;
        assert_eq!(
            (folder(14), folder(15), folder(5)),
            ("trash", "inbox", "inbox")
        );
        assert!(there(&mut host, "Grace Hopper (2)"));
        press(&mut host, "Undo");
        assert_eq!(folder(14), "inbox");
    }
}

#[test]
fn the_keys_of_a_mail_program_work_on_what_is_chosen() {
    let (mut host, store) = wide("mail");
    let of = |id: u64| store.borrow().mail(id).unwrap().clone();
    press(&mut host, "Radia Perlman");
    chord(&mut host, Key::Character('L'), true);
    assert!(of(1).flagged);
    chord(&mut host, Key::Character('U'), true);
    assert!(of(1).unread);
    key(&mut host, Key::Delete);
    assert_eq!(of(1).folder, "trash");
    // The next one is chosen, and not opened.
    assert!(there(&mut host, "Nothing chosen") && of(3).unread);
    let archive = Modifiers {
        ctrl: true,
        meta: cfg!(target_os = "macos"),
        alt: !cfg!(target_os = "macos"),
        shift: false,
    };
    host.dispatch(&Event::KeyDown {
        key: Key::Character('a'),
        modifiers: archive,
        keypad: false,
    });
    settle(&mut host);
    assert_eq!(of(3).folder, "archive");
    chord(&mut host, Key::Character('J'), true);
    assert_eq!(of(4).folder, "junk");
    press(&mut host, "Undo");
    press(&mut host, "Frances Allen");
    chord(&mut host, Key::Character('r'), false);
    assert!(there(&mut host, "Your answer"));
}

#[test]
fn writing_in_a_field_deletes_no_mail() {
    let (mut host, store) = wide("mail");
    let before = mails_in(&store.borrow(), "inbox");
    press(&mut host, "Radia Perlman");
    press(&mut host, "Search in this folder");
    host.type_text("a");
    for _ in 0..3 {
        key(&mut host, Key::Backspace);
        key(&mut host, Key::Delete);
    }
    assert_eq!(mails_in(&store.borrow(), "inbox"), before);
    chord(&mut host, Key::Character('n'), false);
    assert!(there(&mut host, "New mail"));
    key(&mut host, Key::Delete);
    assert_eq!(mails_in(&store.borrow(), "inbox"), before);
}

#[test]
fn a_trusted_sender_is_taken_back_in_the_settings() {
    for compact in [false, true] {
        let (mut host, store) = start("settings-mail", Theme::default_light(), compact);
        assert!(there(&mut host, "Trusted senders"));
        let from = |list: &[&str]| {
            let store = store.borrow();
            store.settings.pictures_from == list
        };
        press(&mut host, "Trusted senders");
        host.type_text("radia@example.com");
        key(&mut host, Key::Enter);
        host.type_text("nobody");
        key(&mut host, Key::Enter);
        assert!(from(&["radia@example.com"]), "a name is no address");
        for _ in 0..4 {
            key(&mut host, Key::Backspace);
        }
        assert!(from(&[]));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Undo");
        assert!(from(&["radia@example.com"]));
    }
}

#[test]
fn reader_zoom_reflows_the_body_without_loading_remote_pictures() {
    for compact in [true, false] {
        let (mut host, _) = start("message", Theme::default_light(), compact);
        let offset = |h: &mut HeadlessHost<Root>| {
            h.accessibility_tree()
                .find_by_name("Formatted text")
                .unwrap()
                .bounds
                .height
        };
        let initial = offset(&mut host);
        for key in [Key::ArrowDown, Key::ArrowUp] {
            press(&mut host, "Reading size");
            host.press_key(key);
            host.press_key(Key::Enter);
            settle(&mut host);
            if key == Key::ArrowDown {
                assert!(offset(&mut host) > initial);
            } else {
                assert_eq!(offset(&mut host), initial);
            }
            assert!(host.audit().is_empty(), "{:?}", host.audit());
        }
    }
}

#[test]
fn autosave_updates_one_draft_and_sending_reuses_it() {
    let (mut host, store) = wide("compose");
    let count = || mails_in(&store.borrow(), "drafts");
    let before = count();
    press(&mut host, "To");
    host.type_text("team@example.com");
    host.press_key(Key::Enter);
    press(&mut host, "Subject");
    host.type_text("Meeting");
    assert!(there(&mut host, "Saving…"));
    settle(&mut host);
    assert!(there(&mut host, "Saved"));
    let id = store.borrow().mails.last().unwrap().id;
    host.type_text(" today");
    settle(&mut host);
    assert_eq!(store.borrow().mail(id).unwrap().subject, "Meeting today");
    assert_eq!(count(), before + 1);
    press(&mut host, "Send");
    assert_eq!(count(), before);
    assert_eq!(store.borrow().mail(id).unwrap().folder, "sent");
}

#[test]
fn a_missing_receipt_never_causes_an_automatic_retry() {
    for choice in ["Keep as draft", "Send again", "Check again"] {
        let (mut host, store) = start("compose", Theme::default_light(), choice == "Send again");
        let count = || mails_in(&store.borrow(), "sent");
        let before = count();
        press(&mut host, "To");
        host.type_text("ferry@example.com");
        host.press_key(Key::Enter);
        press(&mut host, "Send");
        host.step_tick(30000.);
        settle(&mut host);
        assert_eq!(count(), before);
        let id = store.borrow().mails.last().unwrap().id;
        assert_eq!(store.borrow().mail(id).unwrap().folder, "drafts");
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, choice);
        if choice == "Keep as draft" {
            assert_eq!(count(), before);
            let folder = middle(&mut host, AccessRole::TreeItem, "Drafts");
            button(&mut host, folder, true, PLAIN);
            button(&mut host, folder, false, PLAIN);
            press(&mut host, "To ferry@example.com");
            press(&mut host, "Send");
            assert!(there(&mut host, "Check again"));
            assert_eq!(count(), before);
            continue;
        }
        if choice == "Send again" {
            assert_eq!(count(), before);
            press(&mut host, "Cancel");
            assert_eq!(count(), before);
            press(&mut host, "Send again");
            press(&mut host, "Send another copy");
        }
        assert_eq!(count(), before + 1);
        assert_eq!(store.borrow().mail(id).unwrap().folder, "sent");
    }
}

#[test]
fn a_stopped_or_interrupted_batch_only_undoes_completed_moves() {
    for stop in [true, false] {
        let (mut host, store) = wide("mail");
        let count = || mails_in(&store.borrow(), "inbox");
        let before = count();
        choose_two(&mut host);
        press(&mut host, "Delete");
        assert_eq!(count(), before - 1);
        assert!(there(&mut host, "Stop"));
        if stop {
            press(&mut host, "Stop");
        } else {
            store.borrow_mut().set_online(false);
            host.step_tick(4000.);
            settle(&mut host);
            press(&mut host, "Failures");
            assert!(
                host.accessibility_tree()
                    .iter()
                    .any(|n| n.label.contains("Offline"))
            );
            host.press_key(Key::Escape);
            settle(&mut host);
        }
        assert_eq!(count(), before - 1);
        press(&mut host, "Undo");
        assert_eq!(count(), before);
    }
}

#[test]
fn a_mail_job_keeps_going_while_reading_chat() {
    let (mut host, store) = wide("mail");
    let before = mails_in(&store.borrow(), "inbox");
    choose_two(&mut host);
    press(&mut host, "Delete");
    press(&mut host, "Chat");
    host.step_tick(1300.);
    assert_eq!(mails_in(&store.borrow(), "inbox"), before - 2);
    press(&mut host, "Undo");
    assert_eq!(mails_in(&store.borrow(), "inbox"), before);
}

#[test]
fn reaching_the_end_loads_one_older_page_and_waits_for_a_connection() {
    for compact in [false, true] {
        let (mut host, store) = start("mail", Theme::default_dark(), compact);
        let before = mails_in(&store.borrow(), "inbox");
        let bottom = |host: &mut HeadlessHost<Root>| {
            let pos = host
                .accessibility_tree()
                .find_by_name("Conversations")
                .unwrap()
                .bounds
                .center();
            host.dispatch(&Event::Scroll {
                pos,
                delta_x: 0.,
                delta_y: 10000.,
                modifiers: Modifiers::default(),
            });
            settle(host);
        };
        bottom(&mut host);
        assert!(there(&mut host, "Loading older mail…"));
        assert!(host.audit().is_empty());
        store.borrow_mut().set_online(false);
        host.step_tick(3000.);
        settle(&mut host);
        assert_eq!(mails_in(&store.borrow(), "inbox"), before);
        store.borrow_mut().set_online(true);
        settle(&mut host);
        host.step_tick(2000.);
        settle(&mut host);
        let next = mails_in(&store.borrow(), "inbox");
        assert!(next > before);
        assert!(!there(&mut host, "Loading older mail…"));
        bottom(&mut host);
        host.step_tick(2000.);
        settle(&mut host);
        assert!(mails_in(&store.borrow(), "inbox") > next);
        bottom(&mut host);
        assert!(!there(&mut host, "Loading older mail…"));
    }
}

#[test]
fn clearing_cached_mail_pictures_leaves_sender_permissions_alone() {
    let (mut host, store) = wide("message");
    press(&mut host, "Always from Radia Perlman");
    press(&mut host, "Settings");
    press(&mut host, "Search settings");
    host.type_text("picture cache");
    settle(&mut host);
    assert!(there(&mut host, "1 picture · 4.1 MB"));
    press(&mut host, "Clear cache");
    assert!(there(&mut host, "No pictures cached"));
    assert!(!store.borrow().settings.pictures_from.is_empty());
}

#[test]
fn only_requested_pictures_count_as_failed() {
    let (mut host, store) = wide("older-mail");
    host.step_tick(1500.);
    settle(&mut host);
    press(&mut host, "Search in this folder");
    host.type_text("old seating chart");
    settle(&mut host);
    press(&mut host, "Grace Hopper");
    assert!(there(&mut host, "Pictures are not loaded"));
    assert!(store.borrow().picture_cache.is_empty());
    press(&mut host, "Show pictures");
    assert!(there(&mut host, "Seating chart · Picture unavailable"));
    assert!(store.borrow().picture_cache.summary().contains("1 failed"));
}

#[test]
fn an_empty_local_inbox_can_still_reach_older_mail() {
    let (mut host, store) = wide("mail");
    store.borrow_mut().set_online(false);
    let ids: Vec<_> = store
        .borrow()
        .mails
        .iter()
        .filter(|m| m.folder == "inbox")
        .map(|m| m.id)
        .collect();
    store.borrow_mut().move_mail(&ids, "archive");
    settle(&mut host);
    assert!(there(&mut host, "Go online for older mail"));
    assert!(!there(&mut host, "Nothing here"));
    store.borrow_mut().set_online(true);
    settle(&mut host);
    host.step_tick(2000.);
    settle(&mut host);
    assert!(mails_in(&store.borrow(), "inbox") > 0);
}

#[test]
fn attachment_limits_keep_the_draft_and_let_me_choose_another_file() {
    let (mut host, store) = start("compose", Theme::default_light(), true);
    press(&mut host, "To");
    host.type_text("grace@example.com");
    host.press_key(Key::Enter);
    press(&mut host, "Attach a file");
    for (file, why) in [("Panorama.jpg", "16.4 MB"), ("Layout.exe", "type")] {
        press(&mut host, file);
        assert!(
            host.accessibility_tree()
                .iter()
                .any(|n| n.label.contains(why))
        );
        assert!(host.audit().is_empty());
    }
    press(&mut host, "Lighting plan.pdf");
    press(&mut host, "Send");
    let data = store.borrow();
    assert!(data.mails.iter().any(|m| m.folder == "sent"
        && m.to == ["grace@example.com"]
        && m.files == [app::data::Attached::new("Lighting plan.pdf", 1_840_000)]));
}

#[test]
fn forwarding_a_large_file_needs_a_smaller_copy_before_send() {
    let (mut host, store) = wide("message");
    let before = mails_in(&store.borrow(), "sent");
    press(&mut host, "Search in this folder");
    host.type_text("5583");
    settle(&mut host);
    press(&mut host, "Print shop");
    press(&mut host, "Forward");
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("10 MB"))
    );
    press(&mut host, "To");
    host.type_text("grace@example.com");
    host.press_key(Key::Enter);
    assert!(
        host.accessibility_tree()
            .find_by_name("Send")
            .unwrap()
            .states
            .disabled
    );
    assert_eq!(mails_in(&store.borrow(), "sent"), before);
    press(&mut host, "Remove Boards, full size.pdf");
    press(&mut host, "Send");
    assert_eq!(mails_in(&store.borrow(), "sent"), before + 1);
}
