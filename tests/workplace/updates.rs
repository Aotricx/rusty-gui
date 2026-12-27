use super::*;
fn finish(host: &mut HeadlessHost<Root>) {
    host.dispatch(&Event::Tick { dt_ms: 6000. });
    settle(host);
}
#[test]
fn download_recovers_after_an_interruption_and_can_be_set_aside() {
    let (mut host, store) = wide("updates");
    press(&mut host, "Check for updates");
    finish(&mut host);
    press(&mut host, "Download");
    store.borrow_mut().set_online(false);
    settle(&mut host);
    assert!(there(&mut host, "Download interrupted"));
    store.borrow_mut().set_online(true);
    press(&mut host, "Try again");
    finish(&mut host);
    press(&mut host, "Later");
    assert!(!there(&mut host, "Later"));
    assert!(there(&mut host, "Install now"));
    press(&mut host, "Install now");
    finish(&mut host);
    assert!(there(&mut host, "Up to date"));
}
#[test]
fn a_check_continues_after_leaving_the_page() {
    let (mut host, _) = start("settings", Theme::default_light(), true);
    press(&mut host, "Workspace");
    press(&mut host, "Updates");
    press(&mut host, "Check for updates");
    press(&mut host, "Back");
    finish(&mut host);
    press(&mut host, "Updates");
    assert!(there(&mut host, "Download"));
}
