//! The example app: what a person does in it, and every screen in both themes and both sizes.
#[path = "../examples/workplace/app.rs"]
mod app;
use app::{App, data::Data, open, parts::Root, settle};
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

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
fn note_folders_lead_to_the_list_and_back_on_a_phone() {
    let (mut host, _) = start("notes", Theme::default_light(), true);
    host.width = 360;
    press(&mut host, "Back");
    press(&mut host, "Meetings");
    assert!(!there(&mut host, "Opening checklist"));
    press(&mut host, "Round table, 15 June");
    assert!(there(&mut host, "Delete note"));
    assert!(!there(&mut host, "More"));
    let tree = host.accessibility_tree();
    let page = tree
        .iter()
        .find(|n| n.actions.contains(&rusty_gui::AccessActionKind::Back))
        .unwrap();
    host.perform_accessibility_action(
        page.id,
        &rusty_gui::AccessAction::Back(rusty_gui::BackPhase::Done),
    );
    settle(&mut host);
    assert!(there(&mut host, "New note"));
    assert!(there(&mut host, "More"));
}

#[test]
fn note_typing_offline_survives_leaving_the_folder() {
    let (mut host, store) = wide("notes");
    store.borrow_mut().set_online(false);
    press(&mut host, "Meetings");
    press(&mut host, "New note");
    press(&mut host, "Append paragraph");
    host.type_text("# Harbour walk");
    host.press_key(Key::Enter);
    host.type_text("Bring a map");
    press(&mut host, "Private");
    press(&mut host, "Meetings");
    press(&mut host, "Harbour walk");
    assert!(there(&mut host, "Bring a map"));
    assert!(
        store
            .borrow()
            .notes
            .iter()
            .any(|n| n.folder == "Meetings" && n.title == "Harbour walk")
    );
}

#[test]
fn note_checklist_changes_are_saved_immediately() {
    let (mut host, store) = wide("note");
    press(&mut host, "Collect the bell at gate 4");
    assert!(
        store
            .borrow()
            .note(301)
            .unwrap()
            .source
            .contains("[x] Collect the bell")
    );
}

#[test]
fn note_deletion_and_undo_work_even_for_the_last_note_in_a_folder() {
    let (mut host, store) = wide("notes");
    press(&mut host, "Private");
    press(&mut host, "Books to read");
    press(&mut host, "Delete note");
    assert!(store.borrow().note(305).is_none());
    assert!(there(&mut host, "No notes yet"));
    press(&mut host, "Undo");
    press(&mut host, "Books to read");
    assert!(
        store
            .borrow()
            .note(305)
            .unwrap()
            .source
            .contains("A history of maps")
    );
    assert!(there(&mut host, "Delete note"));
}

#[test]
fn note_search_steps_through_matches_without_changing_the_text() {
    let (mut host, store) = start("note", Theme::default_dark(), true);
    host.width = 360;
    let original = store.borrow().note(301).unwrap().source.clone();
    press(&mut host, "Find in note");
    host.type_text("week");
    assert!(there(&mut host, "1 of 2"));
    press(&mut host, "Next match");
    assert!(there(&mut host, "2 of 2"));
    let tree = host.accessibility_tree();
    let block = tree.find_by_name("Edit block").unwrap();
    let Some(rusty_gui::AccessValue::Text(text)) = &block.value else {
        panic!("missing match")
    };
    assert_eq!(&text[block.text_selection.clone().unwrap()], "week");
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    press(&mut host, "Previous match");
    assert!(there(&mut host, "1 of 2"));
    press(&mut host, "Clear search");
    press(&mut host, "Find in note");
    host.type_text("weeks");
    assert!(there(&mut host, "No matches"));
    assert!(
        host.accessibility_tree()
            .find_by_name("Edit block")
            .and_then(|block| block.text_selection.clone())
            .is_none_or(|range| range.is_empty())
    );
    assert_eq!(store.borrow().note(301).unwrap().source, original);
}

