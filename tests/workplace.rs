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
fn files_open_folders_and_a_picture_then_go_back_with_a_gesture() {
    let (mut host, _) = start("files", Theme::default_light(), true);
    press(&mut host, "Exhibition");
    press(&mut host, "Rooms");
    press(&mut host, "Grid view");
    press(&mut host, "Room 3.png");
    assert!(!there(&mut host, "Room 7.png"));
    for expected in ["Room 7.png", "Lighting plan.pdf", "Prices.csv"] {
        let tree = host.accessibility_tree();
        let back = tree
            .iter()
            .find(|n| n.actions.contains(&rusty_gui::AccessActionKind::Back))
            .unwrap();
        host.perform_accessibility_action(
            back.id,
            &rusty_gui::AccessAction::Back(rusty_gui::BackPhase::Done),
        );
        settle(&mut host);
        assert!(there(&mut host, expected), "{expected}");
        assert!(host.audit().is_empty(), "{:#?}", host.audit());
    }
}

#[test]
fn files_create_a_folder_and_correct_a_name_conflict_in_place() {
    let (mut host, store) = wide("files");
    press(&mut host, "New folder");
    host.type_text("Press");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(
        store
            .borrow()
            .files
            .iter()
            .filter(|e| e.name == "Press")
            .count(),
        1
    );
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("already something called Press"))
    );
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "New folder");
    press(&mut host, "Rename");
    host.type_text("Books");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Books"));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Empty folder"));
}

#[test]
fn files_delete_a_selection_and_restore_the_whole_folder_with_undo() {
    let (mut host, store) = start("files", Theme::default_dark(), true);
    press(&mut host, "Select");
    press(&mut host, "Exhibition");
    press(&mut host, "Prices.csv");
    press(&mut host, "Delete");
    for id in [401, 404, 421] {
        assert!(store.borrow().file(id).is_none());
    }
    press(&mut host, "Undo");
    for id in [401, 404, 421] {
        assert!(store.borrow().file(id).is_some());
    }
}

#[test]
fn files_drag_selected_documents_into_a_folder() {
    let (mut host, store) = wide("files");
    press(&mut host, "House rules.md");
    host.dispatch(&Event::KeyDown {
        key: Key::ArrowDown,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
        keypad: false,
    });
    settle(&mut host);
    assert!(there(&mut host, "2 selected"));
    let tree = host.accessibility_tree();
    let point = |name| tree.find_by_name(name).unwrap().bounds.center();
    let (from, to) = (point("House rules.md"), point("Exhibition"));
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    host.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerMove(to));
    host.dispatch(&Event::PointerUp {
        pos: to,
        button,
        modifiers,
    });
    settle(&mut host);
    for id in [405, 406] {
        assert_eq!(store.borrow().file(id).unwrap().parent, Some(401));
    }
}

#[test]
fn files_pause_an_upload_offline_and_resume_in_its_original_folder() {
    let (mut host, store) = wide("files");
    press(&mut host, "Upload");
    assert!(there(&mut host, "Cancel upload"));
    store.borrow_mut().set_online(false);
    settle(&mut host);
    assert!(there(&mut host, "Offline"));
    host.dispatch(&Event::Tick { dt_ms: 5000. });
    assert!(
        store
            .borrow()
            .files
            .iter()
            .all(|f| f.name != "Visitor guide.md")
    );
    store.borrow_mut().set_online(true);
    settle(&mut host);
    press(&mut host, "Exhibition");
    host.press_key(Key::Enter);
    settle(&mut host);
    host.dispatch(&Event::Tick { dt_ms: 5000. });
    settle(&mut host);
    let data = store.borrow();
    let file = data
        .files
        .iter()
        .find(|f| f.name == "Visitor guide.md")
        .unwrap();
    assert_eq!(file.parent, None);
}

#[test]
fn files_read_a_sheet_and_a_document_from_the_keyboard() {
    let (mut host, _) = wide("files");
    press(&mut host, "Prices.csv");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Row 2, column 1, Track light"));
    press(&mut host, "House rules.md");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.access_role == rusty_gui::AccessRole::Heading(1)
                && n.label == "House rules.md")
    );
}

