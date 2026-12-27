use super::*;
use rusty_gui::AccessValue;

#[test]
fn choosing_a_picture_and_its_layers_survives_leaving_appearance() {
    let (mut host, store) = start("appearance", Theme::default_light(), true);
    press(&mut host, "Background");
    press(&mut host, "Use picture");
    assert!(store.borrow().background.enabled);
    press(&mut host, "Picture");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Picture strength");
    host.press_key(Key::Home);
    press(&mut host, "Add a soft tint");
    press(&mut host, "Fade between pictures");
    press(&mut host, "Back");
    press(&mut host, "Background");
    assert!(store.borrow().background.enabled);
    assert!(!store.borrow().background.fade);
    let tree = host.accessibility_tree();
    let selected = tree
        .iter()
        .find(|node| node.interactive && node.label == "Picture")
        .unwrap();
    assert_eq!(selected.value, Some(AccessValue::Text("At dawn".into())));
    assert_eq!(
        tree.find_by_name("Add a soft tint").unwrap().states.checked,
        Some(false.into())
    );
    let strength = tree
        .iter()
        .find(|node| node.interactive && node.label == "Picture strength")
        .unwrap();
    assert!(matches!(strength.value, Some(AccessValue::Number { now, min, .. }) if now == min));
    press(&mut host, "Reset background");
    assert!(!store.borrow().background.enabled);
    assert!(host.audit().is_empty());
}
