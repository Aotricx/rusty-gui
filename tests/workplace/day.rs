//! Journeys across the Workplace screens.
use super::*;

#[test]
fn a_chat_attachment_stays_with_its_intended_recipients() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Attach file");
    press(&mut host, "Room 3.png");
    press(&mut host, "Workshop");
    press(&mut host, "Message");
    host.type_text("Good morning");
    host.press_key(Key::Enter);
    settle(&mut host);
    {
        let data = store.borrow();
        let message = data.chat("workshop").unwrap().last().unwrap();
        assert_eq!(message.text, "Good morning");
        assert!(message.files.is_empty());
    }
    press(&mut host, "Exhibition");
    assert!(there(&mut host, "Remove Room 3.png"));
}

#[test]
fn opening_another_chat_preserves_its_mute_and_pin_settings() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Workshop");
    let data = store.borrow();
    let room = data.chat("workshop").unwrap();
    assert!(room.muted && !room.pinned);
}

#[test]
fn cancelling_a_chat_edit_brings_back_the_unsent_message() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Message");
    host.type_text("Already sent");
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Message");
    host.type_text("Still writing");
    let tree = host.accessibility_tree();
    let pos = tree.find_by_name("Already sent").unwrap().bounds.center();
    host.dispatch(&Event::ContextMenu { pos });
    settle(&mut host);
    for key in [
        Key::Home,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::Enter,
    ] {
        host.press_key(key);
    }
    settle(&mut host);
    press(&mut host, "Write something new");
    press(&mut host, "Message");
    host.press_key(Key::Enter);
    assert_eq!(
        store
            .borrow()
            .chat("exhibition")
            .unwrap()
            .last()
            .unwrap()
            .text,
        "Still writing"
    );
}

#[test]
fn undo_send_keeps_the_latest_reply_as_a_draft() {
    let (mut host, store) = wide("message");
    press(&mut host, "Reply");
    press(&mut host, "Subject");
    host.press_key(Key::End);
    host.type_text(" revised");
    press(&mut host, "Send");
    press(&mut host, "Undo");
    let data = store.borrow();
    assert!(!data.mail(1).unwrap().replied);
    assert!(
        data.mails
            .iter()
            .any(|m| m.folder == "drafts" && m.subject.ends_with(" revised"))
    );
}

#[test]
fn saving_a_chat_picture_puts_a_copy_in_files_for_a_note() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Save Ship model.png");
    let id = {
        let data = store.borrow();
        let file = data
            .files_in(None)
            .into_iter()
            .find(|f| f.name == "Ship model (2).png")
            .unwrap();
        assert!(matches!(file.what, app::data::Stored::Picture(_)));
        file.id
    };
    press(&mut host, "Notes");
    press(&mut host, "New note");
    press(&mut host, "Add");
    press(&mut host, "Picture from Ship model (2).png");
    assert!(
        store
            .borrow()
            .notes
            .iter()
            .any(|n| n.source.contains(&format!("files/{id}")))
    );
}

#[test]
fn send_checks_both_recipient_fields_including_unfinished_addresses() {
    for field in ["To", "Copy to"] {
        let (mut host, store) = wide("compose");
        let before = mails_in(&store.borrow(), "sent");
        press(&mut host, "To");
        host.type_text("grace@example.com");
        host.press_key(Key::Enter);
        press(&mut host, field);
        host.type_text("missing@");
        press(&mut host, "Send");
        assert_eq!(mails_in(&store.borrow(), "sent"), before);
        assert!(there(&mut host, "Subject"));
    }
}

#[test]
fn phone_back_saves_the_draft_before_leaving_mail() {
    use rusty_gui::{AccessAction, AccessActionKind, BackPhase};
    let (mut host, store) = start("compose", Theme::default_light(), true);
    press(&mut host, "Subject");
    host.type_text("Back tomorrow");
    let tree = host.accessibility_tree();
    let page = tree
        .iter()
        .find(|n| n.actions.contains(&AccessActionKind::Back))
        .unwrap();
    host.perform_accessibility_action(page.id, &AccessAction::Back(BackPhase::Done));
    settle(&mut host);
    assert!(there(&mut host, "More"));
    assert!(
        store
            .borrow()
            .mails
            .iter()
            .any(|m| m.folder == "drafts" && m.subject == "Back tomorrow")
    );
}

#[test]
fn unfinished_mail_survives_opening_another_message_and_undoing_discard() {
    let (mut host, store) = wide("compose");
    press(&mut host, "Subject");
    host.type_text("Not ready");
    press(&mut host, "Radia Perlman");
    assert!(
        store
            .borrow()
            .mails
            .iter()
            .any(|m| m.folder == "drafts" && m.subject == "Not ready")
    );
    press(&mut host, "Write a mail");
    press(&mut host, "Attach a file");
    press(&mut host, "Lighting plan.pdf");
    press(&mut host, "Throw this draft away");
    press(&mut host, "Undo");
    assert!(
        store
            .borrow()
            .mails
            .iter()
            .any(|m| m.folder == "drafts" && !m.files.is_empty())
    );
}

