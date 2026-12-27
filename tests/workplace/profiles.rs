use super::*;

#[test]
fn switching_keeps_a_work_draft_and_a_private_chat_apart() {
    let (mut host, store) = wide("compose");
    press(&mut host, "Subject");
    host.type_text("Friday rota");
    settle(&mut host);
    press(&mut host, "Your account");
    press(&mut host, "Switch to Private");
    assert!(there(&mut host, "Bookshop"));
    assert!(!there(&mut host, "Subject"));
    assert!(
        !store
            .borrow()
            .mails
            .iter()
            .any(|m| m.subject == "Friday rota")
    );
    assert!(store.borrow().chat("exhibition").is_none());
    press(&mut host, "Chat");
    press(&mut host, "Book club");
    press(&mut host, "Message");
    host.type_text("I can bring tea");
    host.press_key(Key::Enter);
    settle(&mut host);
    press(&mut host, "Your account");
    press(&mut host, "Switch to Work");
    assert!(there(&mut host, "Subject"));
    assert!(store.borrow().chat("books").is_none());
    assert!(
        store
            .borrow()
            .mails
            .iter()
            .any(|m| m.subject == "Friday rota")
    );
    press(&mut host, "Your account");
    press(&mut host, "Switch to Private");
    assert_eq!(
        store.borrow().chat("books").unwrap().last().unwrap().text,
        "I can bring tea"
    );
    assert!(there(&mut host, "Message"));
}

#[test]
fn both_profiles_are_reachable_from_more() {
    let (mut host, store) = start("me", Theme::default_light(), true);
    press(&mut host, "Switch to Private");
    assert!(there(&mut host, "Bookshop"));
    press(&mut host, "More");
    press(&mut host, "Ada Byron");
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    press(&mut host, "Switch to Work");
    assert!(store.borrow().chat("exhibition").is_some());
    assert!(there(&mut host, "Ada Lovelace"));
}
