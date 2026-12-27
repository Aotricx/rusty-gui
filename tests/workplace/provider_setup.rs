use super::*;

#[test]
fn finishing_setup_connects_the_provider_and_changes_only_new_conversations() {
    let (mut host, store) = wide("settings");
    press(&mut host, "Search settings");
    host.type_text("Set up provider");
    settle(&mut host);
    press(&mut host, "Set up provider");
    press(&mut host, "Sign in");
    host.step_tick(1500.);
    settle(&mut host);
    press(&mut host, "Default model");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Review setup");
    assert!(!store.borrow().providers.connected(1));
    let original = store.borrow().threads[0].model.clone();
    press(&mut host, "Finish setup");
    assert!(store.borrow().providers.connected(1));
    assert_eq!(store.borrow().models.default_model(), "beacon");
    assert_eq!(store.borrow().threads[0].model, original);
    press(&mut host, "Undo");
    assert!(!store.borrow().providers.connected(1));
    assert_eq!(store.borrow().models.default_model(), "steady");
}

#[test]
fn an_expired_sign_in_can_be_retried_or_abandoned_on_a_phone() {
    let (mut host, store) = start("provider-setup", Theme::default_light(), true);
    press(&mut host, "Sign in as");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Sign in");
    host.step_tick(1500.);
    settle(&mut host);
    assert!(there(&mut host, "Try again"));
    assert!(host.audit().is_empty());
    press(&mut host, "Sign in as");
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Try again");
    host.step_tick(1500.);
    settle(&mut host);
    press(&mut host, "Review setup");
    press(&mut host, "Cancel");
    assert!(!store.borrow().providers.connected(1));
    assert_eq!(store.borrow().models.default_model(), "steady");
}
