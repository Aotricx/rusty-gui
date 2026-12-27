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

fn calendar_item(host: &mut HeadlessHost<Root>, title: &str) -> rusty_gui::AccessibilityNode {
    host.accessibility_tree()
        .iter()
        .find(|node| node.label.starts_with(title))
        .unwrap_or_else(|| panic!("Missing {title}"))
        .clone()
}

#[test]
fn calendar_changes_period_and_returns_to_today_on_a_small_phone() {
    let (mut host, _) = start("calendar", Theme::default_light(), true);
    host.width = 360;
    press(&mut host, "Month");
    assert!(there(&mut host, "Next month"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Day");
    press(&mut host, "Next");
    calendar_item(&mut host, "Delivery of the lamps,");
    press(&mut host, "Today");
    calendar_item(&mut host, "Lighting review,");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn calendar_saves_a_repeating_event_with_a_guest_and_undo_removes_the_series() {
    let (mut host, store) = wide("home");
    press(&mut host, "Plan an event");
    host.type_text("Check the lanterns");
    press(&mut host, "Repeat");
    for key in [Key::Home, Key::ArrowDown, Key::ArrowDown, Key::Enter] {
        host.press_key(key);
    }
    press(&mut host, "Guests");
    host.type_text("Grace Hopper");
    host.press_key(Key::Enter);
    settle(&mut host);
    calendar_item(&mut host, "Grace Hopper,");
    press(&mut host, "Save");
    let next = app::data::today() + 7;
    let meetings = store.borrow().events_between(next, next);
    let saved = meetings
        .iter()
        .find(|e| e.title == "Check the lanterns")
        .unwrap();
    assert_eq!(saved.people, [1]);
    assert_eq!(saved.repeats, app::data::Repeats::Weekly);
    press(&mut host, "Undo");
    assert!(store.borrow().event(saved.id).is_none());
}

#[test]
fn calendar_invitation_answer_is_shared_with_mail() {
    let (mut host, store) = wide("invitation");
    assert_eq!(
        store.borrow().event(203).unwrap().answer,
        app::data::Answer::None
    );
    press(&mut host, "Yes");
    press(&mut host, "Save");
    let data = store.borrow();
    let id = data.mail(4).unwrap().invites.unwrap();
    assert_eq!(data.event(id).unwrap().answer, app::data::Answer::Yes);
}

#[test]
fn calendar_preserves_the_draft_when_a_required_field_is_empty() {
    let (mut host, store) = wide("event");
    let before = store.borrow().events.len();
    press(&mut host, "Save");
    assert!(host.widget.is_dialog_open());
    assert_eq!(store.borrow().events.len(), before);
    press(&mut host, "Title");
    host.type_text("Open studio");
    host.press_key(Key::Escape);
    press(&mut host, "Keep editing");
    press(&mut host, "Save");
    assert_eq!(store.borrow().events.last().unwrap().title, "Open studio");
}

#[test]
fn calendar_drag_moves_an_event_and_its_lower_edge_changes_only_the_end() {
    let (mut host, store) = wide("calendar");
    for resize in [false, true] {
        let rect = calendar_item(&mut host, "Lighting review,").bounds;
        let mut pos = rect.center();
        if resize {
            pos.y = rect.bottom() - 2.;
        }
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        pos.y += rect.height;
        host.dispatch(&Event::PointerMove(pos));
        host.dispatch(&Event::PointerUp {
            pos,
            button,
            modifiers,
        });
        settle(&mut host);
        let data = store.borrow();
        let moved = data.event(202).unwrap();
        assert_eq!(moved.from, app::data::at(0, 12, 0));
        assert_eq!(moved.to, app::data::at(0, if resize { 14 } else { 13 }, 0));
    }
}

#[test]
fn calendar_rejects_the_missing_hour_on_the_day_the_clock_moves_forward() {
    let (mut host, store) = wide("clock");
    let before = store.borrow().events.len();
    press(&mut host, "New event");
    host.type_text("Early shift");
    let set_time = |host: &mut HeadlessHost<Root>, value: &str| {
        press(host, "Start time");
        host.dispatch(&Event::KeyDown {
            key: Key::Character('a'),
            modifiers: Modifiers {
                ctrl: !cfg!(target_os = "macos"),
                meta: cfg!(target_os = "macos"),
                ..Default::default()
            },
            keypad: false,
        });
        host.type_text(value);
        host.press_key(Key::Enter);
    };
    set_time(&mut host, "02:30");
    press(&mut host, "Save");
    calendar_item(&mut host, "Clocks go forward");
    assert_eq!(store.borrow().events.len(), before);
    set_time(&mut host, "03:00");
    press(&mut host, "Save");
    let data = store.borrow();
    assert_eq!(data.events.len(), before + 1);
    assert_eq!(data.events.last().unwrap().from.minute(), 180);
}

#[test]
fn calendar_keyboard_move_of_a_repeat_keeps_earlier_dates() {
    let (mut host, store) = wide("day");
    let first = store.borrow().event(201).unwrap().from;
    let morning = calendar_item(&mut host, "Morning round,");
    host.perform_accessibility_action(morning.id, &rusty_gui::AccessAction::Focus);
    for key in [Key::Character('m'), Key::ArrowDown, Key::Enter] {
        host.press_key(key);
    }
    settle(&mut host);
    let moved = store.borrow().event(201).unwrap().clone();
    assert_eq!(moved.from.0, first.0 + 15);
    assert_eq!(moved.to.0, first.0 + 30);
    press(&mut host, "Undo");
    assert_eq!(store.borrow().event(201).unwrap().from, first);
}

#[test]
fn calendar_agenda_opens_a_read_only_event_and_returns_to_the_day() {
    let (mut host, _) = start("day", Theme::default_light(), true);
    let title = calendar_item(&mut host, "Agenda ·").label;
    press(&mut host, &title);
    press(&mut host, "School uses the hall");
    assert!(!there(&mut host, "Delete event"));
    press(&mut host, "Show day");
    assert!(!host.widget.is_dialog_open());
    assert!(there(&mut host, &title));
}

#[test]
fn calendar_can_book_a_time_when_every_guest_is_free() {
    let (mut host, store) = wide("event");
    host.type_text("Ship model");
    press(&mut host, "Guests");
    host.type_text("Grace Hopper");
    host.press_key(Key::Enter);
    settle(&mut host);
    let when = rusty_gui::locale::current().minutes(17 * 60);
    let slot = calendar_item(&mut host, &when);
    host.perform_accessibility_action(slot.id, &rusty_gui::AccessAction::ScrollIntoView);
    press(&mut host, &when);
    press(&mut host, "Save");
    let data = store.borrow();
    let saved = data.events.last().unwrap();
    assert_eq!(saved.from, app::data::at(0, 17, 0));
    assert_eq!(saved.to, app::data::at(0, 18, 0));
}

#[test]
fn calendar_all_day_event_can_be_removed_and_restored() {
    let (mut host, store) = wide("event");
    host.type_text("Gallery closed");
    press(&mut host, "All day");
    press(&mut host, "Save");
    let event = store.borrow().events.last().unwrap().clone();
    assert!(event.all_day);
    assert_eq!(event.from, app::data::at(0, 0, 0));
    assert_eq!(event.to, app::data::at(1, 0, 0));
    let title = calendar_item(&mut host, "Gallery closed,").label;
    press(&mut host, &title);
    press(&mut host, "Delete event");
    assert!(store.borrow().event(event.id).is_none());
    press(&mut host, "Undo");
    assert_eq!(store.borrow().event(event.id), Some(&event));
}

#[test]
fn calendar_offline_edit_keeps_the_event_without_promising_free_time() {
    let (mut host, store) = wide("day");
    store.borrow_mut().set_online(false);
    settle(&mut host);
    calendar_item(&mut host, "Offline");
    let name = calendar_item(&mut host, "Lighting review,").label;
    press(&mut host, &name);
    calendar_item(&mut host, "Grace Hopper, Unknown");
    assert!(!there(&mut host, "Free for everyone"));
    press(&mut host, "All day");
    press(&mut host, "Save");
    assert!(store.borrow().event(202).unwrap().all_day);
}

#[test]
fn calendar_keyboard_reaches_the_last_entry_in_a_busy_agenda() {
    let (mut host, store) = start("day", Theme::default_light(), true);
    let mut event = store.borrow().event(202).unwrap().clone();
    event.id = 0;
    for i in 0..24 {
        event.from = app::data::at(0, 17, 15 * i);
        event.to = app::data::At(event.from.0 + 15);
        event.title = format!("Visit {i}");
        store.borrow_mut().save_event(event.clone());
    }
    settle(&mut host);
    let title = calendar_item(&mut host, "Agenda ·").label;
    press(&mut host, &title);
    host.press_key(Key::End);
    settle(&mut host);
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    host.press_key(Key::Enter);
    settle(&mut host);
    let id = calendar_item(&mut host, "Delete event").id;
    host.perform_accessibility_action(id, &rusty_gui::AccessAction::ScrollIntoView);
    press(&mut host, "Delete event");
    assert!(!store.borrow().events.iter().any(|e| e.title == "Visit 23"));
}

#[test]
fn calendar_empty_day_can_be_booked_from_the_agenda() {
    let (mut host, store) = wide("day");
    for _ in 0..3 {
        press(&mut host, "Next");
    }
    calendar_item(&mut host, "No events here");
    let title = calendar_item(&mut host, "Agenda ·").label;
    press(&mut host, &title);
    press(&mut host, "Plan event");
    host.type_text("Open house");
    press(&mut host, "Save");
    let day = app::data::today() + 3;
    assert!(
        store
            .borrow()
            .events_between(day, day)
            .iter()
            .any(|e| e.title == "Open house")
    );
}

#[test]
fn calendar_follows_a_new_event_to_the_chosen_date() {
    let (mut host, store) = wide("event");
    host.type_text("Meet the guide");
    press(&mut host, "Start date");
    host.press_key(Key::ArrowDown);
    host.press_key(Key::ArrowRight);
    host.press_key(Key::Enter);
    press(&mut host, "Save");
    let data = store.borrow();
    let event = data.events.last().unwrap();
    assert_eq!(event.from.day(), app::data::today() + 1);
    assert_eq!(event.to.0 - event.from.0, 60);
    drop(data);
    press(&mut host, "Day");
    calendar_item(&mut host, "Meet the guide,");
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
