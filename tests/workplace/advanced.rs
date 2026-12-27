use super::*;

#[test]
fn search_leads_to_managed_values_and_automation_permissions() {
    let (mut host, store) = start("settings", Theme::default_light(), true);
    press(&mut host, "Search settings");
    host.type_text("administrator");
    settle(&mut host);
    press(&mut host, "Workspace");
    press(&mut host, "Advanced");
    assert!(there(&mut host, "Approval required"));
    assert!(store.borrow().settings.ask_before_sending);
    press(&mut host, "Autopilot");
    press(&mut host, "Access");
    assert!(there(&mut host, "Read opening checklist"));
    press(&mut host, "Back");
    assert!(there(&mut host, "Approval required"));
}
