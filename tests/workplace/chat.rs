//! Chat: naming people, commands, emoji, answers, quotes and new chats.
use super::*;

fn words(host: &mut HeadlessHost<Root>, text: &str) {
    press(host, "Message");
    host.type_text(text);
    settle(host);
}
fn last(store: &app::data::Store, chat: &str) -> String {
    let data = store.borrow();
    let said = data.chat(chat).and_then(|c| c.last());
    said.map(|s| s.text.clone()).unwrap_or_default()
}

fn click(host: &mut HeadlessHost<Root>, pos: Point) {
    host.dispatch(&Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    host.dispatch(&Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}

#[test]
fn an_at_sign_offers_the_people_of_the_chat_and_writes_the_name() {
    for compact in [false, true] {
        let (mut host, store) = start("chat", Theme::default_light(), compact);
        words(&mut host, "Ask @mar");
        assert!(host.audit().is_empty(), "{:#?}", host.audit());
        host.press_key(Key::Enter);
        host.type_text("please");
        host.press_key(Key::Enter);
        settle(&mut host);
        assert_eq!(last(&store, "exhibition"), "Ask @Margaret Hamilton please");
    }
}

#[test]
fn a_slash_at_the_beginning_runs_a_command_and_sends_nothing() {
    let (mut host, store) = wide("chat");
    let before = last(&store, "exhibition");
    words(&mut host, "/bu");
    host.press_key(Key::Enter);
    settle(&mut host);
    let me = store.borrow().people[0].presence;
    assert_eq!(me, app::data::Presence::Busy);
    assert_eq!(last(&store, "exhibition"), before);
    // The field is empty again, and a slash inside a text means nothing.
    words(&mut host, "and/or");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(last(&store, "exhibition"), "and/or");
}

#[test]
fn a_question_is_answered_after_a_line_that_somebody_writes() {
    let (mut host, store) = wide("chat");
    words(&mut host, "@Grace Hopper is the hall free?");
    host.press_key(Key::Enter);
    let mut wrote = false;
    for _ in 0..40 {
        host.step_tick(100.);
        wrote |= there(&mut host, "Grace is writing…");
    }
    assert!(wrote);
    assert!(!there(&mut host, "Grace is writing…"));
    let data = store.borrow();
    let answer = data.chat("exhibition").and_then(|c| c.last()).unwrap();
    assert_eq!(data.person(answer.from).name, "Grace Hopper");
}

#[test]
fn an_emoji_goes_into_the_text_and_onto_a_message() {
    let (mut host, store) = wide("emoji");
    press(&mut host, "Celebration");
    assert!(there(&mut host, "Message composer"));
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(last(&store, "exhibition"), "🎉");
    let signs = |store: &app::data::Store| {
        let data = store.borrow();
        let said = &data.chat("exhibition").unwrap().said;
        said.iter().map(|s| s.reactions.len()).sum::<usize>()
    };
    let before = signs(&store);
    let smile = host
        .accessibility_tree()
        .iter()
        .filter(|n| n.label == "React with an emoji")
        .last()
        .map(|n| n.bounds.center());
    click(&mut host, smile.unwrap());
    settle(&mut host);
    press(&mut host, "Celebration");
    assert_eq!(signs(&store), before + 1);
}

#[test]
fn a_quote_leads_to_the_message_it_answers() {
    let (mut host, _) = wide("chat");
    assert!(!there(&mut host, "Save Lighting plan.pdf"));
    let tree = host.accessibility_tree();
    let quote = tree
        .iter()
        .find(|n| {
            let words = n.description.as_deref().unwrap_or_default();
            n.bounds.y > 0. && words.starts_with("The new plan for the lights")
        })
        .map(|n| n.bounds.center());
    click(&mut host, quote.unwrap());
    settle(&mut host);
    assert!(there(&mut host, "Save Lighting plan.pdf"));
}

#[test]
fn a_new_chat_begins_empty_and_an_old_one_is_opened_again() {
    let (mut host, store) = wide("new-chat");
    let before = store.borrow().chats.len();
    press(&mut host, "Start chat");
    assert!(there(&mut host, "Add at least one person."));
    press(&mut host, "People");
    host.type_text("Barbara Liskov");
    press(&mut host, "Start chat");
    assert!(there(&mut host, "Say hello"));
    assert_eq!(store.borrow().chats.len(), before + 1);
    words(&mut host, "Welcome");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert!(!there(&mut host, "Say hello"));
    press(&mut host, "New chat");
    press(&mut host, "People");
    host.type_text("Barbara Liskov");
    press(&mut host, "Start chat");
    assert_eq!(store.borrow().chats.len(), before + 1);
    assert!(there(&mut host, "Welcome"));
}

#[test]
fn a_person_opens_from_the_details_and_leads_to_a_chat() {
    let (mut host, _) = wide("chat");
    press(&mut host, "Show who takes part");
    let tree = host.accessibility_tree();
    let person = tree
        .iter()
        .filter(|n| n.label == "Katherine Johnson")
        .max_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x))
        .map(|n| n.bounds.center());
    click(&mut host, person.unwrap());
    settle(&mut host);
    assert!(there(&mut host, "katherine@example.com"));
    press(&mut host, "Write a mail");
    assert!(there(&mut host, "Subject"));
}