#[test]
fn note_keyboard_can_reach_the_oldest_note_in_a_long_list() {
    let (mut host, store) = wide("notes");
    for i in 0..80 {
        let mut data = store.borrow_mut();
        let id = data.new_note("Meetings");
        data.write_note(id, &format!("# Meeting {i}"));
    }
    settle(&mut host);
    press(&mut host, "Meetings");
    press(&mut host, "Meeting 79");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Round table, 15 June"));
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("Grace collects the bell"))
    );
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
}

#[test]
fn note_links_open_the_destination_and_report_a_deleted_note() {
    let (mut host, _) = start("tides", Theme::default_dark(), true);
    press(&mut host, "opening checklist");
    assert!(there(&mut host, "Collect the bell at gate 4"));
    press(&mut host, "Delete note");
    press(&mut host, "Tides, the text for room 7");
    press(&mut host, "opening checklist");
    assert!(there(&mut host, "This note is no longer available."));
    assert!(there(&mut host, "opening checklist"));
}

#[test]
fn note_picture_follows_its_file_through_delete_and_undo() {
    let App {
        root, store, busy, ..
    } = open("tides");
    let mut host = HeadlessHost::new(root, Theme::default_light(), 360, 844, 2., true)
        .with_padding(Insets::ZERO);
    assert!(busy.get());
    assert!(there(&mut host, "Loading picture…"));
    settle(&mut host);
    assert!(!busy.get());
    assert!(there(&mut host, "Room 7"));
    assert!(there(&mut host, "Open"));
    let token = store.borrow_mut().delete_file(422).unwrap();
    settle(&mut host);
    assert!(there(&mut host, "Picture unavailable"));
    assert!(!there(&mut host, "Open"));
    store.borrow_mut().undo(token);
    settle(&mut host);
    assert!(there(&mut host, "Copy"));
}

#[test]
fn note_add_menu_links_a_new_page_to_an_existing_note() {
    let (mut host, _) = start("notes", Theme::default_light(), true);
    host.width = 360;
    press(&mut host, "New note");
    press(&mut host, "Add");
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    press(&mut host, "Link to Opening checklist");
    press(&mut host, "Opening checklist");
    assert!(there(&mut host, "Collect the bell at gate 4"));
}

#[test]
fn note_add_menu_appends_a_picture_without_replacing_text() {
    let (mut host, store) = wide("note");
    let original = store.borrow().note(301).unwrap().source.clone();
    press(&mut host, "Add");
    press(&mut host, "Picture from Room 7.png");
    assert!(
        store
            .borrow()
            .note(301)
            .unwrap()
            .source
            .starts_with(&original)
    );
    assert!(there(&mut host, "Copy"));
}

#[test]
fn note_keyboard_can_start_an_empty_page() {
    let (mut host, store) = start("notes", Theme::default_dark(), true);
    press(&mut host, "New note");
    press(&mut host, "Find in note");
    for _ in 0..3 {
        host.press_key(Key::Tab);
    }
    host.press_key(Key::Enter);
    host.type_text("At the harbour");
    assert!(
        store
            .borrow()
            .notes
            .iter()
            .any(|n| n.source == "At the harbour")
    );
}

#[test]
fn note_checklist_item_can_be_added_with_the_keyboard() {
    let (mut host, store) = start("notes", Theme::default_dark(), true);
    press(&mut host, "New note");
    press(&mut host, "Add");
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Edit block");
    host.press_key(Key::End);
    host.type_text("Collect the key");
    assert!(
        store
            .borrow()
            .notes
            .iter()
            .any(|n| n.source == "- [ ] Collect the key")
    );
}

#[test]
fn note_picture_opens_in_files() {
    let App { root, place, .. } = open("tides");
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 360, 844, 2., true)
        .with_padding(Insets::ZERO);
    settle(&mut host);
    press(&mut host, "Open");
    assert_eq!(*place.borrow(), "files");
}
