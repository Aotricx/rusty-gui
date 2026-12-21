//! D-Bus wire format: marshalling, framing and address parsing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::dbus::{
    Message, MessageType, Value, WireError, parse_address, valid_object_path,
};

fn hello() -> Message {
    let mut m = Message::method_call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "Hello",
    );
    m.serial = 1;
    m
}

#[test]
fn hello_matches_the_canonical_libdbus_bytes() {
    let bytes = hello().encode().expect("encode");
    // endian, METHOD_CALL, flags, version, body length, serial, header-fields length.
    assert_eq!(
        &bytes[..16],
        &[b'l', 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 110, 0, 0, 0]
    );
    // PATH field: code 1, signature "o", then the length-prefixed path.
    assert_eq!(&bytes[16..20], &[1, 1, b'o', 0]);
    assert_eq!(&bytes[20..24], &21u32.to_le_bytes());
    assert_eq!(&bytes[24..45], b"/org/freedesktop/DBus");
    assert_eq!(bytes.len(), 128, "header padded to 8, empty body");
    assert_eq!(Message::frame_len(&bytes[..16]).expect("len"), 128);
}

#[test]
fn messages_round_trip_every_type() {
    let body = vec![
        Value::Byte(7),
        Value::Bool(true),
        Value::I16(-2),
        Value::U16(65535),
        Value::I32(-5),
        Value::U32(9),
        Value::I64(-1 << 40),
        Value::U64(1 << 50),
        Value::F64(1.5),
        Value::str("héllo"),
        Value::path("/a/b"),
        Value::sig("a{sv}"),
        Value::variant(Value::str("in a variant")),
        Value::array("i", vec![Value::I32(1), Value::I32(2), Value::I32(3)]),
        Value::array("s", vec![]),
        Value::Struct(vec![
            Value::U32(1),
            Value::str("x"),
            Value::byte_array(&[1, 2, 3]),
        ]),
        Value::dict(
            "s",
            "v",
            vec![
                (Value::str("a"), Value::variant(Value::U32(1))),
                (Value::str("b"), Value::variant(Value::Bool(false))),
            ],
        ),
        Value::array(
            "(iiay)",
            vec![Value::Struct(vec![
                Value::I32(1),
                Value::I32(2),
                Value::byte_array(&[0, 255]),
            ])],
        ),
    ];
    let mut m = Message::signal("/x", "org.example.I", "Changed").with_body(body.clone());
    m.serial = 42;
    m.destination = Some("org.example.Dest".into());
    m.sender = Some(":1.7".into());
    let bytes = m.encode().expect("encode");
    assert_eq!(bytes.len(), Message::frame_len(&bytes[..16]).expect("len"));
    let (back, used) = Message::decode(&bytes).expect("decode");
    assert_eq!(used, bytes.len());
    assert_eq!(back.kind, MessageType::Signal);
    assert_eq!(back.serial, 42);
    assert_eq!(back.path.as_deref(), Some("/x"));
    assert_eq!(back.interface.as_deref(), Some("org.example.I"));
    assert_eq!(back.member.as_deref(), Some("Changed"));
    assert_eq!(back.destination.as_deref(), Some("org.example.Dest"));
    assert_eq!(back.sender.as_deref(), Some(":1.7"));
    assert_eq!(back.body, body);
    assert!(back.body_signature().starts_with("ybnqiuxtdsogvai"));
}

#[test]
fn replies_and_errors_carry_reply_serials() {
    let call = {
        let mut c = hello();
        c.serial = 9;
        c.sender = Some(":1.3".into());
        c
    };
    let ok = Message::method_return(&call, vec![Value::str(":1.3")]);
    assert_eq!(ok.reply_serial, Some(9));
    assert_eq!(ok.destination.as_deref(), Some(":1.3"));
    let err = Message::error_reply(&call, "org.example.Failed", "nope");
    assert_eq!(err.kind, MessageType::Error);
    assert_eq!(err.error_name.as_deref(), Some("org.example.Failed"));
    assert_eq!(err.body, vec![Value::str("nope")]);
    let mut e = err;
    e.serial = 3;
    let (back, _) = Message::decode(&e.encode().expect("enc")).expect("dec");
    assert_eq!(back.reply_serial, Some(9));
}