#[test]
fn an_automated_participant_answers_only_where_it_takes_part() {
    let (mut host, store) = wide("participants");
    let asks = |store: &app::data::Store| {
        let data = store.borrow();
        let chat = data.chat("workshop").unwrap();
        data.askable(chat).len()
    };
    let before = asks(&store);
    press(&mut host, "Workshop");
    assert_eq!(asks(&store), before - 1);
    press(&mut host, "Add a participant");
    press(&mut host, "Name");
    host.type_text("Quill");
    press(&mut host, "Handle");
    host.type_text("day book");
    press(&mut host, "Add");
    assert!(there(
        &mut host,
        "A handle has only letters, digits and hyphens."
    ));
    press(&mut host, "Handle");
    host.press_key(Key::End);
    for _ in 0..8 {
        host.press_key(Key::Backspace);
    }
    host.type_text("quill");
    press(&mut host, "Add");
    press(&mut host, "Workshop");
    assert_eq!(asks(&store), before);
    press(&mut host, "Back");
    assert!(there(&mut host, "Message composer"));
}

#[test]
fn a_search_in_one_chat_filters_and_leads_to_the_message() {
    for compact in [false, true] {
        let (mut host, _) = start("find", Theme::default_dark(), compact);
        host.type_text("lights files");
        settle(&mut host);
        host.press_key(Key::Enter);
        settle(&mut host);
        assert!(there(&mut host, "Save Lighting plan.pdf"));
        press(&mut host, "Search in this chat");
        host.type_text("nobody wrote this");
        settle(&mut host);
        assert!(there(&mut host, "No messages"));
        host.press_key(Key::Escape);
        settle(&mut host);
        assert!(there(&mut host, "Message composer"));
    }
}

#[test]
fn chat_faces_switch_conversations_and_keep_the_draft() {
    for compact in [true, false] {
        let (mut host, store) = start("chat", Theme::default_dark(), compact);
        words(&mut host, "A note for later");
        press(&mut host, "Chat shortcuts");
        assert!(there(&mut host, "Conversations by face"));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Katherine Johnson");
        let title = store.borrow().chat("exhibition").unwrap().title.clone();
        press(&mut host, &title);
        press(&mut host, "Chat shortcuts");
        assert!(!there(&mut host, "Conversations by face"));
        press(&mut host, "Message");
        host.press_key(Key::Enter);
        settle(&mut host);
        assert_eq!(last(&store, "exhibition"), "A note for later");
    }
}

#[test]
fn leaving_a_group_needs_confirmation_and_can_be_undone() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Show who takes part");
    press(&mut host, "Leave group");
    press(&mut host, "Cancel");
    assert!(store.borrow().chat("exhibition").is_some());
    press(&mut host, "Leave group");
    press(&mut host, "Leave");
    assert!(!there(&mut host, "Exhibition"));
    assert!(
        store
            .borrow()
            .chats_in_order()
            .iter()
            .all(|c| c.id != "exhibition")
    );
    assert!(store.borrow().access(401, app::data::ME).is_none());
    assert!(store.borrow().access(401, 1).is_some());
    assert!(host.audit().is_empty());
    press(&mut host, "Undo");
    assert!(store.borrow().access(401, app::data::ME).is_some());
    press(&mut host, "Exhibition");
    assert!(there(&mut host, "Message composer"));
}

#[test]
fn attachment_count_follows_the_files_left_in_the_chat_draft() {
    let (mut host, store) = wide("chat");
    for name in ["Room 3.png", "Prices.csv", "Names.txt", "Lighting plan.pdf"] {
        press(&mut host, "Attach file");
        press(&mut host, name);
    }
    assert!(
        host.accessibility_tree()
            .iter()
            .any(|n| n.label.contains("Remove a file"))
    );
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Remove Names.txt");
    press(&mut host, "Attach file");
    press(&mut host, "Lighting plan.pdf");
    press(&mut host, "Message");
    host.press_key(Key::Enter);
    settle(&mut host);
    let data = store.borrow();
    let files = &data.chat("exhibition").unwrap().last().unwrap().files;
    assert_eq!(files.len(), 3);
    assert_eq!(files[2].bytes, 1_840_000);
}
