//! The D-Bus connection against the in-process fake bus.

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use rusty_gui::platform::dbus::fake::{FakeBus, FakeReply};
use rusty_gui::platform::dbus::{Connection, DbusError, Message, Reply, Value};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const T: Duration = Duration::from_secs(5);

fn connect(bus: &FakeBus) -> Connection {
    Connection::connect_address(&bus.address()).expect("connect")
}

#[test]
fn connecting_authenticates_and_says_hello() {
    let bus = FakeBus::start().expect("bus");
    let a = connect(&bus);
    let b = connect(&bus);
    assert!(a.unique_name().starts_with(':'));
    assert_ne!(a.unique_name(), b.unique_name());
    assert!(a.is_connected());
    let hello = bus
        .wait_for(|m| m.member.as_deref() == Some("Hello"), T)
        .expect("hello seen");
    assert_eq!(hello.destination.as_deref(), Some("org.freedesktop.DBus"));
}

#[test]
fn authentication_failure_is_an_error() {
    let bus = FakeBus::rejecting_auth().expect("bus");
    match Connection::connect_address(&bus.address()) {
        Err(DbusError::Auth(_)) => {}
        other => panic!("expected Auth error, got {:?}", other.err()),
    }
}

#[test]
fn calls_get_replies_and_errors_become_remote_errors() {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| match m.member.as_deref() {
        Some("Echo") => FakeReply::Return(m.body.clone()),
        Some("Boom") => FakeReply::Error("org.example.Error.Boom".into(), "it broke".into()),
        _ => FakeReply::Ignore,
    });
    let c = connect(&bus);
    let reply = c
        .call(
            Message::method_call("org.example", "/x", "org.example.I", "Echo")
                .with_body(vec![Value::str("hi"), Value::U32(3)]),
            T,
        )
        .expect("echo");
    assert_eq!(reply.body, vec![Value::str("hi"), Value::U32(3)]);

    match c.call(
        Message::method_call("org.example", "/x", "org.example.I", "Boom"),
        T,
    ) {
        Err(DbusError::Remote { name, message }) => {
            assert_eq!(name, "org.example.Error.Boom");
            assert_eq!(message, "it broke");
        }
        other => panic!("expected remote error, got {other:?}"),
    }
}

#[test]
fn a_call_nobody_answers_times_out_and_the_connection_survives() {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| {
        if m.member.as_deref() == Some("Echo") {
            FakeReply::Return(m.body.clone())
        } else {
            FakeReply::Ignore
        }
    });
    let c = connect(&bus);
    let err = c
        .call(
            Message::method_call("org.example", "/x", "org.example.I", "Silence"),
            Duration::from_millis(150),
        )
        .expect_err("timeout");
    assert!(matches!(err, DbusError::Timeout), "{err:?}");
    let ok = c
        .call(
            Message::method_call("org.example", "/x", "org.example.I", "Echo")
                .with_body(vec![Value::U32(1)]),
            T,
        )
        .expect("still works");
    assert_eq!(ok.body, vec![Value::U32(1)]);
}

#[test]
fn concurrent_calls_are_routed_to_their_callers() {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| FakeReply::Return(m.body.clone()));
    let c = Arc::new(connect(&bus));
    let threads: Vec<_> = (0..8u32)
        .map(|n| {
            let c = c.clone();
            std::thread::spawn(move || {
                for i in 0..20u32 {
                    let want = n * 1000 + i;
                    let r = c
                        .call(
                            Message::method_call("o.e", "/x", "o.e.I", "Echo")
                                .with_body(vec![Value::U32(want)]),
                            T,
                        )
                        .expect("call");
                    assert_eq!(r.body, vec![Value::U32(want)]);
                }
            })
        })
        .collect();
    for t in threads {
        t.join().expect("thread");
    }
}

