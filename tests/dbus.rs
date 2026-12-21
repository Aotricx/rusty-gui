//! D-Bus wire protocol: marshalling, golden vectors, auth, fuzz resilience, connection.
#![cfg(unix)]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use rusty_gui::platform::atspi_bus::*;
use std::os::unix::net::UnixStream;
use std::time::Duration;

fn roundtrip(v: &Value) -> Value {
    let mut w = Writer::new();
    w.write_value(v).expect("write");
    let mut r = Reader::new(&w.buf, false);
    let out = r.read_value(&v.type_of()).expect("read");
    assert_eq!(r.remaining(), 0, "{v:?}");
    out
}

#[test]
fn basic_types_round_trip() {
    let values = [
        Value::Byte(0xAB),
        Value::Bool(true),
        Value::Bool(false),
        Value::Int16(-2),
        Value::UInt16(65535),
        Value::Int32(i32::MIN),
        Value::UInt32(u32::MAX),
        Value::Int64(i64::MIN),
        Value::UInt64(u64::MAX),
        Value::Double(-1.5e300),
        Value::string("héllo ✓"),
        Value::path("/org/a11y/atspi/accessible/root"),
        Value::Signature("a{sv}".into()),
        Value::UnixFd(3),
        Value::variant(Value::variant(Value::UInt32(7))),
        Value::object_ref(":1.42", "/org/a11y/atspi/accessible/1"),
        Value::string_array(["a", "bc"]),
        Value::Array(Type::Int32, vec![]),
        Value::dict(
            Type::String,
            Type::Variant,
            vec![(Value::string("k"), Value::variant(Value::Double(2.0)))],
        ),
    ];
    for v in &values {
        assert_eq!(&roundtrip(v), v);
    }
}

#[test]
fn alignment_rules() {
    // byte then u32: 3 pad bytes. byte then u64: 7 pad bytes.
    let mut w = Writer::new();
    w.write_value(&Value::Byte(1)).unwrap_or_default();
    w.write_value(&Value::UInt32(2)).unwrap_or_default();
    assert_eq!(w.buf, [1, 0, 0, 0, 2, 0, 0, 0]);
    let mut w = Writer::new();
    w.write_u8(1);
    w.write_u64(2);
    assert_eq!(w.buf.len(), 16);
    // Empty array of 8-aligned elements still pads after the length.
    let mut w = Writer::new();
    w.write_value(&Value::Array(Type::Struct(vec![Type::Byte]), vec![]))
        .unwrap_or_default();
    assert_eq!(w.buf, [0, 0, 0, 0, 0, 0, 0, 0]);
    // Struct aligns to 8 even when it begins with a byte.
    let mut w = Writer::new();
    w.write_u8(9);
    w.write_value(&Value::Struct(vec![Value::Byte(1), Value::UInt32(2)]))
        .unwrap_or_default();
    assert_eq!(w.buf, [9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0]);
    // Variant signature is not padded, payload is.
    let mut w = Writer::new();
    w.write_value(&Value::variant(Value::UInt32(5)))
        .unwrap_or_default();
    assert_eq!(w.buf, [1, b'u', 0, 0, 5, 0, 0, 0]);
}

#[test]
fn big_endian_reader() {
    let bytes = [0, 0, 1, 0, 0x12, 0x34];
    let mut r = Reader::new(&bytes, true);
    assert_eq!(r.read_u32().ok(), Some(256));
    assert_eq!(r.read_u16().ok(), Some(0x1234));
}

#[test]
fn signature_parsing() {
    assert!(parse_signature("a(sa(so)ssiiassu)").is_ok());
    assert!(parse_signature("a{sv}a{ss}").is_ok());
    for bad in [
        "a",
        "(",
        "()",
        "{sv}",
        "a{vs}",
        "a{s}",
        "a{sss}",
        "z",
        "(s",
        "ai)",
        &"a".repeat(40),
    ] {
        assert!(parse_signature(bad).is_err(), "{bad}");
    }
    assert!(parse_signature(&"s".repeat(256)).is_err());
    assert_eq!(
        Type::parse("a{sv}").map(|t| t.signature()).ok().as_deref(),
        Some("a{sv}")
    );
}

#[test]
fn rejects_invalid_values() {
    let mut w = Writer::new();
    assert!(w.write_value(&Value::path("no-slash")).is_err());
    assert!(w.write_value(&Value::path("/a//b")).is_err());
    assert!(w.write_value(&Value::string("nul\0inside")).is_err());
    assert!(
        w.write_value(&Value::Array(Type::Int32, vec![Value::Byte(1)]))
            .is_err()
    );
    assert!(w.write_value(&Value::Struct(vec![])).is_err());
}

