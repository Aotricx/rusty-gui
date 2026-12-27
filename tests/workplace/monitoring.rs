use super::*;

#[test]
fn changing_the_hours_changes_the_incidents_and_refresh_updates_the_counts() {
    let (mut host, _) = wide("monitoring");
    let volume = |host: &mut HeadlessHost<Root>| {
        host.accessibility_tree()
            .find_by_name("Requests")
            .unwrap()
            .value
            .clone()
    };
    let initial = volume(&mut host);
    assert!(there(&mut host, "Preview timed out"));
    press(&mut host, "6 hours");
    assert_ne!(initial, volume(&mut host));
    assert!(!there(&mut host, "Preview timed out"));
    assert!(there(&mut host, "Upload interrupted"));
    host.press_key(Key::ArrowRight);
    settle(&mut host);
    assert!(there(&mut host, "Preview timed out"));
    let recent = volume(&mut host);
    press(&mut host, "Refresh");
    assert_ne!(recent, volume(&mut host));
    assert!(host.audit().is_empty());
}

#[test]
fn export_respects_the_visible_series_on_both_reports() {
    for (screen, name) in [("monitoring", "Upload"), ("usage", "Transcription")] {
        let (mut host, _) = wide(screen);
        let toggle = host
            .accessibility_tree()
            .iter()
            .find(|n| n.label == name && n.access_role == AccessRole::Checkbox)
            .unwrap()
            .id;
        host.perform_accessibility_action(toggle, &rusty_gui::AccessAction::Press);
        settle(&mut host);
        press(&mut host, "Copy CSV");
        assert!(there(&mut host, "2 rows copied"));
    }
}
