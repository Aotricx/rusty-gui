use super::*;

#[test]
fn the_console_shows_each_report_and_restores_its_log() {
    let (mut host, _) = wide("advanced");
    press(&mut host, "Developer console");
    assert!(there(&mut host, "Workspace activity"));
    press(&mut host, "Hide log");
    assert!(!there(&mut host, "Filter events"));
    for title in [
        "Memory use",
        "Service requests",
        "Mail folders",
        "Stored records",
        "Worker threads",
        "Installed extensions",
    ] {
        press(&mut host, "Report");
        host.press_key(Key::ArrowDown);
        host.press_key(Key::Enter);
        settle(&mut host);
        assert!(there(&mut host, title), "{title}");
        assert!(host.audit().is_empty(), "{title}: {:?}", host.audit());
    }
    press(&mut host, "Show log");
    assert!(there(&mut host, "Filter events"));
    press(&mut host, "Back");
    assert!(there(&mut host, "Approval required"));
}

#[test]
fn a_phone_can_refresh_filter_and_copy_a_diagnostic() {
    let (mut host, _) = start("console", Theme::default_light(), true);
    host.width = 320;
    settle(&mut host);
    press(&mut host, "Refresh");
    press(&mut host, "Log");
    press(&mut host, "Filter events");
    host.type_text("snapshot");
    settle(&mut host);
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("Snapshot taken"))
    );
    press(&mut host, "Copy");
    assert!(there(&mut host, "Event copied"));
    press(&mut host, "Inspect");
    assert!(there(&mut host, "Workspace activity"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}
