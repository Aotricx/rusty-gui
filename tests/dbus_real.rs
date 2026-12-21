//! The client against a real `dbus-daemon` (private instance; skipped when not installed).

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

mod support_bus;

use rusty_gui::platform::dbus::{Connection, DbusError, Message, Reply, Value};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;
use support_bus::{PrivateBus, busctl};

const T: Duration = Duration::from_secs(5);

macro_rules! bus_or_skip {
    () => {
        match PrivateBus::start() {
            Some(b) => b,
            None => {
                eprintln!("dbus-daemon not available; skipping");
                return;
            }
        }
    };
}

#[test]
fn hello_names_signals_and_errors_work_on_a_real_daemon() {
    let bus = bus_or_skip!();
    let a = Connection::connect_address(&bus.address).expect("connect");
    assert!(a.unique_name().starts_with(':'));

    assert!(a.request_name("org.rustygui.TestA").expect("own name"));
    let owner = a
        .call_method(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            vec![Value::str("org.rustygui.TestA")],
            T,
        )
        .expect("owner");
    assert_eq!(owner.body, vec![Value::str(a.unique_name())]);

    // A signal the daemon itself emits when another name appears.
    a.add_match("type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged'")
        .expect("match");
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    a.on_signal(Arc::new(move |m: &Message| {
        if m.member.as_deref() == Some("NameOwnerChanged") {
            let _ = tx.lock().expect("lock").send(m.body.clone());
        }
    }));
    let b = Connection::connect_address(&bus.address).expect("connect b");
    assert!(b.request_name("org.rustygui.TestB").expect("name b"));
    loop {
        let body = rx.recv_timeout(T).expect("NameOwnerChanged");
        if body.first().and_then(Value::as_str) == Some("org.rustygui.TestB") {
            assert_eq!(body[1], Value::str(""));
            assert_eq!(body[2], Value::str(b.unique_name()));
            break;
        }
    }

    match a.call_method("org.rustygui.Nobody", "/x", "org.example.I", "M", vec![], T) {
        Err(DbusError::Remote { name, .. }) => {
            assert_eq!(name, "org.freedesktop.DBus.Error.ServiceUnknown");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_clients_exchange_rich_values_through_the_daemon() {
    let bus = bus_or_skip!();
    let server = Connection::connect_address(&bus.address).expect("server");
    server.request_name("org.rustygui.Rich").expect("name");
    server.set_method_handler(Arc::new(|m: &Message| match m.member.as_deref() {
        Some("Mirror") => Reply::Return(m.body.clone()),
        Some("Props") => Reply::Return(vec![Value::props(vec![
            ("Name", Value::str("tray")),
            ("Count", Value::U32(3)),
            (
                "Pixels",
                Value::array(
                    "(iiay)",
                    vec![Value::Struct(vec![
                        Value::I32(2),
                        Value::I32(1),
                        Value::byte_array(&[1, 2, 3, 4, 5, 6, 7, 8]),
                    ])],
                ),
            ),
        ])]),
        _ => Reply::Unhandled,
    }));

    let client = Connection::connect_address(&bus.address).expect("client");
    let body = vec![
        Value::str("héllo"),
        Value::array("s", vec![Value::str("a"), Value::str("b")]),
        Value::dict("s", "s", vec![(Value::str("k"), Value::str("v"))]),
        Value::variant(Value::U64(u64::MAX)),
        Value::Struct(vec![Value::Byte(1), Value::F64(0.5), Value::Bool(true)]),
        Value::I64(i64::MIN),
    ];
    let r = client
        .call_method(
            "org.rustygui.Rich",
            "/r",
            "org.rustygui.I",
            "Mirror",
            body.clone(),
            T,
        )
        .expect("mirror");
    assert_eq!(r.body, body);

    // Independent decoder: busctl must understand what we marshal and what we reply.
    let Some(out) = busctl(
        &bus,
        &["call", "org.rustygui.Rich", "/r", "org.rustygui.I", "Props"],
    ) else {
        return;
    };
    eprintln!("busctl Props -> {out}");
    if out.contains("not found") {
        return;
    }
    assert!(out.starts_with("a{sv}"), "{out}");
    assert!(out.contains("\"Name\" s \"tray\""), "{out}");
    assert!(out.contains("\"Count\" u 3"), "{out}");
    assert!(out.contains("a(iiay)"), "{out}");
    let out = busctl(
        &bus,
        &[
            "call",
            "org.rustygui.Rich",
            "/r",
            "org.rustygui.I",
            "Mirror",
            "sas",
            "hi",
            "2",
            "x",
            "y",
        ],
    )
    .expect("busctl");
    assert!(out.contains("\"hi\" 2 \"x\" \"y\""), "{out}");
}
