//! Desktop notifications: model, in-flight cap, fake backend, freedesktop backend.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::events::{ServiceEvent, channel_sink};
use rusty_gui::platform::notify::{
    CloseReason, Delivery, Notification, NotificationEvent, Notifier, escape_markup,
};
use std::time::Duration;

const T: Duration = Duration::from_secs(5);

#[cfg(target_os = "macos")]
#[test]
fn the_macos_backend_is_the_one_the_docs_name() {
    let (sink, _rx) = channel_sink::<NotificationEvent>();
    let notifier = Notifier::new("App", sink).expect("notifier");
    assert_eq!(notifier.backend_name(), "osascript");
}

#[test]
fn markup_in_bodies_is_escaped_as_text() {
    assert_eq!(
        escape_markup("a <b>bold</b> & more"),
        "a &lt;b&gt;bold&lt;/b&gt; &amp; more"
    );
    assert_eq!(escape_markup("plain"), "plain");
    assert_eq!(escape_markup("&lt;"), "&amp;lt;");
}

#[test]
fn events_round_trip_through_user_events() {
    for ev in [
        NotificationEvent::Activated {
            token: "chat:1 \"x\"".into(),
            action: "default".into(),
        },
        NotificationEvent::Closed {
            token: "t".into(),
            reason: CloseReason::Dismissed,
        },
        NotificationEvent::Closed {
            token: "t".into(),
            reason: CloseReason::Expired,
        },
    ] {
        let user = rusty_gui::Event::User(rusty_gui::UserEvent {
            tag: NotificationEvent::TAG,
            data: ev.encode(),
        });
        assert_eq!(NotificationEvent::from_event(&user), Some(ev));
    }
    assert_eq!(NotificationEvent::decode("{}"), None);
}

