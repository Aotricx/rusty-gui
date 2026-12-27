//! What a person does in the screen "settings".
use super::*;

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
    press(&mut host, "Command");
    assert!(there(
        &mut host,
        &format!(
            "Change between light and dark  ·  {}",
            app::data::keys(true, "D")
        )
    ));
}

#[test]
fn hiding_previews_removes_message_and_note_text_from_list_rows() {
    fn description(host: &mut HeadlessHost<Root>, name: &str) -> String {
        host.accessibility_tree()
            .iter()
            .find(|n| n.label == name && n.access_role == rusty_gui::AccessRole::ListBoxOption)
            .unwrap()
            .description
            .clone()
            .unwrap_or_default()
    }
    let (mut host, _) = wide("chat");
    let chat = description(&mut host, "Exhibition");
    press(&mut host, "Notes");
    let note = description(&mut host, "Opening checklist");
    assert!(chat.contains("model from this morning"));
    assert!(note.contains("Everything that"));
    press(&mut host, "Settings");
    press(&mut host, "Chat and notes");
    press(&mut host, "Chat previews");
    press(&mut host, "Note previews");
    press(&mut host, "Chat");
    assert!(!description(&mut host, "Exhibition").contains("model from this morning"));
    press(&mut host, "Notes");
    assert!(!description(&mut host, "Opening checklist").contains("Everything that"));
}

#[test]
fn recording_a_global_shortcut_checks_conflicts_before_it_can_run() {
    let (mut host, _) = wide("shortcuts");
    let chord = |host: &mut HeadlessHost<Root>, letter| {
        host.dispatch(&Event::KeyDown {
            key: Key::Character(letter),
            keypad: false,
            modifiers: Modifiers {
                ctrl: !cfg!(target_os = "macos"),
                meta: cfg!(target_os = "macos"),
                ..Default::default()
            },
        });
        settle(host);
    };
    press(&mut host, "Record shortcut");
    chord(&mut host, '3');
    assert!(there(&mut host, "Already used by Go to Mail."));
    assert!(!there(&mut host, "Conversations"));
    press(&mut host, "Record shortcut");
    chord(&mut host, '9');
    assert!(!there(&mut host, "Already used by Go to Mail."));
    chord(&mut host, '3');
    assert!(there(&mut host, "Conversations"));
    chord(&mut host, '9');
    assert!(there(&mut host, "Search everywhere"));
}