#[test]
fn signals_reach_subscribers_and_can_be_cancelled() {
    let bus = FakeBus::start().expect("bus");
    let c = connect(&bus);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let id = c.on_signal(Arc::new(move |m: &Message| {
        let _ = tx.lock().expect("lock").send(m.clone());
    }));
    bus.emit(Message::signal("/s", "org.example.S", "Ping").with_body(vec![Value::str("one")]));
    let got = rx.recv_timeout(T).expect("signal");
    assert_eq!(got.member.as_deref(), Some("Ping"));
    assert_eq!(got.body, vec![Value::str("one")]);
    c.remove_signal_handler(id);
    bus.emit(Message::signal("/s", "org.example.S", "Ping"));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn incoming_method_calls_go_to_the_handler() {
    let bus = FakeBus::start().expect("bus");
    let c = connect(&bus);
    c.set_method_handler(Arc::new(|m: &Message| match m.member.as_deref() {
        Some("Add") => {
            let sum: u32 = m.body.iter().filter_map(Value::as_u32).sum();
            Reply::Return(vec![Value::U32(sum)])
        }
        Some("Fail") => Reply::Error {
            name: "org.example.Error.Nope".into(),
            message: "denied".into(),
        },
        _ => Reply::Unhandled,
    }));
    let me = c.unique_name().to_string();
    let call = |member: &str, body: Vec<Value>| {
        bus.call_client(
            &me,
            Message::method_call(&me, "/o", "org.example.I", member).with_body(body),
            T,
        )
    };
    let r = call("Add", vec![Value::U32(2), Value::U32(40)]).expect("add");
    assert_eq!(r.body, vec![Value::U32(42)]);
    match call("Fail", vec![]) {
        Err(DbusError::Remote { name, message }) => {
            assert_eq!(name, "org.example.Error.Nope");
            assert_eq!(message, "denied");
        }
        other => panic!("{other:?}"),
    }
    match call("Missing", vec![]) {
        Err(DbusError::Remote { name, .. }) => {
            assert_eq!(name, "org.freedesktop.DBus.Error.UnknownMethod");
        }
        other => panic!("{other:?}"),
    }
    // Peer.Ping is answered by the connection itself.
    let ping = bus
        .call_client(
            &me,
            Message::method_call(&me, "/", "org.freedesktop.DBus.Peer", "Ping"),
            T,
        )
        .expect("ping");
    assert!(ping.body.is_empty());
}

#[test]
fn a_panicking_handler_becomes_an_error_reply_not_a_dead_connection() {
    let bus = FakeBus::start().expect("bus");
    let c = connect(&bus);
    c.set_method_handler(Arc::new(|m: &Message| {
        if m.member.as_deref() == Some("Panic") {
            panic!("handler bug");
        }
        Reply::Return(vec![])
    }));
    let me = c.unique_name().to_string();
    let r = bus.call_client(&me, Message::method_call(&me, "/o", "a.B", "Panic"), T);
    assert!(matches!(r, Err(DbusError::Remote { .. })), "{r:?}");
    assert!(
        bus.call_client(&me, Message::method_call(&me, "/o", "a.B", "Fine"), T)
            .is_ok()
    );
}

#[test]
fn losing_the_bus_fails_pending_calls_and_marks_disconnected() {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|_| FakeReply::Ignore);
    let c = Arc::new(connect(&bus));
    let c2 = c.clone();
    let t = std::thread::spawn(move || {
        c2.call(
            Message::method_call("o.e", "/x", "o.e.I", "Hang"),
            Duration::from_secs(30),
        )
    });
    std::thread::sleep(Duration::from_millis(150));
    bus.disconnect_all();
    let r = t.join().expect("thread");
    assert!(matches!(r, Err(DbusError::Disconnected)), "{r:?}");
    let deadline = std::time::Instant::now() + T;
    while c.is_connected() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!c.is_connected());
    assert!(matches!(
        c.call(Message::method_call("o.e", "/x", "o.e.I", "Late"), T),
        Err(DbusError::Disconnected)
    ));
}

#[test]
fn dropping_the_connection_closes_the_socket() {
    let bus = FakeBus::start().expect("bus");
    let c = connect(&bus);
    let name = c.unique_name().to_string();
    assert!(bus.client_names().contains(&name));
    drop(c);
    let deadline = std::time::Instant::now() + T;
    while bus.client_names().contains(&name) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!bus.client_names().contains(&name));
}

#[test]
fn request_name_and_match_rules_reach_the_bus() {
    let bus = FakeBus::start().expect("bus");
    let c = connect(&bus);
    assert!(c.request_name("org.example.App").expect("name"));
    c.add_match("type='signal',interface='org.example.S'")
        .expect("match");
    assert_eq!(
        bus.owner_of("org.example.App").as_deref(),
        Some(c.unique_name())
    );
    let m = bus
        .wait_for(|m| m.member.as_deref() == Some("AddMatch"), T)
        .expect("addmatch");
    assert_eq!(
        m.body,
        vec![Value::str("type='signal',interface='org.example.S'")]
    );
}

#[test]
fn messages_the_client_cannot_use_are_skipped() {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| FakeReply::Return(m.body.clone()));
    let c = connect(&bus);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    c.on_signal(Arc::new(move |m: &Message| {
        let _ = tx.lock().expect("lock").send(m.body.clone());
    }));
    let signal = |body: Vec<Value>| {
        let mut m = Message::signal("/x", "org.example.I", "S").with_body(body);
        m.serial = 7;
        m.encode().expect("encode")
    };

    // A file descriptor index (`h`): the body signature is patched from `u`.
    let mut handle = signal(vec![Value::U32(5)]);
    let at = handle
        .windows(4)
        .position(|w| w == [b'g', 0, 1, b'u'])
        .expect("signature field");
    handle[at + 3] = b'h';
    bus.emit_raw(&handle);
    assert_eq!(rx.recv_timeout(T).expect("signal"), vec![Value::U32(5)]);

    // A message type nobody has defined yet.
    let mut unknown = signal(vec![]);
    unknown[1] = 9;
    bus.emit_raw(&unknown);

    // A body over this client's limit but within the specification's.
    let len = 17 * 1024 * 1024u32;
    let mut oversized = vec![b'l', 4, 0, 1];
    oversized.extend_from_slice(&len.to_le_bytes());
    oversized.extend_from_slice(&8u32.to_le_bytes());
    oversized.extend_from_slice(&0u32.to_le_bytes());
    oversized.resize(16 + len as usize, 0);
    bus.emit_raw(&oversized);

    // More values than a message may decode into.
    bus.emit_raw(&signal(vec![Value::byte_array(&vec![0; 1 << 20])]));

    let ok = c
        .call(
            Message::method_call("org.example", "/x", "org.example.I", "Echo")
                .with_body(vec![Value::U32(1)]),
            T,
        )
        .expect("still connected");
    assert_eq!(ok.body, vec![Value::U32(1)]);
    assert!(c.is_connected());
    assert!(rx.try_recv().is_err(), "nothing unusable is delivered");
}
