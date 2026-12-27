use super::*;

#[test]
fn provider_keys_are_masked_and_changes_are_local_to_the_chosen_provider() {
    let (mut host, store) = wide("providers");
    let masked = |host: &mut HeadlessHost<Root>| {
        let tree = host.accessibility_tree();
        let field = tree.find_by_name("Saved sample key").unwrap();
        assert!(field.states.protected);
        assert_eq!(
            field.value,
            Some(rusty_gui::AccessValue::Text("•".repeat(6)))
        );
    };
    masked(&mut host);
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
    masked(&mut host);
    press(&mut host, "Remove key");
    assert!(store.borrow().providers.connected(0));
    assert!(!store.borrow().providers.connected(1));
}
