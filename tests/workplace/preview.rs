//! Files that came with a mail, looked at without leaving it.
use super::*;

fn mail(id: u64, compact: bool) -> (HeadlessHost<Root>, app::data::Store) {
    let theme = if compact {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (mut host, store) = start("mail", theme, compact);
    let who = store.borrow().mail(id).unwrap().from.0.clone();
    press(&mut host, &who);
    (host, store)
}
fn wait(host: &mut HeadlessHost<Root>) {
    for _ in 0..8 {
        host.step_tick(100.);
    }
    settle(host);
}

#[test]
fn the_files_of_a_mail_are_looked_at_one_after_the_other() {
    for compact in [false, true] {
        let (mut host, store) = mail(7, compact);
        assert!(host.click_on("Preview Whale 1.png").is_ok());
        host.step_tick(100.);
        assert!(!there(&mut host, "Larger"), "shown before it was loaded");
        wait(&mut host);
        assert!(there(&mut host, "1 of 3, 1.1 MB"));
        press(&mut host, "Larger");
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Previous file");
        wait(&mut host);
        assert!(there(&mut host, "3 of 3, 1 KB"));
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        press(&mut host, "Save to Files");
        assert!(store.borrow().files.iter().any(|f| f.name == "Names.txt"));
        // The mail is still there, and the keyboard comes back to it.
        assert!(there(&mut host, "Preview Whale 2.png") && !there(&mut host, "Next file"));
    }
}

#[test]
fn what_cannot_be_shown_says_why_and_can_be_saved() {
    let (mut host, _) = mail(8, true);
    press(&mut host, "Preview Boards, full size.pdf");
    assert!(there(&mut host, "No preview") && there(&mut host, "Save to Files"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

#[test]
fn a_file_that_was_not_loaded_waits_for_the_connection() {
    let (mut host, store) = mail(1, false);
    store.borrow_mut().set_online(false);
    press(&mut host, "Preview Offer 2041.pdf");
    assert!(there(&mut host, "You’re offline"));
    store.borrow_mut().set_online(true);
    press(&mut host, "Try again");
    wait(&mut host);
    assert!(!there(&mut host, "You’re offline"));
    assert!(host.audit().is_empty(), "{:?}", host.audit());
    host.press_key(Key::Escape);
    settle(&mut host);
    // Loaded once, it also opens without a connection.
    store.borrow_mut().set_online(false);
    press(&mut host, "Preview Offer 2041.pdf");
    assert!(!there(&mut host, "You’re offline"));
}
