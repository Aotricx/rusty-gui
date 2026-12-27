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

fn extension(store: &app::data::Store, id: &str) -> app::data::Extension {
    store
        .borrow()
        .extensions
        .iter()
        .find(|e| e.id == id)
        .unwrap()
        .clone()
}

#[test]
fn extensions_filter_by_kind_and_search_then_clear() {
    let (mut host, _) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Extension kind");
    host.press_key(Key::Character('f'));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Label printer"));
    assert!(!there(&mut host, "Quick polls"));
    press(&mut host, "Search extensions");
    host.type_text("prices");
    settle(&mut host);
    assert!(there(&mut host, "Budget line"));
    assert!(!there(&mut host, "Label printer"));
    host.type_text("xyz");
    settle(&mut host);
    press(&mut host, "Clear filters");
    assert!(there(&mut host, "Quick polls"));
}

#[test]
fn extensions_install_after_reading_permissions_and_can_go_back() {
    let (mut host, store) = start("extensions", Theme::default_dark(), true);
    press(&mut host, "Label printer");
    assert!(there(&mut host, "Read files you choose"));
    assert!(there(&mut host, "Print"));
    assert!(there(&mut host, "Release history"));
    press(&mut host, "Install");
    assert!(there(&mut host, "Installing Label printer"));
    assert!(!extension(&store, "labels").installed);
    assert!(host.step_tick(1_000.).is_some());
    settle(&mut host);
    assert!(extension(&store, "labels").on);
    press(&mut host, "Back");
    assert!(there(&mut host, "Search extensions"));
    assert!(there(&mut host, "More"));
}

#[test]
fn extensions_update_keeps_a_disabled_extension_off() {
    let (mut host, store) = wide("extensions");
    press(&mut host, "Tide clock");
    press(&mut host, "Turn off");
    let next = extension(&store, "timer").newer.unwrap();
    press(&mut host, "Update");
    settle(&mut host);
    settle(&mut host);
    let clock = extension(&store, "timer");
    assert_eq!(clock.version, next);
    assert!(clock.newer.is_none() && !clock.on);
    press(&mut host, "Turn on");
    assert!(extension(&store, "timer").on);
}

#[test]
fn extensions_remove_and_undo_restore_the_previous_state() {
    let (mut host, store) = wide("extensions");
    press(&mut host, "Tide clock");
    press(&mut host, "Turn off");
    press(&mut host, "Remove");
    assert!(!extension(&store, "timer").installed);
    press(&mut host, "Undo");
    assert!(extension(&store, "timer").installed);
    assert!(there(&mut host, "Turn on"));
}

#[test]
fn extensions_retry_a_failed_load() {
    let (mut host, _) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Quick polls");
    press(&mut host, "Try again");
    assert!(there(&mut host, "Turn off"));
    assert!(!there(&mut host, "Try again"));
}

#[test]
fn extensions_offline_still_allows_local_control() {
    let (mut host, store) = wide("extensions");
    store.borrow_mut().set_online(false);
    settle(&mut host);
    press(&mut host, "Tide clock");
    assert!(!there(&mut host, "Update"));
    press(&mut host, "Turn off");
    assert!(!extension(&store, "timer").on);
    store.borrow_mut().set_online(true);
    settle(&mut host);
    assert!(there(&mut host, "Update"));
}

#[test]
fn extensions_interrupted_download_leaves_nothing_installed() {
    let (mut host, store) = start("extension", Theme::default_light(), true);
    press(&mut host, "Install");
    store.borrow_mut().set_online(false);
    settle(&mut host);
    assert!(!there(&mut host, "Cancel"));
    store.borrow_mut().set_online(true);
    settle(&mut host);
    assert!(there(&mut host, "Install"));
    assert!(!extension(&store, "labels").installed);
}

#[test]
fn extensions_at_phone_width_keep_actions_in_reach() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for width in [320, 360] {
            let mut host =
                HeadlessHost::new(open("extensions").root, theme.clone(), width, 740, 2., true)
                    .with_padding(Insets::ZERO);
            settle(&mut host);
            let found = host.audit();
            assert!(found.is_empty(), "{width}: {found:#?}");
            press(&mut host, "Tide clock");
            let tree = host.accessibility_tree();
            let mut actions: Vec<Rect> = vec![];
            for name in ["Update", "Turn off", "Remove"] {
                let r = tree.find_by_name(name).unwrap().bounds;
                assert!(
                    r.width >= 44. && r.height >= 44. && r.right() <= width as f32,
                    "{name}: {r:?}"
                );
                for p in &actions {
                    assert!(
                        r.x >= p.right() + theme.spacing.touch_gap
                            || r.y >= p.bottom() + theme.spacing.touch_gap
                    );
                }
                actions.push(r);
            }
            let found = host.audit();
            assert!(found.is_empty(), "{width}: {found:#?}");
        }
    }
}

#[test]
fn extensions_cancel_an_install_without_changing_access() {
    let (mut host, store) = start("extension", Theme::default_dark(), true);
    press(&mut host, "Install");
    press(&mut host, "Cancel");
    settle(&mut host);
    assert!(there(&mut host, "Install"));
    assert!(!extension(&store, "labels").installed);
}