#[test]
fn big_endian_messages_decode() {
    // method return, serial 2, reply serial 1, body "ok" -- hand marshalled big endian.
    let mut b: Vec<u8> = vec![b'B', 2, 0, 1];
    b.extend_from_slice(&7u32.to_be_bytes()); // body: u32 len 2 + "ok\0"
    b.extend_from_slice(&2u32.to_be_bytes()); // serial
    // fields: REPLY_SERIAL (5, "u", 1) and SIGNATURE (8, "g", "s")
    let mut fields: Vec<u8> = vec![5, 1, b'u', 0];
    fields.extend_from_slice(&1u32.to_be_bytes());
    fields.extend_from_slice(&[8, 1, b'g', 0, 1, b's', 0]);
    b.extend_from_slice(&(fields.len() as u32).to_be_bytes());
    b.extend_from_slice(&fields);
    while b.len() % 8 != 0 {
        b.push(0);
    }
    b.extend_from_slice(&2u32.to_be_bytes());
    b.extend_from_slice(b"ok\0");
    let (m, used) = Message::decode(&b).expect("decode");
    assert_eq!(used, b.len());
    assert_eq!(m.kind, MessageType::MethodReturn);
    assert_eq!(m.reply_serial, Some(1));
    assert_eq!(m.body, vec![Value::str("ok")]);
}

#[test]
fn malformed_input_is_an_error_never_a_panic() {
    let good = {
        let mut m = Message::signal("/x", "a.b", "C").with_body(vec![
            Value::str("hello"),
            Value::array("u", vec![Value::U32(1)]),
        ]);
        m.serial = 1;
        m.encode().expect("enc")
    };
    // Every truncation and every single-byte corruption must be handled gracefully.
    for cut in 0..good.len() {
        assert!(Message::decode(&good[..cut]).is_err(), "cut {cut}");
    }
    for i in 0..good.len() {
        for flip in [0x00u8, 0xff, 0x80, 0x01] {
            let mut bad = good.clone();
            bad[i] ^= flip;
            let _ = Message::decode(&bad);
        }
    }
    // Absurd array lengths are bounded rather than allocated.
    let mut huge = good.clone();
    let n = huge.len();
    huge[n - 8..n - 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Message::decode(&huge).is_err());
    assert!(matches!(
        Message::frame_len(&[0u8; 16]),
        Err(WireError::BadMessage(_))
    ));
}

#[test]
fn invalid_values_are_refused_when_encoding() {
    let mut m = Message::method_call("a.b", "not a path", "a.b", "M");
    m.serial = 1;
    assert!(m.encode().is_err());
    let mut m =
        Message::method_call("a.b", "/p", "a.b", "M").with_body(vec![Value::str("nul\0byte")]);
    m.serial = 1;
    assert!(m.encode().is_err());
    let mut m = Message::method_call("a.b", "/p", "a.b", "M")
        .with_body(vec![Value::array("i", vec![Value::str("wrong")])]);
    m.serial = 1;
    assert!(m.encode().is_err());
    assert!(valid_object_path("/"));
    assert!(valid_object_path("/org/x_1"));
    assert!(!valid_object_path(""));
    assert!(!valid_object_path("/a//b"));
    assert!(!valid_object_path("/a/"));
    assert!(!valid_object_path("a/b"));
}

#[test]
fn bus_addresses_parse_with_escapes_and_alternatives() {
    use rusty_gui::platform::dbus::BusAddress;
    let a = parse_address("unix:path=/run/user/1000/bus,guid=abc;unix:abstract=/tmp/dbus-x");
    assert_eq!(
        a,
        vec![
            BusAddress::Path("/run/user/1000/bus".into()),
            BusAddress::Abstract("/tmp/dbus-x".into())
        ]
    );
    assert_eq!(
        parse_address("unix:path=/tmp/a%20b%2fc"),
        vec![BusAddress::Path("/tmp/a b/c".into())]
    );
    assert!(parse_address("tcp:host=localhost,port=1").is_empty());
    assert!(parse_address("").is_empty());
}

#[test]
fn a_byte_array_counts_one_value_per_byte() {
    let decode = |len: usize| {
        let mut m = Message::signal("/x", "org.example.I", "S")
            .with_body(vec![Value::byte_array(&vec![0; len])]);
        m.serial = 1;
        Message::decode(&m.encode().expect("encode")).map(drop)
    };
    assert_eq!(decode(1 << 19), Ok(()));
    assert_eq!(decode(1 << 20), Err(WireError::TooLarge));
}
