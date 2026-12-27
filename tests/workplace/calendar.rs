//! What a person does in the screen "calendar".
use super::*;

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
    press(&mut host, "Guests");
    host.type_text("Grace Hopper");
    host.press_key(Key::Enter);
    settle(&mut host);
    calendar_item(&mut host, "Grace Hopper,");
    let weekly = calendar_item(&mut host, "Weekly").id;
    host.perform_accessibility_action(weekly, &rusty_gui::AccessAction::ScrollIntoView);
    settle(&mut host);
    press(&mut host, "Weekly");
    press(&mut host, "Save");
    let next = app::data::today() + 7;
    let meetings = store.borrow().events_between(next, next);
    let saved = meetings
        .iter()
        .find(|e| e.title == "Check the lanterns")
        .unwrap();
    assert_eq!(saved.people, [1]);
    assert_eq!(saved.repeats.frequency, Frequency::Weekly);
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
fn changing_one_repeat_a_tail_or_the_whole_series_can_be_undone() {
    use app::data::today;
    for action in ["Move", "Edit", "Delete"] {
        for (scope, first, last) in [
            ("This one", 0, 0),
            ("This and following", 0, 1),
            ("All events", -1, 1),
        ] {
            let (mut host, store) = wide("day");
            let around = || {
                store
                    .borrow()
                    .events_between(today() - 1, today() + 1)
                    .into_iter()
                    .filter(|e| e.title.starts_with("Morning round"))
                    .collect::<Vec<_>>()
            };
            let original = around();
            assert_eq!(original.len(), 3);
            let morning = calendar_item(&mut host, "Morning round,");
            if action == "Move" {
                host.perform_accessibility_action(morning.id, &rusty_gui::AccessAction::Focus);
                for key in [Key::Character('m'), Key::ArrowDown, Key::Enter] {
                    host.press_key(key);
                }
                settle(&mut host);
            } else {
                press(&mut host, &morning.label);
                if action == "Edit" {
                    press(&mut host, "Title");
                    host.press_key(Key::End);
                    host.type_text(" outside");
                    press(&mut host, "Save");
                } else {
                    let id = calendar_item(&mut host, "Delete event").id;
                    host.perform_accessibility_action(id, &rusty_gui::AccessAction::ScrollIntoView);
                    settle(&mut host);
                    press(&mut host, "Delete event");
                }
            }
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            assert_eq!(around(), original);
            press(&mut host, scope);
            press(
                &mut host,
                if action == "Delete" {
                    "Delete"
                } else {
                    "Apply"
                },
            );
            let changed = around();
            for event in &original {
                let day = event.from.day();
                let affected = (first..=last).contains(&(day - today()));
                let after = changed.iter().find(|e| e.from.day() == day);
                if action == "Delete" && affected {
                    assert!(after.is_none(), "{scope} {day}");
                } else {
                    let after = after.unwrap();
                    let delta = if affected && action == "Move" { 15 } else { 0 };
                    assert_eq!(after.from.0, event.from.0 + delta, "{action} {scope} {day}");
                    assert_eq!(after.to.0, event.to.0 + delta);
                    assert_eq!(
                        after.title.ends_with(" outside"),
                        action == "Edit" && affected
                    );
                }
            }
            press(&mut host, "Undo");
            assert_eq!(around(), original);
        }
    }
}