#[test]
fn forward_quotes_the_latest_message_in_a_conversation() {
    let (mut host, store) = wide("message");
    press(&mut host, "Forward");
    press(&mut host, "To");
    host.type_text("grace@example.com");
    host.press_key(Key::Enter);
    press(&mut host, "Send");
    let data = store.borrow();
    let sent = data.mails.last().unwrap();
    assert_eq!(sent.folder, "sent");
    assert!(sent.body.contains("thank you for the visit"));
    assert_eq!(sent.files[0].name, "Offer 2041.pdf");
}

#[test]
fn losing_the_connection_leaves_mail_ready_to_retry() {
    let (mut host, store) = wide("compose");
    let before = mails_in(&store.borrow(), "sent");
    press(&mut host, "To");
    host.type_text("grace@example.com");
    host.press_key(Key::Enter);
    store.borrow_mut().set_online(false);
    press(&mut host, "Send");
    assert_eq!(mails_in(&store.borrow(), "sent"), before);
    store.borrow_mut().set_online(true);
    press(&mut host, "Send");
    assert_eq!(mails_in(&store.borrow(), "sent"), before + 1);
}

#[test]
fn follow_an_invitation_into_calendar_and_see_the_answer_in_mail() {
    let (mut host, _) = wide("mail");
    press(&mut host, "Margaret Hamilton");
    press(&mut host, "Open in Calendar");
    press(&mut host, "Yes");
    press(&mut host, "Save");
    press(&mut host, "Mail");
    let tree = host.accessibility_tree();
    let yes = tree.find_by_name("Yes").unwrap();
    assert_eq!(yes.states.selected, Some(true));
}

#[test]
fn mail_preview_does_not_save_and_save_is_reversible() {
    let (mut host, store) = wide("message");
    let count = store.borrow().files.len();
    press(&mut host, "Preview Offer 2041.pdf");
    assert_eq!(store.borrow().files.len(), count);
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Save Offer 2041.pdf");
    assert!(
        store
            .borrow()
            .files_in(None)
            .iter()
            .any(|f| f.name == "Offer 2041.pdf")
    );
    press(&mut host, "Undo");
    assert_eq!(store.borrow().files.len(), count);
}

#[test]
fn switching_folders_clears_the_previous_reader() {
    let (mut host, _) = wide("message");
    press(&mut host, "Sent");
    assert!(!there(&mut host, "Reply"));
    assert!(there(&mut host, "Nothing chosen"));
}

#[test]
fn large_text_leaves_room_to_write_and_send_on_a_phone() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let (mut host, _) = start("compose", theme.with_text_scale(2.), true);
        for width in [390, 320] {
            host.width = width;
            settle(&mut host);
            let findings = host.audit();
            assert!(findings.is_empty(), "{width}: {findings:?}");
            host.dispatch(&Event::Scroll {
                pos: host.viewport().center(),
                delta_x: 0.,
                delta_y: 2000.,
                modifiers: Modifiers::default(),
            });
            settle(&mut host);
            let tree = host.accessibility_tree();
            let body = tree.find_by_name("Rich text editor").unwrap();
            assert!(body.bounds.height >= 44.);
            let send = tree.find_by_name("Send").unwrap();
            assert!(send.bounds.bottom() <= host.height as f32);
            assert!(send.bounds.height >= 44.);
            assert!(body.bounds.bottom() <= send.bounds.y);
            press(&mut host, "Rich text editor");
            host.type_text("Readable");
            let tree = host.accessibility_tree();
            let body = tree.find_by_name("Rich text editor").unwrap();
            assert!(
                matches!(&body.value, Some(rusty_gui::AccessValue::Text(text)) if text.contains("Readable"))
            );
            assert!(host.audit().is_empty());
        }
    }
}

#[test]
fn keyboard_focus_in_mail_has_room_inside_the_scroll_area() {
    let theme = Theme::default_dark().with_text_scale(2.);
    let ring = theme.focus_width + theme.focus_offset;
    let (mut host, _) = start("compose", theme, true);
    press(&mut host, "Copy to");
    host.press_key(Key::Tab);
    settle(&mut host);
    let tree = host.accessibility_tree();
    let subject = tree
        .iter()
        .find(|n| n.label == "Subject" && n.interactive)
        .unwrap();
    assert!(subject.focused);
    let area = tree
        .iter()
        .find(|n| n.access_role == AccessRole::ScrollArea)
        .unwrap()
        .bounds;
    assert!(subject.bounds.x - ring >= area.x);
    assert!(subject.bounds.right() + ring <= area.right());
}