#[test]
fn files_move_to_a_named_destination_and_keep_both_names() {
    let (mut host, store) = wide("files");
    let mut entry = store.borrow().file(406).unwrap().clone();
    entry.id = 902;
    entry.parent = Some(401);
    store.borrow_mut().files.push(entry);
    store.borrow_mut().changed();
    settle(&mut host);
    press(&mut host, "House rules.md");
    press(&mut host, "Move");
    press(&mut host, "Files / Exhibition");
    assert!(there(&mut host, "Keep both"));
    press(&mut host, "Keep both");
    {
        let data = store.borrow();
        let moved = data.file(406).unwrap();
        assert_eq!(moved.parent, Some(401));
        assert_eq!(moved.name, "House rules (2).md");
        assert_eq!(data.file(902).unwrap().name, "House rules.md");
    }
    press(&mut host, "Undo");
    assert_eq!(store.borrow().file(406).unwrap().name, "House rules.md");
    assert_eq!(store.borrow().file(406).unwrap().parent, None);
}

#[test]
fn files_reach_the_last_row_and_cancel_a_transfer_at_phone_width() {
    let (mut host, store) = start("files", Theme::default_light(), true);
    host.width = 360;
    for _ in 0..80 {
        store.borrow_mut().new_folder(None);
    }
    settle(&mut host);
    press(&mut host, "Upload");
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    press(&mut host, "Cancel upload");
    host.dispatch(&Event::Tick { dt_ms: 5000. });
    assert!(
        store
            .borrow()
            .files
            .iter()
            .all(|f| f.name != "Visitor guide.md")
    );
    press(&mut host, "Select");
    press(&mut host, "Exhibition");
    host.press_key(Key::End);
    settle(&mut host);
    assert!(there(&mut host, "Prices.csv"));
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
}

#[test]
fn files_search_a_pdf_and_save_a_mark_across_visits() {
    let app = open("pdf");
    let mut host = HeadlessHost::new(app.root, Theme::default_dark(), 1320, 860, 2., false)
        .with_padding(Insets::ZERO);
    settle(&mut host);
    app::wait(&mut host, &app.busy);
    press(&mut host, "Search");
    press(&mut host, "Search in the document");
    host.type_text("the sea fills");
    settle(&mut host);
    app::wait(&mut host, &app.busy);
    assert!(there(&mut host, "1 of 1"));
    press(&mut host, "Close the search");
    press(&mut host, "Mark");
    host.type_text("Check the tide table");
    press(&mut host, "Save");
    press(&mut host, "Close preview");
    press(&mut host, "Lagoon guide.pdf");
    host.press_key(Key::Enter);
    settle(&mut host);
    app::wait(&mut host, &app.busy);
    press(&mut host, "Page number");
    host.press_key(Key::Home);
    host.press_key(Key::Delete);
    host.type_text("3");
    host.press_key(Key::Enter);
    settle(&mut host);
    app::wait(&mut host, &app.busy);
    let tree = host.accessibility_tree();
    let note = tree
        .iter()
        .find(|n| n.label.starts_with("Check the tide table"))
        .unwrap();
    press(&mut host, &note.label);
    assert!(there(&mut host, "Mark on page 3"));
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
}

#[test]
fn files_jump_to_an_ancestor_from_the_path() {
    let (mut host, _) = start("files", Theme::default_dark(), true);
    host.width = 360;
    settle(&mut host);
    press(&mut host, "Exhibition");
    press(&mut host, "Rooms");
    press(&mut host, "Path");
    assert!(there(&mut host, "Exhibition"));
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Prices.csv"));
}

#[test]
fn files_rename_from_the_keyboard_preserves_the_extension() {
    let (mut host, store) = wide("files");
    press(&mut host, "House rules.md");
    host.press_key(Key::function(2));
    host.type_text("Gallery rules");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(store.borrow().file(406).unwrap().name, "Gallery rules.md");
}

#[test]
fn files_cancel_a_duplicate_upload_without_overwriting_the_first() {
    let (mut host, store) = start("files", Theme::default_light(), true);
    host.width = 360;
    settle(&mut host);
    let upload = |host: &mut HeadlessHost<Root>| {
        press(host, "Upload");
        host.dispatch(&Event::Tick { dt_ms: 5000. });
        settle(host);
    };
    upload(&mut host);
    let first = store
        .borrow()
        .files
        .iter()
        .find(|f| f.name == "Visitor guide.md")
        .unwrap()
        .id;
    press(&mut host, "Close message");
    upload(&mut host);
    assert!(there(&mut host, "Keep both"));
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    press(&mut host, "Cancel");
    let data = store.borrow();
    assert_eq!(data.file(first).unwrap().name, "Visitor guide.md");
    assert_eq!(
        data.files
            .iter()
            .filter(|f| f.name.starts_with("Visitor guide"))
            .count(),
        1
    );
}
