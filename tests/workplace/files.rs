//! Browsing the team files and reading documents.
use super::*;

#[test]
fn files_open_folders_and_a_picture_then_go_back_with_a_gesture() {
    let (mut host, _) = start("files", Theme::default_light(), true);
    press(&mut host, "Exhibition");
    press(&mut host, "Rooms");
    press(&mut host, "Grid view");
    press(&mut host, "Room 3.png");
    assert!(!there(&mut host, "Room 7.png"));
    assert!(!there(&mut host, "Close preview"));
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
fn notes_in_a_document_are_found_by_word_person_and_page() {
    let (mut host, _) = start("pdf", Theme::default_light(), false);
    let on_the_page = |host: &mut HeadlessHost<Root>, note: &str| {
        let tree = host.accessibility_tree();
        tree.iter().any(|n| n.label.starts_with(note))
    };
    assert!(on_the_page(&mut host, "Field guide"));
    press(&mut host, "Notes in this document");
    // Nobody hides the own notes.
    assert!(!there(&mut host, "Ada Lovelace, 1 note"));
    press(&mut host, "Grace Hopper, 2 notes");
    assert!(there(&mut host, "2 notes hidden"));
    assert!(!on_the_page(&mut host, "Show one under"));
    press(&mut host, "Find in the notes");
    host.type_text("page 1");
    settle(&mut host);
    assert!(there(&mut host, "No matching notes"));
    press(&mut host, "Show all");
    assert!(on_the_page(&mut host, "Field guide") && !there(&mut host, "2 notes hidden"));
    press(&mut host, "Grace Hopper, 2 notes");
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(
        !on_the_page(&mut host, "Field guide"),
        "hidden on the page as well"
    );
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

#[test]
fn a_space_card_opens_its_folder_and_follows_deletion_and_undo() {
    let (mut host, _) = start("files", Theme::default_light(), true);
    press(&mut host, "Exhibition space");
    assert!(there(&mut host, "Rooms"));
    press(&mut host, "Back");
    press(&mut host, "Select");
    press(&mut host, "Exhibition");
    press(&mut host, "Delete");
    assert!(!there(&mut host, "Exhibition space"));
    press(&mut host, "Undo");
    assert!(there(&mut host, "Exhibition space"));
}

#[test]
fn two_edits_to_a_pdf_mark_can_be_kept_separately_or_resolved() {
    for (choice, mine, theirs) in [
        ("Keep both", true, true),
        ("Take theirs", false, true),
        ("Keep mine", true, false),
    ] {
        let (mut host, _) = start("pdf", Theme::default_light(), choice == "Keep both");
        press(&mut host, "Field guide · Grace Hopper");
        host.press_key(Key::End);
        host.type_text(" for children");
        press(&mut host, "Save");
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        if mine && theirs {
            press(&mut host, "Back to editing");
            press(&mut host, "Save");
        }
        press(&mut host, choice);
        press(
            &mut host,
            if mine && theirs {
                "Save a copy"
            } else {
                "Apply choice"
            },
        );
        press(&mut host, "Notes in this document");
        assert_eq!(there(&mut host, "Field guide for children"), mine);
        assert_eq!(there(&mut host, "Field guide for schools"), theirs);
    }
}

#[test]
fn a_removed_mark_is_not_silently_recreated() {
    let app = open("files");
    let theme = Theme::default_dark();
    let mut host =
        HeadlessHost::new(app.root, theme, 1320, 860, 2., false).with_padding(Insets::ZERO);
    press(&mut host, "Exhibition space");
    press(&mut host, "Lighting plan.pdf");
    host.press_key(Key::Enter);
    assert!(app.busy.get(), "loading from the press on");
    app::wait(&mut host, &app.busy);
    press(&mut host, "Check the beam angles · Grace Hopper");
    host.press_key(Key::End);
    host.type_text(" again");
    press(&mut host, "Save");
    assert!(there(&mut host, "Removed"));
    press(&mut host, "Take theirs");
    press(&mut host, "Apply choice");
    press(&mut host, "Notes in this document");
    assert!(there(&mut host, "No notes yet"));
}

#[test]
fn pdf_contents_fold_and_take_me_to_a_chapter() {
    let (mut host, _) = start("pdf", Theme::default_light(), true);
    for expanded in [true, false, true] {
        press(&mut host, "Document contents");
        assert_eq!(there(&mut host, "Who lives here"), expanded);
        assert!(host.audit().is_empty(), "{:#?}", host.audit());
    }
    press(&mut host, "Who lives here");
    assert!(!there(&mut host, "Who lives here"));
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.starts_with("Page 5 of"))
    );
}
