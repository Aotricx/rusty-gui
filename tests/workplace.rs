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
fn assistant_stops_mid_answer_then_tries_again_without_losing_the_next_draft() {
    use app::data::Turn;
    let (mut host, store) = wide("assistant");
    press(&mut host, "New thread");
    press(&mut host, "Ask the assistant");
    host.type_text("My calendar today");
    host.press_key(Key::Enter);
    host.layout();
    host.dispatch(&Event::PointerMove(Point::new(20., 20.)));
    host.step_tick(160.).unwrap();
    press(&mut host, "Stop generating");
    assert!(there(&mut host, "Stopped"));
    let partial = store.borrow().threads[0].turns.last().unwrap().clone();
    assert!(matches!(&partial, Turn::Reply(text, false) if !text.is_empty()));
    press(&mut host, "Ask the assistant");
    host.type_text("Tomorrow?");
    press(&mut host, "Try again");
    for _ in 0..60 {
        if store.borrow().threads[0].coming.is_empty() {
            break;
        }
        host.step_tick(120.).unwrap();
        host.layout();
    }
    assert!(
        matches!(store.borrow().threads[0].turns.last(), Some(Turn::Reply(text, false)) if text.contains("wall texts"))
    );
    press(&mut host, "Send message");
    assert!(
        store.borrow().threads[0]
            .turns
            .iter()
            .any(|t| matches!(t, Turn::Me{text,..} if text=="Tomorrow?"))
    );
}

#[test]
fn assistant_sends_only_the_approved_offer() {
    for allow in [false, true] {
        let (mut host, store) = start("approval", Theme::default_light(), true);
        let before = mails_in(&store.borrow(), "sent");
        press(&mut host, if allow { "Approve" } else { "Deny" });
        let data = store.borrow();
        assert_eq!(data.questions(), 0);
        assert_eq!(mails_in(&data, "sent"), before + usize::from(allow));
        if allow {
            assert!(
                data.mails
                    .iter()
                    .any(|m| m.folder == "sent" && m.body.contains("1,430.00"))
            );
        }
    }
}

#[test]
fn assistant_phone_returns_to_threads_and_restores_the_draft() {
    let (mut host, _) = start("assistant", Theme::default_dark(), true);
    host.width = 360;
    settle(&mut host);
    press(&mut host, "Names for the evening");
    press(&mut host, "Ask the assistant");
    host.type_text("A fourth name");
    use rusty_gui::{AccessAction, AccessActionKind, BackPhase};
    let page = host
        .accessibility_tree()
        .iter()
        .find(|n| n.actions.contains(&AccessActionKind::Back))
        .unwrap()
        .id;
    host.perform_accessibility_action(page, &AccessAction::Back(BackPhase::Done));
    settle(&mut host);
    press(&mut host, "A shorter text about the tides");
    assert!(!there(&mut host, "More"));
    press(&mut host, "Back");
    press(&mut host, "Names for the evening");
    let found = host.audit();
    assert!(found.is_empty(), "{found:#?}");
    press(&mut host, "Send message");
    assert!(there(&mut host, "Stop generating"));
}

#[test]
fn assistant_keeps_the_chosen_model_and_only_the_files_left_in_the_draft() {
    let (mut host, store) = start("assistant", Theme::default_light(), true);
    host.width = 360;
    press(&mut host, "New thread");
    press(&mut host, "Model");
    press(&mut host, "Acme");
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    press(&mut host, "Deep");
    press(&mut host, "Attach");
    press(&mut host, "Prices.csv");
    press(&mut host, "Remove Prices.csv");
    press(&mut host, "Attach");
    press(&mut host, "Lagoon guide.pdf");
    press(&mut host, "Ask the assistant");
    host.type_text("What is in this guide?");
    press(&mut host, "Send message");
    let data = store.borrow();
    let app::data::Turn::Me { files, model, .. } = &data.threads[0].turns[0] else {
        panic!("missing question");
    };
    assert_eq!(*model, "deep");
    assert_eq!(
        files,
        &[app::data::Attached::new("Lagoon guide.pdf", 48_000)]
    );
}

