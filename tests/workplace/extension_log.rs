use super::*;

#[test]
fn filter_the_log_of_one_extension_and_copy_the_selected_entry() {
    let (mut host, _) = start("extensions", Theme::default_light(), true);
    press(&mut host, "Tide clock");
    press(&mut host, "Turn off");
    press(&mut host, "View log");
    press(&mut host, "Filter log");
    host.type_text("turned off");
    settle(&mut host);
    assert!(there(&mut host, "1 entry"));
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.ends_with("Turned off"))
    );
    assert!(
        !host
            .accessibility_tree()
            .iter()
            .any(|n| n.label.ends_with("Forecast refreshed"))
    );
    press(&mut host, "Copy");
    assert!(there(&mut host, "Entry copied"));
    press(&mut host, "Filter log");
    host.type_text("xyz");
    settle(&mut host);
    assert!(there(&mut host, "No matching entries"));
    assert!(!there(&mut host, "Copy"));
}