#[test]
fn clicking_a_notification_delivers_an_activation_with_its_token() {
    let (sink, rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    let n = Notification::new("Ada", "Hello <there>")
        .with_token("chat-7")
        .with_action("reply", "Reply");
    assert_eq!(notifier.notify(&n).expect("notify"), Delivery::Tracked);
    let shown = fake.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].notification.title, "Ada");
    assert!(shown[0].tracked);
    assert_eq!(notifier.in_flight(), 1);

    assert!(fake.activate("chat-7", "default"));
    assert_eq!(
        rx.recv_timeout(T).expect("event"),
        NotificationEvent::Activated {
            token: "chat-7".into(),
            action: "default".into()
        }
    );
    assert_eq!(notifier.in_flight(), 0, "activation frees the slot");
    assert!(
        !fake.activate("chat-7", "default"),
        "a notification can only be activated once"
    );
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn closing_reports_the_reason_and_frees_the_slot() {
    let (sink, rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    notifier
        .notify(&Notification::new("t", "b").with_token("a"))
        .expect("notify");
    assert!(fake.close("a", CloseReason::Dismissed));
    assert_eq!(
        rx.recv_timeout(T).expect("event"),
        NotificationEvent::Closed {
            token: "a".into(),
            reason: CloseReason::Dismissed
        }
    );
    assert_eq!(notifier.in_flight(), 0);
}

#[test]
fn withdrawing_takes_a_notification_away_and_says_so_once() {
    let (sink, rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    for token in ["a", "b"] {
        notifier
            .notify(&Notification::new("t", "b").with_token(token))
            .expect("notify");
    }
    assert!(notifier.withdraw("a").expect("withdraw"));
    assert_eq!(
        rx.recv_timeout(T).expect("event"),
        NotificationEvent::Closed {
            token: "a".into(),
            reason: CloseReason::Programmatic
        }
    );
    assert_eq!(notifier.in_flight(), 1, "the other one stays");
    assert!(!notifier.withdraw("a").expect("already gone"));
    assert!(!notifier.withdraw("never shown").expect("unknown"));
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
    assert_eq!(fake.withdrawn(), ["a"]);
}

#[test]
fn a_tag_replaces_the_notification_that_carries_it() {
    let (sink, rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    let tagged = |token: &str| {
        Notification::new("Build", token)
            .with_token(token)
            .with_tag("build")
    };
    notifier.notify(&tagged("one")).expect("notify");
    notifier.notify(&tagged("two")).expect("notify");
    assert_eq!(notifier.in_flight(), 1);
    assert!(!fake.activate("one", "default"), "replaced");
    assert!(fake.activate("two", "default"));
    assert_eq!(
        rx.recv_timeout(T).expect("event"),
        NotificationEvent::Activated {
            token: "two".into(),
            action: "default".into()
        }
    );
}

#[test]
fn a_banner_in_front_of_the_app_has_to_be_asked_for() {
    let n = Notification::new("t", "b");
    assert!(!n.banner_in_front && n.thread.is_none() && n.tag.is_none());
    let n = n.with_banner_in_front(true).with_thread("chat-1");
    assert!(n.banner_in_front);
    assert_eq!(n.thread.as_deref(), Some("chat-1"));
}

#[test]
fn only_a_bounded_number_of_notifications_are_tracked() {
    let (sink, rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    let notifier = notifier.with_max_in_flight(2);
    let mut deliveries = Vec::new();
    for i in 0..5 {
        deliveries.push(
            notifier
                .notify(&Notification::new("t", "b").with_token(&format!("n{i}")))
                .expect("notify"),
        );
    }
    assert_eq!(
        deliveries,
        vec![
            Delivery::Tracked,
            Delivery::Tracked,
            Delivery::Untracked,
            Delivery::Untracked,
            Delivery::Untracked
        ]
    );
    assert_eq!(notifier.in_flight(), 2);
    assert_eq!(
        fake.shown().len(),
        5,
        "untracked notifications are still shown"
    );
    assert!(
        !fake.activate("n3", "default"),
        "untracked ones deliver no events"
    );
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());

    assert!(fake.activate("n0", "default"));
    rx.recv_timeout(T).expect("n0");
    assert_eq!(
        notifier
            .notify(&Notification::new("t", "b").with_token("n5"))
            .expect("notify"),
        Delivery::Tracked,
        "a freed slot is reused"
    );
}

#[test]
fn the_default_cap_is_eight() {
    let (sink, _rx) = channel_sink();
    let (notifier, _fake) = Notifier::fake("App", sink);
    let tracked = (0..12)
        .filter(|i| {
            notifier
                .notify(&Notification::new("t", "b").with_token(&i.to_string()))
                .expect("n")
                == Delivery::Tracked
        })
        .count();
    assert_eq!(tracked, 8);
}

#[test]
fn empty_notifications_are_rejected() {
    let (sink, _rx) = channel_sink();
    let (notifier, fake) = Notifier::fake("App", sink);
    assert!(notifier.notify(&Notification::new("", "")).is_err());
    assert!(fake.shown().is_empty());
}

// ------------------------------------------------------------------ freedesktop

#[cfg(unix)]
mod fdo {
    use super::*;
    use rusty_gui::platform::dbus::fake::{FakeBus, FakeReply};
    use rusty_gui::platform::dbus::{Connection, Message, Reply, Value};
    use std::sync::{Arc, Mutex};

    const PATH: &str = "/org/freedesktop/Notifications";
    const IFACE: &str = "org.freedesktop.Notifications";

    fn server_bus() -> FakeBus {
        let bus = FakeBus::start().expect("bus");
        let next = std::sync::atomic::AtomicU32::new(40);
        bus.set_handler(move |m| {
            if m.member.as_deref() == Some("Notify") {
                let replaces = m.body[1].as_u32().unwrap_or(0);
                let id = if replaces != 0 {
                    replaces
                } else {
                    next.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                };
                FakeReply::Return(vec![Value::U32(id)])
            } else if m.member.as_deref() == Some("CloseNotification") {
                FakeReply::Return(vec![])
            } else {
                FakeReply::Ignore
            }
        });
        bus
    }

    fn signal(member: &str, body: Vec<Value>) -> Message {
        Message::signal(PATH, IFACE, member).with_body(body)
    }

    #[test]
    fn activation_before_the_notify_reply_waits_for_the_route() {
        let bus = Arc::new(server_bus());
        let source = Arc::downgrade(&bus);
        bus.set_handler(move |m| {
            if m.member.as_deref() != Some("Notify") {
                return FakeReply::Ignore;
            }
            if let Some(source) = source.upgrade() {
                source.emit(signal(
                    "ActivationToken",
                    vec![Value::U32(73), Value::str("startup")],
                ));
                source.emit(signal(
                    "ActionInvoked",
                    vec![Value::U32(73), Value::str("default")],
                ));
            }
            FakeReply::Return(vec![Value::U32(73)])
        });
        let (sink, rx) = channel_sink();
        let conn = Connection::connect_address(&bus.address()).unwrap();
        let notifier = Notifier::on_bus("Reader", sink, conn).unwrap();
        notifier
            .notify(&Notification::new("Reminder", "Review").with_token("first"))
            .unwrap();
        rx.recv_timeout(T).unwrap();
        assert_eq!(
            notifier.take_activation_context("first").unwrap().token(),
            "startup"
        );
    }

    #[test]
    fn activation_context_follows_the_invoked_route_only_once() {
        let bus = server_bus();
        let (sink, rx) = channel_sink();
        let conn = Connection::connect_address(&bus.address()).unwrap();
        let notifier = Notifier::on_bus("Reader", sink, conn).unwrap();
        for route in ["one", "two", "three"] {
            notifier
                .notify(&Notification::new("Reminder", "Review").with_token(route))
                .unwrap();
        }
        for id in [41, 40, 999] {
            bus.emit(signal(
                "ActivationToken",
                vec![Value::U32(id), Value::str(format!("context-{id}"))],
            ));
        }
        bus.emit(signal(
            "NotificationClosed",
            vec![Value::U32(41), Value::U32(2)],
        ));
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(40), Value::str("default")],
        ));
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(42), Value::str("default")],
        ));
        bus.emit(signal(
            "ActivationToken",
            vec![Value::U32(42), Value::str("too-late")],
        ));
        for _ in 0..3 {
            rx.recv_timeout(T).unwrap();
        }
        assert!(notifier.take_activation_context("two").is_none());
        assert!(notifier.take_activation_context("three").is_none());
        assert_eq!(
            notifier.take_activation_context("one").unwrap().token(),
            "context-40"
        );
        assert!(notifier.take_activation_context("one").is_none());
    }

    #[test]
    fn a_restart_drops_old_context_and_tracks_the_new_owners_reply() {
        let bus = server_bus();
        let (sink, rx) = channel_sink();
        let conn = Connection::connect_address(&bus.address()).unwrap();
        let notifier = Notifier::on_bus("Reader", sink, conn).unwrap();
        notifier
            .notify(&Notification::new("Reminder", "Review").with_token("route"))
            .unwrap();
        bus.emit(signal(
            "ActivationToken",
            vec![Value::U32(40), Value::str("old")],
        ));
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(40), Value::str("default")],
        ));
        rx.recv_timeout(T).unwrap();
        // Both replies in the fake bus carry the bus name. Simulate its loss and reacquisition.
        let service = "org.freedesktop.DBus";
        for (old, new) in [(service, ""), ("", service)] {
            bus.emit(
                Message::signal("/org/freedesktop/DBus", service, "NameOwnerChanged")
                    .with_body(vec![Value::str(IFACE), Value::str(old), Value::str(new)]),
            );
        }
        notifier
            .notify(&Notification::new("Next", "Review"))
            .unwrap();
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(41), Value::str("default")],
        ));
        rx.recv_timeout(T).unwrap();
        assert!(notifier.take_activation_context("route").is_none());
    }

    #[test]
    fn observing_quiet_state_is_read_only_uncached_and_distinguishes_absence() {
        use rusty_gui::platform::notify::{QuietState, quiet_state_on_bus};
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).unwrap();
        for (value, expected) in [
            (None, QuietState::Unknown),
            (Some(true), QuietState::Active),
            (Some(false), QuietState::Inactive),
        ] {
            bus.set_handler(move |m| {
                if m.member.as_deref() != Some("Get")
                    || m.body != [Value::str(IFACE), Value::str("Inhibited")]
                    || m.flags & 2 == 0
                {
                    return FakeReply::Error(
                        "org.freedesktop.DBus.Error.InvalidArgs".into(),
                        "Unexpected query".into(),
                    );
                }
                match value {
                    Some(v) => FakeReply::Return(vec![Value::variant(Value::Bool(v))]),
                    None => FakeReply::Error(
                        "org.freedesktop.DBus.Error.ServiceUnknown".into(),
                        "Missing service".into(),
                    ),
                }
            });
            assert_eq!(quiet_state_on_bus(&conn), expected);
        }
    }

    #[test]
    fn notify_sends_a_well_formed_call() {
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, _rx) = channel_sink();
        let notifier = Notifier::on_bus("My App", sink, conn).expect("notifier");
        assert_eq!(notifier.backend_name(), "freedesktop");
        let n = Notification::new("Ada", "x < y & z")
            .with_token("chat-1")
            .with_action("reply", "Reply")
            .with_icon("my-app")
            .with_category("im.received")
            .with_desktop_entry("my-app")
            .with_timeout(Duration::from_secs(7));
        assert_eq!(notifier.notify(&n).expect("notify"), Delivery::Tracked);
        let call = bus
            .wait_for(|m| m.member.as_deref() == Some("Notify"), T)
            .expect("Notify");
        assert_eq!(
            call.destination.as_deref(),
            Some("org.freedesktop.Notifications")
        );
        assert_eq!(call.path.as_deref(), Some(PATH));
        assert_eq!(call.body_signature(), "susssasa{sv}i");
        assert_eq!(call.body[0], Value::str("My App"));
        assert_eq!(call.body[1], Value::U32(0));
        assert_eq!(call.body[2], Value::str("my-app"));
        assert_eq!(call.body[3], Value::str("Ada"));
        assert_eq!(
            call.body[4],
            Value::str("x &lt; y &amp; z"),
            "body markup escaped"
        );
        assert_eq!(
            call.body[5]
                .as_array()
                .expect("actions")
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>(),
            vec!["default", "Open", "reply", "Reply"]
        );
        let hints = &call.body[6];
        assert_eq!(hints.get("category"), Some(&Value::str("im.received")));
        assert_eq!(hints.get("desktop-entry"), Some(&Value::str("my-app")));
        assert_eq!(call.body[7], Value::I32(7000));
    }

    #[test]
    fn action_and_close_signals_become_events_for_known_ids_only() {
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, rx) = channel_sink();
        let notifier = Notifier::on_bus("App", sink, conn).expect("notifier");
        notifier
            .notify(&Notification::new("a", "b").with_token("one"))
            .expect("n1"); // id 40
        notifier
            .notify(&Notification::new("a", "b").with_token("two"))
            .expect("n2"); // id 41
        assert_eq!(notifier.in_flight(), 2);

        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(999), Value::str("default")],
        )); // someone else's
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(40), Value::str("default")],
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("activated"),
            NotificationEvent::Activated {
                token: "one".into(),
                action: "default".into()
            }
        );
        // The server follows an action with a Closed signal; it must not double-report.
        bus.emit(signal(
            "NotificationClosed",
            vec![Value::U32(40), Value::U32(2)],
        ));
        bus.emit(signal(
            "NotificationClosed",
            vec![Value::U32(41), Value::U32(1)],
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("closed"),
            NotificationEvent::Closed {
                token: "two".into(),
                reason: CloseReason::Expired
            }
        );
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err());
        assert_eq!(notifier.in_flight(), 0);
        let m = bus
            .wait_for(|m| m.member.as_deref() == Some("AddMatch"), T)
            .expect("match rules");
        assert!(
            m.body[0]
                .as_str()
                .expect("rule")
                .contains("org.freedesktop.Notifications")
        );
    }

    #[test]
    fn in_flight_is_capped_and_a_missing_server_is_an_error() {
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, _rx) = channel_sink();
        let notifier = Notifier::on_bus("App", sink, conn)
            .expect("notifier")
            .with_max_in_flight(1);
        assert_eq!(
            notifier
                .notify(&Notification::new("a", "b").with_token("1"))
                .expect("n"),
            Delivery::Tracked
        );
        assert_eq!(
            notifier
                .notify(&Notification::new("a", "b").with_token("2"))
                .expect("n"),
            Delivery::Untracked
        );

        let silent = FakeBus::start().expect("bus"); // no notification server: ServiceUnknown
        let conn = Connection::connect_address(&silent.address()).expect("conn");
        let (sink, _rx) = channel_sink();
        let notifier = Notifier::on_bus("App", sink, conn).expect("notifier");
        let err = notifier
            .notify(&Notification::new("a", "b").with_token("x"))
            .expect_err("no server");
        assert!(
            err.to_string().to_lowercase().contains("notification"),
            "{err}"
        );
        assert_eq!(notifier.in_flight(), 0, "a failed notify frees its slot");
    }

    fn notify_calls(bus: &FakeBus) -> Vec<Message> {
        let all = bus.received();
        all.into_iter()
            .filter(|m| m.member.as_deref() == Some("Notify"))
            .collect()
    }

    #[test]
    fn a_tag_replaces_by_id_and_events_carry_the_new_token() {
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, rx) = channel_sink();
        let notifier = Notifier::on_bus("App", sink, conn)
            .expect("notifier")
            .with_max_in_flight(1);
        let tagged = |token: &str| {
            Notification::new("a", "b")
                .with_token(token)
                .with_tag("build")
        };
        assert_eq!(
            notifier.notify(&tagged("one")).expect("n1"), // id 40
            Delivery::Tracked
        );
        // Over the cap: shown in the place of the first, whose token must not answer for it.
        assert_eq!(
            notifier.notify(&tagged("two")).expect("n2"),
            Delivery::Untracked
        );
        assert_eq!(notifier.in_flight(), 0);
        notifier.notify(&tagged("three")).expect("n3");
        let ids: Vec<_> = notify_calls(&bus)
            .iter()
            .map(|m| m.body[1].as_u32())
            .collect();
        assert_eq!(ids, [Some(0), Some(40), Some(40)]);
        bus.emit(signal(
            "ActionInvoked",
            vec![Value::U32(40), Value::str("default")],
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("activated"),
            NotificationEvent::Activated {
                token: "three".into(),
                action: "default".into()
            }
        );
        // It is gone, so the next one with its tag is a new notification.
        notifier.notify(&tagged("four")).expect("n4");
        assert_eq!(notify_calls(&bus)[3].body[1], Value::U32(0));
    }

    #[test]
    fn withdrawing_closes_every_notification_with_the_token() {
        let bus = server_bus();
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, rx) = channel_sink();
        let notifier = Notifier::on_bus("App", sink, conn).expect("notifier");
        for token in ["one", "two"] {
            notifier
                .notify(&Notification::new("a", "b").with_token(token))
                .expect("notify");
        }
        let closing = std::thread::scope(|scope| {
            let call = scope.spawn(|| notifier.withdraw("two"));
            let m = bus
                .wait_for(|m| m.member.as_deref() == Some("CloseNotification"), T)
                .expect("CloseNotification");
            bus.emit(signal(
                "NotificationClosed",
                vec![Value::U32(41), Value::U32(3)],
            ));
            assert!(call.join().expect("thread").expect("withdraw"));
            m
        });
        assert_eq!(closing.body, [Value::U32(41)]);
        assert_eq!(
            rx.recv_timeout(T).expect("closed"),
            NotificationEvent::Closed {
                token: "two".into(),
                reason: CloseReason::Programmatic
            }
        );
        assert_eq!(notifier.in_flight(), 1);
        assert!(!notifier.withdraw("two").expect("already gone"));
    }

    #[test]
    fn a_real_daemon_routes_notify_and_signals() {
        let Some(bus) = crate::support_bus::PrivateBus::start() else {
            eprintln!("dbus-daemon not available; skipping");
            return;
        };
        let server = Connection::connect_address(&bus.address).expect("server");
        assert!(
            server
                .request_name("org.freedesktop.Notifications")
                .expect("own")
        );
        let seen = Arc::new(Mutex::new(Vec::<Vec<Value>>::new()));
        let log = seen.clone();
        server.set_method_handler(Arc::new(move |m: &Message| {
            if m.member.as_deref() == Some("Notify") {
                log.lock().expect("lock").push(m.body.clone());
                return Reply::Return(vec![Value::U32(77)]);
            }
            Reply::Unhandled
        }));
        let conn = Connection::connect_address(&bus.address).expect("conn");
        let (sink, rx) = channel_sink();
        let notifier = Notifier::on_bus("Real", sink, conn).expect("notifier");
        notifier
            .notify(&Notification::new("hi", "there").with_token("tok"))
            .expect("notify");
        assert_eq!(seen.lock().expect("lock")[0][3], Value::str("hi"));
        // The match rule we installed must make the real daemon deliver this broadcast.
        server
            .send(signal(
                "ActionInvoked",
                vec![Value::U32(77), Value::str("default")],
            ))
            .expect("send");
        assert_eq!(
            rx.recv_timeout(T).expect("activated via real daemon"),
            NotificationEvent::Activated {
                token: "tok".into(),
                action: "default".into()
            }
        );
    }
}

#[cfg(unix)]
mod support_bus;
