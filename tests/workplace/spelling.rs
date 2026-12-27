use super::*;

// The switch applies to every window in this process.
static SPELLING: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn personal_words_are_per_language_and_can_be_restored() {
    let _guard = SPELLING.lock().unwrap();
    let (mut host, store) = start("spelling", Theme::default_dark(), true);
    let marks = |host: &mut HeadlessHost<Root>| {
        let tree = host.accessibility_tree();
        let field = tree.find_by_name("Try spelling").unwrap();
        let Some(rusty_gui::AccessValue::Text(value)) = &field.value else {
            panic!("missing sentence")
        };
        field
            .misspelled
            .iter()
            .map(|m| {
                assert!(!m.parts.is_empty());
                value[m.range.clone()].to_owned()
            })
            .collect::<Vec<_>>()
    };
    press(&mut host, "Try spelling");
    assert_eq!(marks(&mut host), ["recieve"]);
    press(&mut host, "New dictionary word");
    host.type_text("recieve");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(there(&mut host, "recieve"));
    assert!(marks(&mut host).is_empty());
    press(&mut host, "Language");
    host.press_key(Key::End);
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(!there(&mut host, "recieve"));
    press(&mut host, "Try spelling");
    assert_eq!(marks(&mut host), ["gracais"]);
    host.press_key(Key::Home);
    host.type_text("¡");
    settle(&mut host);
    assert_eq!(marks(&mut host), ["gracais"]);
    host.press_key(Key::End);
    host.press_key(Key::ArrowLeft);
    host.press_key(Key::ArrowLeft);
    host.press_key(Key::MENU);
    settle(&mut host);
    press(&mut host, "gracias");
    assert!(marks(&mut host).is_empty());
    press(&mut host, "Language");
    host.press_key(Key::Home);
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Remove recieve");
    assert!(!there(&mut host, "recieve"));
    assert_eq!(marks(&mut host), ["recieve"]);
    press(&mut host, "Check spelling");
    assert!(!store.borrow().settings.spelling);
    assert!(!rusty_gui::spelling::is_enabled());
    assert!(marks(&mut host).is_empty());
    press(&mut host, "Check spelling");
    assert!(rusty_gui::spelling::is_enabled());
    assert_eq!(marks(&mut host), ["recieve"]);
    press(&mut host, "Undo");
    assert!(marks(&mut host).is_empty());
    assert!(there(&mut host, "recieve"));
    assert!(host.audit().is_empty());
}

#[test]
fn learning_a_marked_word_keeps_it_in_this_profiles_dictionary() {
    let _guard = SPELLING.lock().unwrap();
    let (mut host, _) = wide("spelling");
    host.press_key(Key::Home);
    for _ in 0..9 {
        host.press_key(Key::ArrowRight);
    }
    host.press_key(Key::MENU);
    settle(&mut host);
    press(&mut host, "Learn word");
    assert!(there(&mut host, "Remove recieve"));
    press(&mut host, "Your account");
    press(&mut host, "Switch to Private");
    press(&mut host, "Your account");
    press(&mut host, "Switch to Work");
    assert!(there(&mut host, "Remove recieve"));
    let tree = host.accessibility_tree();
    assert!(
        tree.find_by_name("Try spelling")
            .unwrap()
            .misspelled
            .is_empty()
    );
}
