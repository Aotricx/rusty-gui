use super::*;

#[test]
fn search_opens_a_recent_chat_on_a_phone() {
    let (mut host, store) = start("home", Theme::default_light(), true);
    press(&mut host, "Search");
    assert!(there(&mut host, "Recent chats"));
    host.press_key(Key::ArrowDown);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Message composer"));
    assert_eq!(store.borrow().chat("grace").unwrap().unread, 0);
}

#[test]
fn search_finds_mail_by_its_contents_and_opens_it_with_enter() {
    let (mut host, store) = wide("home");
    press(&mut host, "Search");
    host.type_text("signed agreement");
    settle(&mut host);
    assert!(there(&mut host, "The bell is ready"));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(!store.borrow().mail(3).unwrap().unread);
    assert!(there(&mut host, "Reply"));
}

#[test]
fn search_can_run_a_command_from_another_screen() {
    let (mut host, _) = wide("chat");
    host.dispatch(&Event::KeyDown {
        key: Key::Character('k'),
        modifiers: Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            meta: cfg!(target_os = "macos"),
            ..Default::default()
        },
        keypad: false,
    });
    settle(&mut host);
    host.type_text("write a mail");
    settle(&mut host);
    press(&mut host, "Write a mail");
    assert!(there(&mut host, "Subject"));
}

#[test]
fn escape_clears_an_empty_search_then_returns_to_the_page() {
    let (mut host, _) = wide("home");
    press(&mut host, "Search");
    host.type_text("missing document");
    settle(&mut host);
    assert!(there(&mut host, "No results"));
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(there(&mut host, "Recent chats"));
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(!host.widget.is_dialog_open());
}

#[test]
fn notifications_can_be_read_together_and_restored() {
    let (mut host, store) = wide("home");
    press(&mut host, "Notification inbox");
    let unread = |d: &Data| (d.unread_chats(), d.unread_in("inbox"));
    let before = unread(&store.borrow());
    press(&mut host, "Mark all as read");
    assert!(there(&mut host, "All caught up"));
    assert_eq!(unread(&store.borrow()), (0, 0));
    press(&mut host, "Undo");
    assert_eq!(unread(&store.borrow()), before);
}

#[test]
fn muting_a_notification_keeps_the_messages_unread() {
    let (mut host, store) = wide("notifications");
    let (id, before) = {
        let data = store.borrow();
        let chats = data.chats_in_order();
        let first = chats.iter().find(|c| c.unread > 0 && !c.muted).unwrap();
        (first.id, first.unread)
    };
    press(&mut host, "Mute chat");
    assert!(store.borrow().chat(id).unwrap().muted);
    assert_eq!(store.borrow().chat(id).unwrap().unread, before);
    host.press_key(Key::function(8));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(!store.borrow().chat(id).unwrap().muted);
}

#[test]
fn archiving_from_notifications_can_be_undone() {
    let (mut host, store) = wide("notifications");
    press(&mut host, "Archive");
    assert_eq!(store.borrow().mail(1).unwrap().folder, "archive");
    press(&mut host, "Undo");
    assert_eq!(store.borrow().mail(1).unwrap().folder, "inbox");
}

#[test]
fn reading_from_the_phone_menu_leaves_other_chats_alone() {
    let (mut host, store) = start("home", Theme::default_light(), true);
    host.width = 360;
    press(&mut host, "More");
    press(&mut host, "Notifications");
    let before = store.borrow().unread_chats();
    press(&mut host, "More actions");
    press(&mut host, "Mark as read");
    assert!(store.borrow().unread_chats() < before);
    assert_eq!(store.borrow().chat("workshop").unwrap().unread, 1);
    assert!(host.audit().is_empty());
}

#[test]
fn search_reaches_the_last_result_with_the_keyboard_on_a_short_phone() {
    let (mut host, store) = start("home", Theme::default_dark(), true);
    host.width = 360;
    host.height = 420;
    store.borrow_mut().set_online(false);
    press(&mut host, "Search");
    host.type_text("lamps");
    host.press_key(Key::ArrowUp);
    settle(&mut host);
    let last = store.borrow().search("lamps").pop().unwrap();
    assert!(there(&mut host, &last.title));
    let found = host.audit();
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn opening_a_notification_reads_its_mail() {
    let (mut host, store) = wide("notifications");
    press(&mut host, "The bell is ready");
    assert!(there(&mut host, "Reply"));
    assert!(!store.borrow().mail(3).unwrap().unread);
}

#[test]
fn a_muted_chat_can_be_unmuted_below_a_long_inbox() {
    let (mut host, store) = start("notifications", Theme::default_dark(), true);
    host.width = 360;
    {
        let mut data = store.borrow_mut();
        for mail in &mut data.mails {
            if mail.folder == "inbox" {
                mail.unread = true;
            }
        }
        data.read_chat("workshop");
    }
    settle(&mut host);
    host.dispatch(&Event::Scroll {
        pos: host.viewport().center(),
        delta_x: 0.,
        delta_y: 5000.,
        modifiers: Modifiers::default(),
    });
    settle(&mut host);
    press(&mut host, "Unmute chat");
    assert!(!store.borrow().chat("workshop").unwrap().muted);
    let found = host.audit();
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn enter_while_composing_does_not_open_a_result() {
    let (mut host, _) = wide("home");
    press(&mut host, "Search");
    host.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "lamp".into(),
        selection: None,
        replacement: None,
    }));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(host.widget.is_dialog_open());
}

#[test]
fn search_moves_one_row_after_tab() {
    let (mut host, store) = wide("home");
    press(&mut host, "Search");
    host.press_key(Key::Tab);
    host.press_key(Key::ArrowDown);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(store.borrow().chat("grace").unwrap().unread, 0);
}

#[test]
fn hiding_previews_keeps_the_notification_inbox_private() {
    let (mut host, store) = wide("settings-alerts");
    press(&mut host, "Show previews");
    assert!(!store.borrow().settings.previews);
    press(&mut host, "Notification inbox");
    assert!(there(&mut host, "Grace Hopper"));
    assert!(!there(&mut host, "Lunch at half past twelve?"));
    assert!(!there(&mut host, "The bell is ready"));
    assert!(!there(&mut host, "Accept the offer?"));
    press(&mut host, "Harbour office");
    assert!(!store.borrow().mail(3).unwrap().unread);
}
