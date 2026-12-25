//! What a person expects of an app on a phone, with the example app on the surface of the phones.
#![allow(clippy::expect_used)]
#[allow(dead_code)]
#[path = "../examples/phone.rs"]
mod phone;
use phone::app::PhoneApp;
use rusty_gui::{
    platform::portable::{PortableHost, set_requests},
    theme::ThemeMode,
    *,
};

type Phone = PortableHost<PhoneApp>;

fn start(saved: &str, (w, h): (f32, f32)) -> Phone {
    let mut app = PortableHost::new(PhoneApp::new(false), Theme::default_light())
        .edge_to_edge()
        .on_route(PhoneApp::visit)
        .on_save(PhoneApp::save, PhoneApp::restore)
        .on_appearance(|_, now| {
            let mode = if now.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            phone::theme(mode, now.text_scale)
        });
    if !saved.is_empty() {
        say(&mut app, 36, saved);
    }
    app.resize(w, h, 3., true);
    settle(&mut app);
    app
}
fn say(app: &mut Phone, kind: i32, text: &str) {
    app.buffer(text.len()).copy_from_slice(text.as_bytes());
    app.event(kind, 0., 0., 0., 0., 0);
}
/// Only as many ticks as the app asks for.
fn settle(app: &mut Phone) {
    let mut flags = app.frame();
    for _ in 0..60 {
        if flags & 4 == 0 {
            break;
        }
        flags = app.event(0, 0., 0., 16., 0., 0);
        app.frame();
    }
}
fn place(app: &mut Phone, name: &str) -> Option<Rect> {
    let tree = app.host.accessibility_tree();
    tree.find_by_name(name).map(|node| node.bounds)
}
const PHONE: (f32, f32) = (390., 844.);

#[test]
fn an_app_the_system_ended_opens_where_it_was_with_what_was_typed() {
    let mut app = start("chat 0\nHalf a thought", PHONE);
    assert!(place(&mut app, "Back").is_some());
    let saved = app.save().to_owned();
    assert_eq!(saved, "chat 0\nHalf a thought");
    // On the way back lies the list.
    app.event(35, 0., 0., 3., 0., 0);
    settle(&mut app);
    assert_eq!(app.save(), "chats");
}

#[test]
fn a_link_opens_its_page_at_once_from_wherever_the_app_is() {
    let mut app = start("chat 0\n", PHONE);
    say(&mut app, 37, "settings");
    settle(&mut app);
    assert_eq!(app.save(), "settings");
    assert!(place(&mut app, "Sign out").is_some());
    assert!(place(&mut app, "Back").is_none());
}

#[test]
fn a_tablet_shows_a_chat_beside_the_list_also_while_a_person_types() {
    let mut app = start("chat 0\n", (1280., 800.));
    let both = |app: &mut Phone| {
        let list = place(app, "Grace Hopper").expect("the list");
        let field = place(app, "Your message").expect("the chat");
        field.x >= list.right()
    };
    assert!(both(&mut app));
    let safe = Insets {
        top: 24.,
        bottom: 24.,
        ..Insets::ZERO
    };
    app.insets(safe, 420.);
    settle(&mut app);
    assert!(both(&mut app), "the keyboard makes no phone of it");
    let field = place(&mut app, "Your message").expect("the chat");
    assert!(field.bottom() <= 800. - 420., "{field:?}");
    // In a narrow window it is a page of its own, and back again.
    app.insets(safe, 0.);
    app.resize(390., 800., 2., true);
    settle(&mut app);
    assert!(place(&mut app, "Back").is_some());
    app.resize(1280., 800., 2., true);
    settle(&mut app);
    assert!(both(&mut app));
}

#[test]
fn nothing_lies_under_the_status_bar_or_the_home_indicator() {
    let safe = Insets {
        top: 59.,
        bottom: 34.,
        ..Insets::ZERO
    };
    let mut all = vec![("chat", "Back"), ("album", "Page"), ("ask", "Sign out")];
    all.extend(["chats", "terminal", "watch", "pictures", "settings"].map(|r| (r, "Settings")));
    for (route, first) in all {
        let mut app = start("", PHONE);
        app.insets(safe, 0.);
        say(&mut app, 37, route);
        settle(&mut app);
        assert!(
            app.host.audit().is_empty(),
            "{route}: {:?}",
            app.host.audit()
        );
        let bar = place(&mut app, first).expect("a bar");
        assert!(
            bar.y >= safe.top && bar.bottom() <= 844. - safe.bottom,
            "{route}: {bar:?}"
        );
    }
}

#[test]
fn it_follows_the_look_and_the_text_size_of_the_system() {
    let mut app = start("", PHONE);
    let before = place(&mut app, "Chats").expect("the title");
    app.event(33, 0., 0., 1., 1.5, 0);
    settle(&mut app);
    assert_eq!(app.host.theme.mode, ThemeMode::Dark);
    let after = place(&mut app, "Chats").expect("the title");
    assert!(after.height > before.height, "{before:?} {after:?}");
    assert!(app.host.audit().is_empty(), "{:?}", app.host.audit());
}

#[test]
fn a_held_word_of_an_answer_can_be_copied() {
    use std::cell::Cell;
    thread_local!(static OPENED: Cell<u32> = const { Cell::new(0) });
    set_requests(Some(|_, what, _, _, _, _| {
        OPENED.set(OPENED.get() + u32::from(what == 12));
    }));
    let mut app = start("chat 0\n", PHONE);
    let mut now = 1000.;
    let mut hold = |app: &mut Phone, x: f32, y: f32| {
        app.touch(1, 0, x, y, now);
        for _ in 0..40 {
            now += 16.;
            app.event(0, 0., 0., 16., 0., 0);
            app.frame();
        }
        app.touch(1, 2, x, y, now);
        app.frame();
        now += 1000.;
    };
    let field = place(&mut app, "Your message").expect("the chat");
    let mut words = vec![];
    for y in (120..field.y as i32 - 10).step_by(12) {
        hold(&mut app, 170., y as f32);
        app.event(24, 0., 0., 0., 0., 0);
        words.push(String::from_utf8_lossy(app.copied()).into_owned());
    }
    assert!(
        words.iter().any(|w| w == "you" || w == "write"),
        "{words:?}"
    );
}
