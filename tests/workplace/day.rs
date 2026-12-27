//! Journeys across the Workplace screens.
use super::*;

#[test]
fn a_chat_attachment_stays_with_its_intended_recipients() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Attach file");
    press(&mut host, "Workshop");
    press(&mut host, "Message");
    host.type_text("Good morning");
    host.press_key(Key::Enter);
    settle(&mut host);
    {
        let data = store.borrow();
        let message = data.chat("workshop").unwrap().last().unwrap();
        assert_eq!(message.text, "Good morning");
        assert!(message.files.is_empty());
    }
    press(&mut host, "Exhibition");
    assert!(there(&mut host, "Remove Room three.png"));
}

#[test]
fn opening_another_chat_preserves_its_mute_and_pin_settings() {
    let (mut host, store) = wide("chat");
    press(&mut host, "Workshop");
    let data = store.borrow();
    let room = data.chat("workshop").unwrap();
    assert!(room.muted && !room.pinned);
}