#[test]
fn golden_method_call_bytes() {
    let mut m = Message::method_call(None, "/", None, "M");
    m.serial = 1;
    let expected: Vec<u8> = vec![
        0x6c, 0x01, 0x00, 0x01, 0, 0, 0, 0, 1, 0, 0, 0, 0x1a, 0, 0, 0, // fixed header
        0x01, 0x01, b'o', 0, 1, 0, 0, 0, b'/', 0, 0, 0, 0, 0, 0, 0, // PATH, padded
        0x03, 0x01, b's', 0, 1, 0, 0, 0, b'M', 0, 0, 0, 0, 0, 0, 0, // MEMBER, padded
    ];
    // The last field's trailing pad belongs to the header, so only 6 bytes follow its start.
    assert_eq!(m.encode().ok(), Some(expected));
}

#[test]
fn golden_hello_and_reply() {
    let mut hello = Message::method_call(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "Hello",
    );
    hello.serial = 1;
    let bytes = hello.encode().expect("encode");
    assert_eq!(&bytes[..4], &[0x6c, 1, 0, 1]);
    assert_eq!(bytes.len() % 8, 0);
    assert_eq!(Message::decode(&bytes).ok(), Some(hello));
    // A reply carrying the unique name in the body.
    let mut call = Message::method_call(None, "/", None, "x");
    call.serial = 9;
    call.sender = Some(":1.7".into());
    let mut reply = Message::method_return(&call, vec![Value::string(":1.99")]);
    reply.serial = 3;
    reply.sender = Some("org.freedesktop.DBus".into());
    let decoded = Message::decode(&reply.encode().expect("enc")).expect("dec");
    assert_eq!(decoded.reply_serial, Some(9));
    assert_eq!(decoded.destination.as_deref(), Some(":1.7"));
    assert_eq!(decoded.body, vec![Value::string(":1.99")]);
}

fn atspi_child_array() -> Message {
    let mut m = Message::method_call(
        Some(":1.5"),
        "/org/a11y/atspi/accessible/root",
        Some("org.a11y.atspi.Accessible"),
        "GetChildren",
    );
    m.serial = 4;
    let mut r = Message::method_return(
        &m,
        vec![Value::Array(
            Type::Struct(vec![Type::String, Type::ObjectPath]),
            vec![
                Value::object_ref(":1.5", "/org/a11y/atspi/accessible/1"),
                Value::object_ref(":1.5", "/org/a11y/atspi/accessible/2"),
            ],
        )],
    );
    r.serial = 5;
    r
}

#[test]
fn golden_atspi_get_children_reply_layout() {
    let bytes = atspi_child_array().encode().expect("encode");
    // Body starts after the 8-aligned header; first the array byte length, then padding to 8,
    // then two (so) structs.
    let fields_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let body = 16 + fields_len.div_ceil(8) * 8;
    let arr_len = u32::from_le_bytes([
        bytes[body],
        bytes[body + 1],
        bytes[body + 2],
        bytes[body + 3],
    ]) as usize;
    // each struct: u32 len(4) + ":1.5\0"(5) = 9, pad to 12, u32 len 4 -> 16, "/org/a11y/atspi/accessible/1\0" = 4+29
    let one = 4 + 5 + 3 + 4 + 29;
    assert_eq!(arr_len, one + (8 - one % 8) % 8 + one);
    assert_eq!(
        &bytes[body + 4..body + 8],
        &[0; 4],
        "pad to 8 before first struct"
    );
    assert_eq!(Message::decode(&bytes).ok(), Some(atspi_child_array()));
}

#[test]
fn signal_with_variant_body_round_trips() {
    let mut s = Message::signal(
        "/org/a11y/atspi/accessible/3",
        "org.a11y.atspi.Event.Object",
        "StateChanged",
    )
    .with_body(vec![
        Value::string("focused"),
        Value::Int32(1),
        Value::Int32(0),
        Value::variant(Value::Int32(0)),
        Value::dict(Type::String, Type::Variant, vec![]),
    ]);
    s.serial = 12;
    s.sender = Some(":1.5".into());
    assert_eq!(s.body_signature(), "siiva{sv}");
    let back = Message::decode(&s.encode().expect("enc")).expect("dec");
    assert_eq!(back, s);
}

