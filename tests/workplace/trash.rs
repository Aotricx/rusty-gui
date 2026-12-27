//! What was deleted comes back, or is gone after a question.
use super::*;

#[test]
fn a_deleted_file_and_a_note_come_back_from_the_trash() {
    for compact in [false, true] {
        let (mut host, store) = start("files", Theme::default_light(), compact);
        let (file, note) = (451, 304);
        store.borrow_mut().delete_file(402);
        store.borrow_mut().delete_note(note);
        assert!(store.borrow().file(file).is_none(), "it lay in the folder");
        press(&mut host, "Trash");
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        // The newest stands first.
        press(&mut host, "Restore");
        assert!(store.borrow().note(note).is_some());
        press(&mut host, "Restore");
        let data = store.borrow();
        assert_eq!(data.file(file).unwrap().parent, Some(402));
        assert_eq!(data.file(402).unwrap().parent, None);
    }
}

#[test]
fn what_comes_back_finds_a_place_when_its_folder_or_name_is_gone() {
    let (mut host, store) = wide("trash");
    let name = store.borrow().file(451).unwrap().name.clone();
    {
        let mut data = store.borrow_mut();
        data.delete_file(451);
        data.delete_file(402);
        let mut other = data.files[0].clone();
        other.id = 9_999;
        other.parent = None;
        other.name = name;
        data.files.push(other);
        data.changed();
    }
    settle(&mut host);
    press(&mut host, "Delete Opening film.mov for good");
    press(&mut host, "Cancel");
    // The folder went last, so it stands first. It goes for good.
    press(&mut host, "Restore");
    assert!(store.borrow().file(402).is_some());
    store.borrow_mut().files.retain(|f| f.id != 402);
    press(&mut host, "Restore");
    let data = store.borrow();
    let film = data.file(451).unwrap();
    assert_eq!(
        (film.parent, film.name.as_str()),
        (None, "Opening film (2).mov")
    );
}

#[test]
fn nothing_is_gone_for_good_without_a_question() {
    let (mut host, store) = wide("trash");
    assert!(there(&mut host, "Last day, 1.9 MB"));
    let before = store.borrow().trash_count();
    press(&mut host, "Empty the trash");
    host.press_key(Key::Enter);
    settle(&mut host);
    assert_eq!(store.borrow().trash_count(), before, "Enter alone cancels");
    // A shorter time takes the older ones away.
    let choose = |host: &mut HeadlessHost<Root>, answer: &str| {
        press(host, "Keep for");
        host.press_key(Key::Home);
        host.press_key(Key::Enter);
        settle(host);
        press(host, answer);
    };
    choose(&mut host, "Cancel");
    assert_eq!(store.borrow().trash_count(), before);
    choose(&mut host, "Delete older ones");
    assert_eq!(store.borrow().trash_count(), before - 1);
    press(&mut host, "Empty the trash");
    press(&mut host, "Delete all for good");
    assert!(there(&mut host, "The trash is empty"));
}

#[test]
fn notes_lead_to_the_trash_and_back() {
    let (mut host, _) = wide("notes");
    press(&mut host, "Trash");
    assert!(there(&mut host, "Keep for"));
    press(&mut host, "Back");
    assert!(there(&mut host, "All notes"));
}
