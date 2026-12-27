//! The example app: what a person does in it, and every screen in both themes and both sizes.
#[path = "../examples/workplace/app.rs"]
mod app;
use app::{App, data::Data, open, parts::Root, settle};
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[path = "workplace/assistant.rs"]
mod assistant;
#[path = "workplace/calendar.rs"]
mod calendar;
#[path = "workplace/extensions.rs"]
mod extensions;
#[path = "workplace/notes.rs"]
mod notes;
#[path = "workplace/settings.rs"]
mod settings;

fn start(screen: &str, theme: Theme, compact: bool) -> (HeadlessHost<Root>, app::data::Store) {
    let App {
        mut root, store, ..
    } = open(screen);
    root.set_theme(theme.clone());
    let (w, h) = if compact { (390, 844) } else { (1320, 860) };
    let mut host = HeadlessHost::new(root, theme, w, h, 2., compact).with_padding(Insets::ZERO);
    settle(&mut host);
    (host, store)
}
fn wide(screen: &str) -> (HeadlessHost<Root>, app::data::Store) {
    start(screen, Theme::default_dark(), false)
}
/// Whether something with this name can be seen.
fn there(host: &mut HeadlessHost<Root>, name: &str) -> bool {
    host.accessibility_tree().find_by_name(name).is_some()
}
fn press(host: &mut HeadlessHost<Root>, name: &str) {
    let done = host.click_on(name);
    assert!(done.is_ok(), "no {name}: {done:?}");
    settle(host);
}
fn mails_in(data: &Data, folder: &str) -> usize {
    data.mails.iter().filter(|m| m.folder == folder).count()
}

#[test]
fn every_screen_is_clean_in_both_themes_and_sizes() {
    for (screen, _) in app::SCREENS {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let (mut host, _) = start(screen, theme.clone(), compact);
                let found = host.audit();
                assert!(found.is_empty(), "{screen}, compact {compact}: {found:#?}");
            }
        }
    }
}

#[test]
fn a_message_that_is_sent_stands_in_the_chat() {
    let (mut host, store) = wide("chat");
    let before = store.borrow().chat("exhibition").map(|c| c.said.len());
    press(&mut host, "Message");
    host.type_text("The bell is here");
    host.press_key(Key::Enter);
    settle(&mut host);
    let data = store.borrow();
    let chat = data.chat("exhibition").unwrap();
    assert_eq!(Some(chat.said.len()), before.map(|n| n + 1));
    assert_eq!(chat.last().unwrap().text, "The bell is here");
}

#[test]
fn a_mail_is_written_sent_and_taken_back() {
    let (mut host, store) = wide("mail");
    let sent = mails_in(&store.borrow(), "sent");
    press(&mut host, "Write a mail");
    press(&mut host, "To");
    host.type_text("grace@example.com");
    host.press_key(Key::Enter);
    press(&mut host, "Subject");
    host.type_text("Tomorrow");
    press(&mut host, "Send");
    assert_eq!(mails_in(&store.borrow(), "sent"), sent + 1);
    press(&mut host, "Undo");
    assert_eq!(mails_in(&store.borrow(), "sent"), sent);
}

#[test]
fn a_mail_that_is_deleted_comes_back() {
    let (mut host, store) = wide("message");
    let tree = host.accessibility_tree();
    let row = tree
        .iter()
        .find(|n| n.label.starts_with("Radia Perlman") && n.states.selected == Some(true));
    assert!(row.is_some(), "the list shows which conversation is open");
    let gone = mails_in(&store.borrow(), "trash");
    press(&mut host, "Delete");
    assert!(mails_in(&store.borrow(), "trash") > gone);
    press(&mut host, "Undo");
    assert_eq!(mails_in(&store.borrow(), "trash"), gone);
}

#[test]
fn the_search_above_the_mails_leaves_what_fits() {
    let (mut host, _) = wide("mail");
    assert!(there(&mut host, "Harbour office"));
    press(&mut host, "Search in this folder");
    host.type_text("lamps");
    settle(&mut host);
    assert!(there(&mut host, "Radia Perlman"));
    assert!(!there(&mut host, "Harbour office"));
}

#[test]
fn a_phone_goes_from_the_bar_into_a_chat_and_back() {
    let (mut host, _) = start("home", Theme::default_light(), true);
    press(&mut host, "Chat");
    assert!(there(&mut host, "Workshop"));
    press(&mut host, "Workshop");
    assert!(there(&mut host, "Message composer"));
    assert!(
        !there(&mut host, "More"),
        "the bar leaves the room to the text"
    );
    press(&mut host, "Back");
    assert!(there(&mut host, "More"));
}

#[test]
fn a_chat_is_read_when_it_is_seen_and_not_before() {
    for compact in [false, true] {
        let (mut host, store) = start("home", Theme::default_dark(), compact);
        let unread = |store: &app::data::Store| {
            let data = store.borrow();
            data.chat("exhibition").map(|c| c.unread)
        };
        assert_eq!(unread(&store), Some(3));
        press(&mut host, "Chat");
        let left = if compact { 3 } else { 0 };
        assert_eq!(unread(&store), Some(left), "compact {compact}");
    }
}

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
    press(&mut host, "Notifications");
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