#[test]
fn cancel_the_scope_and_continue_editing_the_clicked_date() {
    let (mut host, store) = start("day", Theme::default_light(), true);
    let morning = calendar_item(&mut host, "Morning round,");
    press(&mut host, &morning.label);
    press(&mut host, "Title");
    host.press_key(Key::End);
    host.type_text(" outside");
    press(&mut host, "Save");
    press(&mut host, "Cancel");
    assert_eq!(store.borrow().event(201).unwrap().title, "Morning round");
    press(&mut host, "Save");
    press(&mut host, "Apply");
    assert!(
        store
            .borrow()
            .events_between(app::data::today(), app::data::today())
            .iter()
            .any(|e| e.title == "Morning round outside")
    );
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
    let delete = calendar_item(&mut host, "Delete event").id;
    host.perform_accessibility_action(delete, &rusty_gui::AccessAction::ScrollIntoView);
    settle(&mut host);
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
fn a_failed_calendar_keeps_its_events_and_retries_only_that_account() {
    let (mut host, store) = start("day", Theme::default_light(), true);
    let work = store.borrow().connections[0].state;
    calendar_item(&mut host, "Private · Sign in");
    calendar_item(&mut host, "Lunch with Grace,");
    calendar_item(&mut host, "Lighting review,");
    press(&mut host, "Retry");
    press(&mut host, "Cancel");
    press(&mut host, "Retry");
    press(&mut host, "Reconnect");
    assert!(!there(&mut host, "Retry"));
    let data = store.borrow();
    assert_eq!(data.connections[0].state, work);
    assert_eq!(data.connections[1].state, app::data::Link::Connected);
    assert!(data.connections[1].problem.is_none());
    assert!(host.audit().is_empty());
}

#[test]
fn changes_to_a_disconnected_calendar_stay_local_until_retry() {
    let (mut host, store) = wide("day");
    let title = calendar_item(&mut host, "Lunch with Grace,").label;
    press(&mut host, &title);
    press(&mut host, "Title");
    host.press_key(Key::End);
    host.type_text(" outside");
    press(&mut host, "Save");
    assert!(there(&mut host, "Saved on this device. Retry to sync."));
    assert!(
        store
            .borrow()
            .event(204)
            .unwrap()
            .title
            .ends_with(" outside")
    );
    press(&mut host, "Retry");
    press(&mut host, "Reconnect");
    assert!(
        store
            .borrow()
            .event(204)
            .unwrap()
            .title
            .ends_with(" outside")
    );
}

fn advance(host: &mut HeadlessHost<Root>, minutes: u32) {
    host.dispatch(&Event::Tick {
        dt_ms: (minutes * 60_000) as f32,
    });
    settle(host);
}

#[test]
fn a_reminder_over_mail_can_wait_five_minutes_then_until_the_start() {
    let (mut host, _) = start("mail", Theme::default_light(), true);
    advance(&mut host, 20);
    assert!(!there(&mut host, "Snooze"));
    assert!(!host.is_tick_armed());
    advance(&mut host, 1);
    calendar_item(&mut host, "Lighting review");
    calendar_item(&mut host, "Today · 11");
    assert!(there(&mut host, "Join"));
    press(&mut host, "Snooze");
    advance(&mut host, 4);
    assert!(!there(&mut host, "Snooze"));
    advance(&mut host, 1);
    press(&mut host, "Remind me");
    host.press_key(Key::ArrowDown);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Snooze");
    advance(&mut host, 9);
    assert!(!there(&mut host, "Snooze"));
    advance(&mut host, 1);
    press(&mut host, "Join");
    assert!(there(&mut host, "Joining “Lighting review”"));
    advance(&mut host, 10);
    assert!(!there(&mut host, "Snooze"));
    assert!(there(&mut host, "Write a mail"));
}

#[test]
fn reminders_wait_for_a_draft_and_open_the_event_offline() {
    let (mut host, store) = wide("event");
    store.borrow_mut().set_online(false);
    host.type_text("Meet the guide");
    advance(&mut host, 21);
    assert!(!there(&mut host, "Snooze"));
    press(&mut host, "Save");
    assert!(
        store
            .borrow()
            .events
            .iter()
            .any(|e| e.title == "Meet the guide")
    );
    assert!(!there(&mut host, "Join"));
    press(&mut host, "Open");
    assert!(there(&mut host, "Edit event"));
    press(&mut host, "Cancel");
    assert!(!there(&mut host, "Snooze"));
}

#[test]
fn the_reminder_follows_a_move_and_does_not_ring_twice() {
    let (mut host, _) = wide("day");
    let later = |host: &mut HeadlessHost<Root>| {
        let event = calendar_item(host, "Lighting review,");
        host.perform_accessibility_action(event.id, &rusty_gui::AccessAction::Focus);
        for key in [Key::Character('m'), Key::ArrowDown, Key::Enter] {
            host.press_key(key);
        }
        settle(host);
    };
    later(&mut host);
    advance(&mut host, 21);
    assert!(!there(&mut host, "Snooze"));
    advance(&mut host, 15);
    press(&mut host, "Dismiss");
    later(&mut host);
    advance(&mut host, 15);
    assert!(!there(&mut host, "Snooze"));
}

#[test]
fn simultaneous_reminders_stay_separate_when_one_is_opened() {
    let (mut host, _) = start("reminders", Theme::default_dark(), true);
    assert!(there(&mut host, "Lighting review"));
    assert!(there(&mut host, "Lunch with Grace"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Join");
    assert!(!there(&mut host, "Join"));
    assert!(there(&mut host, "Lunch with Grace"));
    press(&mut host, "Open");
    assert!(there(&mut host, "Edit event"));
}

#[test]
fn moving_one_date_out_of_a_series_keeps_its_dismissal() {
    let (mut host, _) = wide("day");
    let event = calendar_item(&mut host, "Lighting review,");
    press(&mut host, &event.label);
    let weekly = calendar_item(&mut host, "Weekly").id;
    host.perform_accessibility_action(weekly, &rusty_gui::AccessAction::ScrollIntoView);
    settle(&mut host);
    press(&mut host, "Weekly");
    settle(&mut host);
    press(&mut host, "Save");
    advance(&mut host, 21);
    press(&mut host, "Dismiss");
    let event = calendar_item(&mut host, "Lighting review,");
    host.perform_accessibility_action(event.id, &rusty_gui::AccessAction::Focus);
    for key in [Key::Character('m'), Key::ArrowDown, Key::Enter] {
        host.press_key(key);
    }
    settle(&mut host);
    press(&mut host, "This one");
    press(&mut host, "Apply");
    advance(&mut host, 15);
    assert!(!there(&mut host, "Snooze"));
}

#[test]
fn a_fortnightly_event_stops_after_two_dates() {
    let (mut host, store) = wide("home");
    press(&mut host, "Plan an event");
    host.type_text("Water samples");
    let weekly = calendar_item(&mut host, "Weekly").id;
    host.perform_accessibility_action(weekly, &rusty_gui::AccessAction::ScrollIntoView);
    settle(&mut host);
    press(&mut host, "Weekly");
    let after = calendar_item(&mut host, "After").id;
    host.perform_accessibility_action(after, &rusty_gui::AccessAction::ScrollIntoView);
    settle(&mut host);
    press(&mut host, "Increase interval");
    press(&mut host, "After");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Save");
    let day = app::data::today();
    let dates = store
        .borrow()
        .events_between(day, day + 42)
        .into_iter()
        .filter(|e| e.title == "Water samples")
        .map(|e| e.from.day())
        .collect::<Vec<_>>();
    assert_eq!(dates, [day, day + 14]);
}
