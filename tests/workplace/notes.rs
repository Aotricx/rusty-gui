//! What a person does in the screen "notes".
use super::*;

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
    // With a wide font the message lies over the link.
    press(&mut host, "Close message");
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
    // Add, delete, copy, history, share, then the writing area.
    for _ in 0..6 {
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

#[test]
fn the_search_in_a_note_has_room_beside_large_letters_on_a_phone() {
    let theme = Theme::default_dark().with_text_scale(2.);
    let (mut host, _) = start("note", theme, true);
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn a_slash_in_a_note_offers_blocks_and_links_to_other_notes() {
    for compact in [false, true] {
        let (mut host, store) = start("notes", Theme::default_dark(), compact);
        press(&mut host, "New note");
        press(&mut host, "Append paragraph");
        host.type_text("/");
        settle(&mut host);
        assert!(there(&mut host, "Heading 1") && there(&mut host, "Checklist"));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        host.type_text("che");
        settle(&mut host);
        assert!(!there(&mut host, "Heading 1"));
        host.press_key(Key::Enter);
        host.type_text("Collect the key");
        let written = |store: &app::data::Store, text: &str| {
            store.borrow().notes.iter().any(|n| n.source.contains(text))
        };
        assert!(written(&store, "- [ ] Collect the key"));
        // Enter goes on with the list, a second one leaves it.
        host.press_key(Key::Enter);
        host.press_key(Key::Enter);
        host.type_text("/tides");
        settle(&mut host);
        host.press_key(Key::Enter);
        settle(&mut host);
        assert!(written(&store, "](https://example.com/notes/"));
    }
}

#[test]
fn a_copy_of_a_note_goes_to_files_and_can_be_taken_back() {
    let (mut host, store) = start("notes", Theme::default_light(), false);
    let source = store
        .borrow()
        .note(open_note(&store))
        .unwrap()
        .source
        .clone();
    let copy = |store: &app::data::Store| {
        let data = store.borrow();
        let found = data.files.iter().find(|f| match &f.what {
            app::data::Stored::Words(words) => **words == *source,
            _ => false,
        });
        found.map(|f| f.name.clone())
    };
    press(&mut host, "Save a copy to Files");
    assert!(copy(&store).is_some_and(|name| name.ends_with(".md")));
    press(&mut host, "Undo");
    assert!(copy(&store).is_none());
}

#[test]
fn a_note_the_server_refused_is_sent_again_until_it_has_it() {
    let (mut host, store) = start("note-unsaved", Theme::default_dark(), true);
    let notice = |host: &mut HeadlessHost<Root>| {
        let tree = host.accessibility_tree();
        tree.iter().any(|n| n.label.starts_with("Not saved."))
    };
    assert!(notice(&mut host) && there(&mut host, "Try now"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    // The words are safe meanwhile, and the next try comes by itself.
    let kept = |n: &app::data::Note| n.source.contains("Low water is at six");
    assert!(store.borrow().notes.iter().any(kept));
    for _ in 0..9 {
        settle(&mut host);
    }
    assert!(notice(&mut host), "the second try fails too");
    press(&mut host, "Try now");
    settle(&mut host);
    assert!(!notice(&mut host) && store.borrow().failing_saves == 0);
}

/// The one on the screen: the newest.
fn open_note(store: &app::data::Store) -> u64 {
    let data = store.borrow();
    data.notes
        .iter()
        .max_by_key(|n| (n.changed, n.id))
        .unwrap()
        .id
}
