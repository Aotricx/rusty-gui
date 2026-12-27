use super::*;
#[test]
fn personal_words_are_per_language_and_can_be_restored() {
    let (mut host, store) = start("spelling", Theme::default_dark(), true);
    press(&mut host, "New dictionary word");
    host.type_text("Northbay");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "Northbay"));
    press(&mut host, "Language");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(!there(&mut host, "Northbay"));
    press(&mut host, "Language");
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Remove Northbay");
    assert!(!there(&mut host, "Northbay"));
    press(&mut host, "Undo");
    assert!(there(&mut host, "Northbay"));
    press(&mut host, "Check spelling");
    assert!(!store.borrow().settings.spelling);
    assert!(!rusty_gui::spelling::is_enabled());
    press(&mut host, "Check spelling");
    assert!(rusty_gui::spelling::is_enabled());
    assert!(host.audit().is_empty());
}
