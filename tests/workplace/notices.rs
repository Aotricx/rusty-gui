//! What a person hears of while another window is in front.
use super::*;

/// The app on a page other than chat, and an answer that comes while the window is behind.
fn answered(
    behind: bool,
    prepare: impl Fn(&mut Data),
) -> (HeadlessHost<Root>, app::data::Store, Vec<String>, Seen) {
    let App {
        root,
        store,
        place,
        desktop,
        ..
    } = open("calendar");
    let mut host = HeadlessHost::new(root, Theme::default_light(), 1320, 860, 2., false)
        .with_padding(Insets::ZERO);
    settle(&mut host);
    prepare(&mut store.borrow_mut());
    if behind {
        host.dispatch(&Event::FocusLost);
    }
    let sent = store
        .borrow_mut()
        .send("exhibition", "Is room 7 ready?", None, vec![]);
    assert!(sent.is_some());
    for _ in 0..8 {
        settle(&mut host);
    }
    let bodies = desktop.shown();
    let bodies = bodies.into_iter().map(|s| s.notification.body).collect();
    (host, store, bodies, Seen { place, desktop })
}
struct Seen {
    place: std::rc::Rc<std::cell::RefCell<&'static str>>,
    desktop: rusty_gui::platform::notify::FakeNotifications,
}

#[test]
fn an_answer_behind_another_window_is_told_and_a_click_opens_the_chat() {
    let (mut host, store, told, app) = answered(true, |_| {});
    let answer = store.borrow().chat("exhibition").unwrap().last().cloned();
    let answer = answer.unwrap().text;
    assert!(told.len() == 1 && told[0].contains(&answer), "{told:?}");
    assert!(app.desktop.activate("chat/exhibition", "default"));
    host.dispatch(&Event::FocusGained);
    settle(&mut host);
    assert_eq!(*app.place.borrow(), "chat");
    assert_eq!(store.borrow().chat("exhibition").unwrap().unread, 0);
}

#[test]
fn a_notice_goes_away_when_the_message_was_read() {
    let (mut host, _, told, app) = answered(true, |_| {});
    assert_eq!(told.len(), 1);
    host.dispatch(&Event::FocusGained);
    press(&mut host, "Chat");
    let title = "Exhibition";
    if app.desktop.withdrawn().is_empty() {
        press(&mut host, title);
    }
    assert_eq!(app.desktop.withdrawn(), ["chat/exhibition"]);
}

#[test]
fn the_choices_of_a_person_decide_what_is_told() {
    let words = |prepare: fn(&mut Data)| answered(true, prepare).2;
    assert_eq!(words(|d| d.settings.previews = false), ["New message"]);
    let silent: [fn(&mut Data); 4] = [
        |d| d.settings.desktop_alerts = false,
        |d| (d.settings.quiet_from, d.settings.quiet_to) = (22 * 60, 11 * 60),
        |d| d.people[app::data::ME].presence = app::data::Presence::Busy,
        |d| d.chats.iter_mut().for_each(|c| c.muted = true),
    ];
    for prepare in silent {
        assert!(words(prepare).is_empty());
    }
    // In front, the app itself shows it, unless a person wants both.
    assert!(answered(false, |_| {}).2.is_empty());
    let both = answered(false, |d| d.settings.quiet_while_open = false).2;
    assert_eq!(both.len(), 1);
}

#[test]
fn a_reminder_reaches_the_desktop_once() {
    let App { root, desktop, .. } = open("mail");
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 390, 844, 2., true)
        .with_padding(Insets::ZERO);
    host.dispatch(&Event::FocusLost);
    for minutes in [21., 1., 1.] {
        host.dispatch(&Event::Tick {
            dt_ms: minutes * 60_000.,
        });
        settle(&mut host);
    }
    let told = desktop.shown();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].notification.title, "Lighting review");
    host.dispatch(&Event::FocusGained);
    press(&mut host, "Dismiss");
    assert_eq!(desktop.withdrawn().len(), 1);
}
