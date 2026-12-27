use super::*;

#[test]
fn invalid_settings_stay_editable_until_they_can_be_saved() {
    let (mut host, store) = wide("extensions");
    press(&mut host, "Tide clock");
    press(&mut host, "Extension settings");
    press(&mut host, "Show reminders");
    press(&mut host, "Show reminders for");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Minutes ahead");
    host.press_key(Key::End);
    host.type_text("00");
    press(&mut host, "Save settings");
    assert!(there(&mut host, "Enter a whole number from 1 to 60."));
    assert!(host.audit().is_empty());
    assert!(
        store
            .borrow()
            .extension_storage
            .settings("timer")
            .unwrap()
            .is_empty()
    );
    host.press_key(Key::End);
    host.press_key(Key::Backspace);
    host.press_key(Key::Backspace);
    press(&mut host, "Save settings");
    assert!(there(&mut host, "Settings saved"));
    let data = store.borrow();
    let saved = data.extension_storage.settings("timer").unwrap();
    assert_eq!(saved["mode"].as_i64(), Some(2));
    assert_eq!(saved["notify"].as_bool(), Some(false));
    assert!(!there(&mut host, "Enter a whole number from 1 to 60."));
}

#[test]
fn a_saved_list_survives_cache_cleanup_and_can_be_restored_after_reset() {
    let (mut host, _) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Tide clock");
    press(&mut host, "Extension settings");
    press(&mut host, "Other harbours");
    host.type_text("Heron Bay");
    host.press_key(Key::Enter);
    press(&mut host, "Save settings");
    press(&mut host, "Back");
    press(&mut host, "Manage storage");
    press(&mut host, "Clear cache");
    press(&mut host, "Clear files");
    press(&mut host, "Back");
    press(&mut host, "Extension settings");
    assert!(there(&mut host, "Remove Heron Bay"));
    press(&mut host, "Back");
    press(&mut host, "Manage storage");
    press(&mut host, "Clear all data");
    press(&mut host, "Clear files");
    press(&mut host, "Undo");
    press(&mut host, "Back");
    press(&mut host, "Extension settings");
    assert!(there(&mut host, "Remove Heron Bay"));
    press(&mut host, "Remove Heron Bay");
    assert!(!there(&mut host, "Remove Heron Bay"));
    press(&mut host, "Save settings");
    press(&mut host, "Back");
    press(&mut host, "Extension settings");
    assert!(!there(&mut host, "Remove Heron Bay"));
}

#[test]
fn discarding_edits_restores_saved_fields_and_forgets_the_secret() {
    let (mut host, store) = wide("extension-settings");
    press(&mut host, "Access key");
    host.type_text("demo-only");
    press(&mut host, "Show Access key");
    press(&mut host, "Home harbour");
    host.press_key(Key::End);
    host.type_text(" South");
    press(&mut host, "Discard changes");
    assert!(there(&mut host, "Show Access key"));
    assert!(!there(&mut host, "Clear secret"));
    press(&mut host, "Access key");
    host.type_text("temporary-only");
    press(&mut host, "Save settings");
    assert!(!there(&mut host, "Clear secret"));
    let store = store.borrow();
    let settings = store.extension_storage.settings("timer").unwrap();
    assert_eq!(settings["title"].as_str(), Some("Cove Point"));
    assert!(!settings.contains_key("access"));
    assert!(store.extension_storage.has_key("timer"));
    assert!(
        store
            .extension_storage
            .log("timer")
            .iter()
            .all(|e| !e.event.contains("temporary-only"))
    );
}