#[test]
fn extensions_back_gesture_keeps_the_filter() {
    use rusty_gui::{AccessAction, AccessActionKind, BackPhase};
    let (mut host, _) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Search extensions");
    host.type_text("printer");
    settle(&mut host);
    press(&mut host, "Label printer");
    let page = host
        .accessibility_tree()
        .iter()
        .find(|n| n.actions.contains(&AccessActionKind::Back))
        .unwrap()
        .id;
    host.perform_accessibility_action(page, &AccessAction::Back(BackPhase::Done));
    settle(&mut host);
    assert!(there(&mut host, "Label printer"));
    assert!(!there(&mut host, "Tide clock"));
    assert!(there(&mut host, "More"));
}

#[test]
fn extensions_keyboard_opens_the_last_card() {
    let (mut host, _) = start("extensions", Theme::default_dark(), true);
    press(&mut host, "Extension kind");
    host.press_key(Key::Escape);
    for _ in 0..12 {
        if host
            .accessibility_tree()
            .focused()
            .is_some_and(|n| n.label == "Floor map")
        {
            break;
        }
        host.press_key(Key::Tab);
        settle(&mut host);
    }
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Floor plan"));
    assert!(there(&mut host, "Install"));
}

#[test]
fn extensions_empty_catalog_has_no_stale_actions() {
    let (mut host, store) = wide("extensions");
    store.borrow_mut().extensions.clear();
    store.borrow_mut().changed();
    settle(&mut host);
    assert!(there(&mut host, "No extensions yet"));
    assert!(!there(&mut host, "Remove"));
    assert!(host.audit().is_empty());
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
fn settings_apply_the_theme_without_resetting_size_or_spacing() {
    let (mut host, store) = wide("settings");
    press(&mut host, "Compact");
    press(&mut host, "125%");
    press(&mut host, "Theme");
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    let theme = host.widget.theme().unwrap();
    assert_eq!(theme.mode, ThemeMode::Light);
    assert_eq!(theme.spacing, Spacing::for_density(Density::Compact));
    assert_eq!(
        theme.type_scale,
        Theme::default_light().with_text_scale(1.25).type_scale
    );
    assert_eq!(store.borrow().settings.text, 1.25);
    press(&mut host, "100%");
    assert_eq!(
        host.widget.theme().unwrap().type_scale,
        Theme::default_light().type_scale
    );
}

#[test]
fn settings_search_finds_a_control_and_recovers_from_no_results() {
    let (mut host, store) = wide("settings");
    press(&mut host, "Search settings");
    host.type_text("mail alerts");
    settle(&mut host);
    assert!(!there(&mut host, "Appearance"));
    press(&mut host, "Mail alerts");
    assert!(!store.borrow().settings.mail_alerts);
    press(&mut host, "Clear search");
    press(&mut host, "Search settings");
    host.type_text("missing");
    settle(&mut host);
    assert!(there(&mut host, "No settings found"));
    host.press_key(Key::Escape);
    settle(&mut host);
    assert!(there(&mut host, "Appearance"));
}

#[test]
fn settings_notification_volume_can_be_changed_by_keyboard() {
    let (mut host, store) = wide("settings");
    press(&mut host, "Notifications");
    press(&mut host, "Volume");
    host.press_key(Key::End);
    assert_eq!(store.borrow().settings.volume, 100.);
}

#[test]
fn settings_connection_sign_in_can_be_cancelled_then_completed() {
    use app::data::Link;
    let (mut host, store) = wide("settings");
    press(&mut host, "Connections");
    press(&mut host, "Sign in");
    assert_eq!(store.borrow().connections[1].state, Link::Connecting);
    press(&mut host, "Cancel");
    assert!(store.borrow().connections[1].problem.is_some());
    press(&mut host, "Sign in");
    host.dispatch(&Event::Tick { dt_ms: 2000. });
    settle(&mut host);
    let data = store.borrow();
    assert_eq!(data.connections[1].state, Link::Connected);
    assert!(data.connections[1].problem.is_none());
}

#[test]
fn settings_can_pause_and_resume_a_connection() {
    use app::data::Link;
    let (mut host, store) = wide("settings");
    press(&mut host, "Connections");
    press(&mut host, "Pause");
    assert_eq!(store.borrow().connections[0].state, Link::Paused);
    press(&mut host, "Resume");
    assert_eq!(store.borrow().connections[0].state, Link::Connected);
}

#[test]
fn settings_work_offline_stops_sign_in_until_back_online() {
    let (mut host, store) = wide("settings");
    press(&mut host, "Account");
    press(&mut host, "Work offline");
    assert!(!store.borrow().online);
    press(&mut host, "Connections");
    assert!(!there(&mut host, "Sign in"));
    press(&mut host, "Go online");
    assert!(store.borrow().online);
    assert!(there(&mut host, "Sign in"));
}

#[test]
fn settings_phone_opens_each_page_and_goes_back() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut app = open("settings");
        app.root.set_theme(theme.clone());
        let mut host =
            HeadlessHost::new(app.root, theme, 360, 720, 2., true).with_padding(Insets::ZERO);
        settle(&mut host);
        for name in [
            "Appearance",
            "Notifications",
            "Connections",
            "Account",
            "Shortcuts",
        ] {
            press(&mut host, name);
            assert!(!there(&mut host, "More"));
            let findings = host.audit();
            assert!(findings.is_empty(), "{name}: {findings:#?}");
            press(&mut host, "Back");
            assert!(there(&mut host, "Search settings"));
        }
    }
}