#[test]
fn assistant_keeps_an_offline_question_until_reconnected() {
    let (mut host, store) = wide("assistant");
    press(&mut host, "New thread");
    store.borrow_mut().set_online(false);
    press(&mut host, "Ask the assistant");
    host.type_text("What is open?");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(store.borrow().threads[0].turns.is_empty());
    press(&mut host, "Reconnect");
    press(&mut host, "Send message");
    assert!(there(&mut host, "Stop generating"));
}

#[test]
fn assistant_can_show_what_the_calendar_tool_returned() {
    let (mut host, _) = wide("assistant");
    press(&mut host, "New thread");
    press(&mut host, "Ask the assistant");
    host.type_text("Today");
    press(&mut host, "Send message");
    press(
        &mut host,
        "Read the calendar, Completed, Today, 9:00 to 18:00",
    );
    assert!(there(&mut host, "Copy result"));
}

#[test]
fn assistant_reader_can_stay_at_the_start_while_the_answer_grows_then_jump_back() {
    let (mut host, store) = start("answer", Theme::default_dark(), true);
    host.width = 360;
    settle(&mut host);
    press(&mut host, "Jump to latest");
    press(&mut host, "Try again");
    host.dispatch(&Event::Scroll {
        pos: Point::new(150., 310.),
        delta_x: 0.,
        delta_y: -2000.,
        modifiers: Modifiers::default(),
    });
    host.layout();
    let first = |host: &mut HeadlessHost<Root>| {
        host.accessibility_tree()
            .iter()
            .find(|n| n.label.starts_with("How should the storm"))
            .unwrap()
            .bounds
            .y
    };
    let y = first(&mut host);
    let remaining = || {
        store
            .borrow()
            .threads
            .iter()
            .find(|t| t.id == 504)
            .unwrap()
            .coming
            .len()
    };
    let before = remaining();
    for _ in 0..20 {
        host.step_tick(240.).unwrap();
        host.layout();
    }
    assert!(remaining() < before);
    assert_eq!(first(&mut host), y);
    press(&mut host, "Jump to latest");
    assert!(!there(&mut host, "Jump to latest"));
}

#[test]
fn assistant_thread_search_finds_a_match_and_recovers_from_no_matches() {
    let (mut host, _) = wide("assistant");
    press(&mut host, "Find a thread");
    host.type_text("tides");
    assert!(there(&mut host, "A shorter text about the tides"));
    assert!(!there(&mut host, "Names for the evening"));
    host.type_text("x");
    assert!(there(&mut host, "No matching threads."));
    host.press_key(Key::Backspace);
    assert!(there(&mut host, "A shorter text about the tides"));
}

#[test]
fn assistant_continues_while_the_reader_is_in_mail() {
    let (mut host, store) = wide("assistant");
    press(&mut host, "New thread");
    press(&mut host, "Ask the assistant");
    host.type_text("Today");
    host.press_key(Key::Enter);
    press(&mut host, "Mail");
    assert!(there(&mut host, "Write a mail"));
    assert!(!store.borrow().threads[0].coming.is_empty());
    host.step_tick(4_000.).unwrap();
    assert!(store.borrow().threads[0].coming.is_empty());
}

#[test]
fn assistant_can_reach_the_last_of_many_threads_with_the_keyboard() {
    let (mut host, store) = start("assistant", Theme::default_dark(), true);
    {
        let mut data = store.borrow_mut();
        let sample = data.threads[1].clone();
        data.threads = (0..80)
            .map(|i| app::data::Thread {
                id: 600 + i,
                title: format!("Room {i}"),
                ..sample.clone()
            })
            .collect();
        data.changed();
    }
    settle(&mut host);
    press(&mut host, "Find a thread");
    host.press_key(Key::Tab);
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Room 79"));
    assert!(there(&mut host, "Ask the assistant"));
}
