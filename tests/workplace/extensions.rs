//! What a person does in the screen "extensions".
use super::*;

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
fn refreshing_and_updating_the_whole_catalog_keeps_successes_on_retry() {
    let (mut host, store) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Refresh");
    assert!(there(&mut host, "Checking for updates"));
    settle(&mut host);
    press(&mut host, "Search extensions");
    host.type_text("tide");
    settle(&mut host);
    press(&mut host, "Update all");
    assert!(there(&mut host, "Update progress"));
    assert!(host.audit().is_empty());
    host.step_tick(1500.);
    settle(&mut host);
    assert!(extension(&store, "timer").newer.is_none());
    assert!(extension(&store, "polls").newer.is_some());
    assert!(there(&mut host, "Quick polls could not update"));
    press(&mut host, "Retry update");
    host.step_tick(1500.);
    settle(&mut host);
    assert!(extension(&store, "polls").newer.is_none());
    assert!(there(&mut host, "All up to date"));
    assert!(!there(&mut host, "Update all"));
}

#[test]
fn extension_checks_and_restarts_finish_before_the_panel_reopens() {
    let (mut host, store) = wide("extensions");
    press(&mut host, "Tide clock");
    for (action, state) in [("Test extension", "Testing"), ("Restart", "Restarting")] {
        let before = store.borrow().extension_storage.log("timer").len();
        press(&mut host, action);
        assert!(there(&mut host, state));
        assert!(!there(&mut host, "Open panel"));
        assert!(host.audit().is_empty());
        host.step_tick(1600.);
        settle(&mut host);
        assert!(there(&mut host, "Open panel"));
        assert!(store.borrow().extension_storage.log("timer").len() > before);
    }
}

#[test]
fn the_rail_counts_only_outstanding_extension_updates() {
    let (mut host, _) = wide("extensions");
    let count = |host: &mut HeadlessHost<Root>| {
        host.accessibility_tree()
            .find_by_name("Extensions")
            .unwrap()
            .description
            .clone()
    };
    assert_eq!(count(&mut host).as_deref(), Some("2 new"));
    press(&mut host, "Tide clock");
    press(&mut host, "Update");
    host.step_tick(4000.);
    settle(&mut host);
    assert_eq!(count(&mut host).as_deref(), Some("1 new"));
}