#[test]
fn settings_change_presence_without_going_offline() {
    let (mut host, store) = wide("account");
    press(&mut host, "Availability");
    host.press_key(Key::ArrowDown);
    host.press_key(Key::Enter);
    assert_eq!(store.borrow().me().presence, app::data::Presence::Away);
    assert!(store.borrow().online);
}

#[test]
fn settings_invalid_quiet_time_keeps_the_previous_value_until_corrected() {
    let (mut host, store) = wide("settings-alerts");
    press(&mut host, "Quiet hours start");
    let previous = store.borrow().settings.quiet_from;
    for (draft, expected) in [("26:00", previous), ("21:07", 21 * 60 + 7)] {
        host.dispatch(&Event::KeyDown {
            key: Key::Character('a'),
            modifiers: Modifiers {
                ctrl: !cfg!(target_os = "macos"),
                meta: cfg!(target_os = "macos"),
                ..Modifiers::default()
            },
            keypad: false,
        });
        host.type_text(draft);
        host.press_key(Key::Enter);
        assert_eq!(store.borrow().settings.quiet_from, expected);
    }
}

#[test]
fn settings_larger_text_keeps_phone_targets_reachable() {
    let (mut host, _) = start("appearance", Theme::default_light(), true);
    press(&mut host, "125%");
    press(&mut host, "Compact");
    let theme = host.widget.theme().unwrap();
    assert_eq!(theme.mode, ThemeMode::Light);
    let gap = theme.spacing.touch_gap;
    let tree = host.accessibility_tree();
    let roomy = tree.find_by_name("Roomy").unwrap().bounds;
    let compact = tree.find_by_name("Compact").unwrap().bounds;
    assert!(compact.x - roomy.right() >= gap);
    let id = tree
        .iter()
        .find(|node| node.actions.contains(&rusty_gui::AccessActionKind::Back))
        .unwrap()
        .id;
    let action = rusty_gui::AccessAction::Back(rusty_gui::BackPhase::Done);
    assert!(host.perform_accessibility_action(id, &action).handled);
    settle(&mut host);
    assert!(there(&mut host, "Search settings"));
    for name in ["Notifications", "Connections", "Account"] {
        press(&mut host, name);
        let findings = host.audit();
        assert!(findings.is_empty(), "{name}: {findings:#?}");
        press(&mut host, "Back");
    }
}

#[test]
fn settings_an_empty_list_can_grow_and_the_last_service_is_searchable() {
    let (mut host, store) = wide("connections");
    let mut links = std::mem::take(&mut store.borrow_mut().connections);
    store.borrow_mut().changed();
    settle(&mut host);
    assert!(there(&mut host, "No connections"));
    for _ in 0..24 {
        links.insert(0, links[0].clone());
    }
    store.borrow_mut().connections = links;
    store.borrow_mut().changed();
    settle(&mut host);
    press(&mut host, "Search settings");
    host.type_text("shared drive");
    settle(&mut host);
    press(&mut host, "Resume");
    assert_eq!(
        store.borrow().connections.last().unwrap().state,
        app::data::Link::Connected
    );
}

#[test]
fn settings_resuming_the_last_connection_keeps_it_in_view() {
    let (mut host, store) = start("connections", Theme::default_dark(), true);
    let mut data = store.borrow_mut();
    let work = data.connections[0].clone();
    data.connections.splice(0..0, std::iter::repeat_n(work, 10));
    data.changed();
    drop(data);
    settle(&mut host);
    host.dispatch(&Event::Scroll {
        pos: host.viewport().center(),
        delta_x: 0.,
        delta_y: 4000.,
        modifiers: Modifiers::default(),
    });
    settle(&mut host);
    press(&mut host, "Resume");
    assert_eq!(
        store.borrow().connections.last().unwrap().state,
        app::data::Link::Connected
    );
    let tree = host.accessibility_tree();
    assert!(
        tree.iter()
            .any(|node| node.label == "Shared drive"
                && host.viewport().contains(node.bounds.center()))
    );
}

#[test]
fn settings_theme_shortcut_works_while_reading_mail() {
    let (mut host, _) = wide("message");
    host.dispatch(&Event::KeyDown {
        key: Key::Character('d'),
        modifiers: Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            meta: cfg!(target_os = "macos"),
            shift: true,
            ..Modifiers::default()
        },
        keypad: false,
    });
    settle(&mut host);
    assert_eq!(host.widget.theme().unwrap().mode, ThemeMode::Light);
    assert!(there(&mut host, "Reply"));
    press(&mut host, "Settings");
    press(&mut host, "Shortcuts");
    assert!(there(&mut host, &app::data::keys(true, "D")));
}