#[test]
fn serial_zero_and_missing_fields_rejected() {
    let m = Message::method_call(None, "/", None, "M");
    assert!(m.encode().is_err());
    let mut bad = Message::signal("/", "a.b", "C");
    bad.serial = 1;
    bad.interface = None;
    assert!(bad.encode().is_err());
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn malformed_input_never_panics() {
    let seed = atspi_child_array().encode().expect("encode");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..4000 {
        let mut data = seed.clone();
        for _ in 0..(1 + rng.next() % 6) {
            let i = (rng.next() as usize) % data.len();
            data[i] = rng.next() as u8;
        }
        if rng.next() % 4 == 0 {
            data.truncate((rng.next() as usize) % data.len());
        }
        let _ = Message::frame_len(&data);
        let _ = Message::decode(&data);
        let types = parse_signature("a(sa{sv}ai)vgs").unwrap_or_default();
        let mut r = Reader::new(&data, rng.next() % 2 == 0);
        let _ = r.read_values(&types);
    }
    // Pure random garbage and hostile lengths.
    for _ in 0..2000 {
        let len = (rng.next() % 96) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let _ = Message::decode(&data);
        let _ = parse_signature(&String::from_utf8_lossy(&data));
    }
    let mut huge = vec![b'l', 1, 0, 1];
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    huge.extend_from_slice(&1u32.to_le_bytes());
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(Message::frame_len(&huge).is_err());
    // Array length claiming more than the buffer.
    let mut r = Reader::new(&[0xff, 0xff, 0xff, 0x03, 0], false);
    assert!(r.read_value(&Type::parse("ai").expect("ty")).is_err());
}

#[test]
fn address_parsing() {
    let a = Address::parse("unix:path=/run/user/1000/bus,guid=abc").expect("parse");
    assert_eq!(a.target, UnixTarget::Path("/run/user/1000/bus".into()));
    assert_eq!(a.guid.as_deref(), Some("abc"));
    let a = Address::parse("unix:abstract=/tmp/dbus-X%20Y").expect("parse");
    assert_eq!(a.target, UnixTarget::Abstract(b"/tmp/dbus-X Y".to_vec()));
    assert!(Address::parse("tcp:host=x,port=1").is_err());
    assert!(Address::parse("unix:").is_err());
    assert!(Address::parse("unix:path=/a,abstract=b").is_err());
    assert!(Address::parse("unix:path=%zz").is_err());
    let list = parse_address_list("tcp:host=x;unix:path=/a;unix:path=/b").expect("list");
    assert_eq!(list.len(), 2);
    assert!(parse_address_list("tcp:host=x").is_err());
}

#[test]
fn sasl_transcript() {
    let uid = 1000;
    let mut client = ClientAuth::new(uid);
    // "1000" hex-encoded is 31303030.
    assert_eq!(client.start(), b"\0AUTH EXTERNAL 31303030\r\n".to_vec());
    let mut server = ServerAuth::new(uid, "0123456789abcdef");
    server.credentials_byte(0).expect("nul");
    let reply = server.feed("AUTH EXTERNAL 31303030").expect("auth");
    assert_eq!(
        reply,
        AuthProgress::Send(b"OK 0123456789abcdef\r\n".to_vec())
    );
    let done = client.feed("OK 0123456789abcdef").expect("ok");
    assert_eq!(
        done,
        AuthProgress::Done(b"BEGIN\r\n".to_vec(), "0123456789abcdef".into())
    );
    assert!(matches!(server.feed("BEGIN"), Ok(AuthProgress::Done(..))));
    // Wrong uid is rejected; client surfaces the rejection.
    let mut server = ServerAuth::new(uid, "g");
    server.credentials_byte(0).expect("nul");
    assert_eq!(
        server.feed("AUTH EXTERNAL 31303031").ok(),
        Some(AuthProgress::Send(b"REJECTED EXTERNAL\r\n".to_vec()))
    );
    assert!(client.feed("REJECTED EXTERNAL").is_err());
    assert!(ServerAuth::new(1, "g").feed("AUTH EXTERNAL 31").is_err());
    assert_eq!(
        hex_decode(&hex_encode(b"\x00\xffA")),
        Some(vec![0, 255, 65])
    );
    assert_eq!(hex_decode("abc"), None);
}

/// Minimal bus daemon over a socketpair: performs auth and answers `Hello`.
fn serve_auth_and_hello(mut s: UnixStream) {
    use std::io::{Read, Write};
    let mut auth = ServerAuth::new(current_uid(), "feedface");
    let mut buf = Vec::new();
    let mut first = [0u8; 1];
    s.read_exact(&mut first).expect("nul");
    auth.credentials_byte(first[0]).expect("cred");
    loop {
        let mut b = [0u8; 1];
        s.read_exact(&mut b).expect("read");
        buf.push(b[0]);
        if buf.ends_with(b"\r\n") {
            let line = String::from_utf8_lossy(&buf[..buf.len() - 2]).into_owned();
            buf.clear();
            match auth.feed(&line).expect("feed") {
                AuthProgress::Send(out) => s.write_all(&out).expect("w"),
                AuthProgress::Done(..) => break,
            }
        }
    }
    let mut hdr = [0u8; 16];
    s.read_exact(&mut hdr).expect("hdr");
    let total = Message::frame_len(&hdr).expect("len").expect("some");
    let mut rest = vec![0u8; total - 16];
    s.read_exact(&mut rest).expect("rest");
    let mut all = hdr.to_vec();
    all.extend(rest);
    let call = Message::decode(&all).expect("decode");
    assert!(call.is_call("org.freedesktop.DBus", "Hello"));
    let mut reply = Message::method_return(&call, vec![Value::string(":1.77")]);
    reply.serial = 1;
    s.write_all(&reply.encode().expect("enc")).expect("w");
}

#[test]
fn connection_authenticates_and_says_hello() {
    let (client, server) = UnixStream::pair().expect("pair");
    let t = std::thread::spawn(move || serve_auth_and_hello(server));
    let mut conn = Connection::from_stream(client, Duration::from_secs(5)).expect("auth");
    assert_eq!(conn.guid(), "feedface");
    assert_eq!(conn.hello(Duration::from_secs(5)).expect("hello"), ":1.77");
    assert_eq!(conn.unique_name(), Some(":1.77"));
    t.join().expect("server");
    assert!(matches!(conn.pump(), Err(Error::Disconnected)));
}

#[test]
fn connection_is_nonblocking_and_buffers_partial_messages() {
    use std::io::Write;
    let (a, mut b) = UnixStream::pair().expect("pair");
    let mut conn = Connection::from_authenticated(a).expect("conn");
    assert!(conn.pump().is_ok(), "no data is not an error");
    assert!(conn.next_message().is_none());
    let mut m = Message::signal("/", "a.b", "C").with_body(vec![Value::string("x")]);
    m.serial = 2;
    let bytes = m.encode().expect("enc");
    b.write_all(&bytes[..10]).expect("w");
    conn.pump().expect("pump");
    assert!(conn.next_message().is_none());
    b.write_all(&bytes[10..]).expect("w");
    b.write_all(&bytes).expect("w");
    conn.pump().expect("pump");
    assert_eq!(conn.next_message(), Some(m.clone()));
    assert_eq!(conn.next_message(), Some(m));
    // Serials increase and skip zero.
    assert_eq!(conn.allocate_serial(), 1);
    assert_eq!(conn.allocate_serial(), 2);
}

struct Props;
impl PropertySource for Props {
    fn get_property(&self, _p: &str, i: &str, n: &str) -> Option<Value> {
        (i == "x.I" && n == "P").then_some(Value::UInt32(5))
    }
    fn all_properties(&self, _p: &str, i: &str) -> Option<Vec<(String, Value)>> {
        (i == "x.I").then(|| vec![("P".into(), Value::UInt32(5))])
    }
}

#[test]
fn properties_peer_and_introspection() {
    let mut call = Message::method_call(None, "/o", Some("org.freedesktop.DBus.Properties"), "Get")
        .with_body(properties_get("x.I", "P"));
    call.serial = 1;
    let r = handle_properties(&call, &mut Props).expect("reply");
    assert_eq!(r.body, vec![Value::variant(Value::UInt32(5))]);
    call.body = properties_get("x.I", "Nope");
    let r = handle_properties(&call, &mut Props).expect("reply");
    assert_eq!(r.error_name.as_deref(), Some(errors::UNKNOWN_PROPERTY));
    call.member = Some("GetAll".into());
    call.body = properties_get_all("x.I");
    let r = handle_properties(&call, &mut Props).expect("reply");
    assert_eq!(r.body_signature(), "a{sv}");
    call.member = Some("Set".into());
    call.body = properties_set("x.I", "P", Value::UInt32(1));
    let r = handle_properties(&call, &mut Props).expect("reply");
    assert_eq!(r.error_name.as_deref(), Some(errors::PROPERTY_READ_ONLY));
    call.member = Some("Get".into());
    call.body = vec![];
    assert_eq!(
        handle_properties(&call, &mut Props)
            .and_then(|r| r.error_name)
            .as_deref(),
        Some(errors::INVALID_ARGS)
    );
    let mut ping = Message::method_call(None, "/", Some("org.freedesktop.DBus.Peer"), "Ping");
    ping.serial = 2;
    assert!(handle_peer(&ping).is_some());
    let xml = introspect_xml(
        &[InterfaceInfo {
            name: "x.I",
            methods: vec![MethodInfo {
                name: "M",
                args: vec![("out", "r", "i")],
            }],
            signals: vec![],
            properties: vec![PropertyInfo {
                name: "P",
                signature: "u",
                access: "read",
            }],
        }],
        &["child".to_owned()],
    );
    assert!(xml.contains("<interface name=\"x.I\">") && xml.contains("<node name=\"child\"/>"));
    assert!(xml.contains("org.freedesktop.DBus.Introspectable"));
    let mut intro = Message::method_call(
        None,
        "/",
        Some("org.freedesktop.DBus.Introspectable"),
        "Introspect",
    );
    intro.serial = 3;
    assert!(introspect_call(&intro, &xml).is_some());
}
