use super::*;

#[test]
fn a_picture_stays_with_feedback_through_a_failed_send_and_reopening() {
    let (mut host, store) = start("support", Theme::default_dark(), true);
    press(&mut host, "New request");
    press(&mut host, "Subject");
    host.type_text("Broken preview");
    press(&mut host, "Message");
    host.type_text("This image looks cropped.");
    press(&mut host, "Picture");
    press(&mut host, "Room 3.png");
    store.borrow_mut().set_online(false);
    settle(&mut host);
    press(&mut host, "Send message");
    assert!(there(&mut host, "Remove Room 3.png"));
    store.borrow_mut().set_online(true);
    settle(&mut host);
    press(&mut host, "Send message");
    press(&mut host, "Back");
    press(&mut host, "Broken preview");
    assert!(there(&mut host, "Room 3.png"));
    assert!(there(&mut host, "This image looks cropped."));
    assert!(host.audit().is_empty());
}

#[test]
fn a_reply_belongs_to_its_request_even_after_switching_and_resolving() {
    let (mut host, _) = wide("support");
    press(&mut host, "Gallery lighting");
    press(&mut host, "Message");
    host.type_text("The north wall is dim.");
    press(&mut host, "Map labels");
    assert!(!there(&mut host, "The north wall is dim."));
    press(&mut host, "Gallery lighting");
    press(&mut host, "Resolve");
    assert!(there(&mut host, "Reopen"));
    press(&mut host, "Reopen");
    press(&mut host, "Send message");
    assert!(there(&mut host, "The north wall is dim."));
    assert!(there(&mut host, "Resolve"));
}
