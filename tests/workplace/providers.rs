use super::*;

#[test]
fn provider_keys_are_masked_and_changes_are_local_to_the_chosen_provider() {
    let (mut host, store) = wide("providers");
    assert!(there(&mut host, "Saved key, ends in 7F2C"));
    press(&mut host, "Remove key");
    assert!(!store.borrow().providers.connected(0));
    press(&mut host, "Undo");
    assert!(store.borrow().providers.connected(0));
    press(&mut host, "Provider");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Create sample key");
    assert!(store.borrow().providers.connected(1));
    press(&mut host, "Replace key");
    assert!(there(&mut host, "Saved key, ends in 3B68"));
    press(&mut host, "Remove key");
    assert!(store.borrow().providers.connected(0));
    assert!(!store.borrow().providers.connected(1));
}
