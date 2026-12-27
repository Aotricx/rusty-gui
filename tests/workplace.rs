//! The example app: what a person does in it, and every screen in both themes and both sizes.
#[path = "../examples/workplace/app.rs"]
mod app;
use app::{App, data::Data, open, parts::Root, settle};
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[path = "workplace/accounts.rs"]
mod accounts;
#[path = "workplace/advanced.rs"]
mod advanced;
#[path = "workplace/assistant.rs"]
mod assistant;
#[path = "workplace/autopilot.rs"]
mod autopilot;
#[path = "workplace/background.rs"]
mod background;
#[path = "workplace/calendar.rs"]
mod calendar;
#[path = "workplace/chat.rs"]
mod chat;
#[path = "workplace/conflict.rs"]
mod conflict;
#[path = "workplace/console.rs"]
mod console;
#[path = "workplace/day.rs"]
mod day;
#[path = "workplace/drafts.rs"]
mod drafts;
#[path = "workplace/extension_log.rs"]
mod extension_log;
#[path = "workplace/extension_panel.rs"]
mod extension_panel;
#[path = "workplace/extension_settings.rs"]
mod extension_settings;
#[path = "workplace/extension_storage.rs"]
mod extension_storage;
#[path = "workplace/extensions.rs"]
mod extensions;
#[path = "workplace/files.rs"]
mod files;
#[path = "workplace/help.rs"]
mod help;
#[path = "workplace/history.rs"]
mod history;
#[path = "workplace/home.rs"]
mod home;
#[path = "workplace/links.rs"]
mod links;
#[path = "workplace/mail.rs"]
mod mail;
#[path = "workplace/me.rs"]
mod me;
#[path = "workplace/members.rs"]
mod members;
#[path = "workplace/models.rs"]
mod models;
#[path = "workplace/monitoring.rs"]
mod monitoring;
#[path = "workplace/navigation.rs"]
mod navigation;
#[path = "workplace/notes.rs"]
mod notes;
#[path = "workplace/notices.rs"]
mod notices;
#[path = "workplace/preview.rs"]
mod preview;
#[path = "workplace/profiles.rs"]
mod profiles;
#[path = "workplace/provider_setup.rs"]
mod provider_setup;
#[path = "workplace/providers.rs"]
mod providers;
#[path = "workplace/search.rs"]
mod search;
#[path = "workplace/sessions.rs"]
mod sessions;
#[path = "workplace/settings.rs"]
mod settings;
#[path = "workplace/shared.rs"]
mod shared;
#[path = "workplace/sharing.rs"]
mod sharing;
#[path = "workplace/spelling.rs"]
mod spelling;
#[path = "workplace/starting.rs"]
mod starting;
#[path = "workplace/storage.rs"]
mod storage;
#[path = "workplace/support.rs"]
mod support;
#[path = "workplace/tool_access.rs"]
mod tool_access;
#[path = "workplace/transcript.rs"]
mod transcript;
#[path = "workplace/transfer.rs"]
mod transfer;
#[path = "workplace/trash.rs"]
mod trash;
#[path = "workplace/updates.rs"]
mod updates;
#[path = "workplace/usage.rs"]
mod usage;
#[path = "workplace/workspace.rs"]
mod workspace;

fn start(screen: &str, theme: Theme, compact: bool) -> (HeadlessHost<Root>, app::data::Store) {
    let App {
        mut root,
        store,
        busy,
        ..
    } = open(screen);
    root.set_theme(theme.clone());
    let (w, h) = if compact { (390, 844) } else { (1320, 860) };
    let mut host = HeadlessHost::new(root, theme, w, h, 2., compact).with_padding(Insets::ZERO);
    settle(&mut host);
    app::wait(&mut host, &busy);
    app::arrive(&mut host, screen);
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
fn home_joins_the_next_event_and_connects_again() {
    for compact in [false, true] {
        let (mut host, store) = start("home", Theme::default_light(), compact);
        assert!(there(&mut host, "In 36 minutes: Lighting review"));
        press(&mut host, "Join");
        assert!(there(&mut host, "Joining “Lighting review”"));
        store.borrow_mut().set_online(false);
        settle(&mut host);
        assert!(!there(&mut host, "Join"));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Reconnect");
        assert!(store.borrow().online && there(&mut host, "Join"));
    }
}
