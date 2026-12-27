use super::*;

#[test]
fn the_period_changes_totals_but_the_limits_always_show_current_use() {
    let (mut host, store) = start("usage", Theme::default_light(), true);
    host.width = 320;
    settle(&mut host);
    let reading = |host: &mut HeadlessHost<Root>| {
        let tree = host.accessibility_tree();
        let value = tree.find_by_name("Actions").unwrap().value.clone();
        let quota = tree
            .find_by_name("Daily limit")
            .unwrap()
            .description
            .clone();
        (value, quota)
    };
    let today = reading(&mut host);
    press(&mut host, "7 days");
    let week = reading(&mut host);
    assert_ne!(today.0, week.0);
    assert_eq!(today.1, week.1);
    assert!(host.audit().is_empty());
    store.borrow_mut().set_online(false);
    settle(&mut host);
    press(&mut host, "Refresh");
    assert_eq!(week.0, reading(&mut host).0);
    store.borrow_mut().set_online(true);
    settle(&mut host);
    press(&mut host, "Refresh");
    assert_ne!(week, reading(&mut host));
}

#[test]
fn usage_leads_back_to_the_account() {
    let (mut host, _) = start("account", Theme::default_dark(), true);
    press(&mut host, "View usage");
    assert!(there(&mut host, "Hourly limit"));
    press(&mut host, "Back");
    assert!(there(&mut host, "View usage"));
}
