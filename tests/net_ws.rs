//! WebSocket client over plaintext and TLS: handshake options, masking, control frames,
//! fragmentation and close handling against in-process fake servers.
#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;

use common::*;
#[cfg(unix)]
use rusty_gui::ipc::WsConnection;
use rusty_gui::ipc::{IpcError, WsMessage, base64_encode, sha1};
#[cfg(unix)]
use rusty_gui::net::tls::TlsConfig;
use rusty_gui::net::{WsClientConfig, connect_ws};
use std::io::Write;

fn plain_config() -> WsClientConfig {
    WsClientConfig {
        allow_plain: true,
        timeout: IO_TIMEOUT,
        ..Default::default()
    }
}

/// Reads the upgrade request and answers it, optionally selecting a subprotocol.
fn upgrade(conn: &mut dyn Duplex, protocol: Option<&str>) -> String {
    let head = read_head(&mut *conn);
    let key = head_header(&head, "sec-websocket-key")
        .unwrap_or_default()
        .to_owned();
    let accept = base64_encode(&sha1(
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    ));
    let proto = protocol
        .map(|p| format!("Sec-WebSocket-Protocol: {p}\r\n"))
        .unwrap_or_default();
    let _ = write!(
        conn,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n{proto}\r\n"
    );
    let _ = conn.flush();
    head
}

fn server_frame(opcode: u8, fin: bool, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![if fin { 0x80 } else { 0 } | opcode, payload.len() as u8];
    assert!(payload.len() < 126);
    f.extend_from_slice(payload);
    f
}

/// Reads one client frame, returning (opcode, fin, masked, unmasked payload).
fn client_frame(conn: &mut dyn Duplex) -> (u8, bool, bool, Vec<u8>) {
    let mut h = [0u8; 2];
    conn.read_exact(&mut h).unwrap();
    let masked = h[1] & 0x80 != 0;
    let mut len = (h[1] & 0x7f) as usize;
    if len == 126 {
        let mut b = [0u8; 2];
        conn.read_exact(&mut b).unwrap();
        len = u16::from_be_bytes(b) as usize;
    } else if len == 127 {
        let mut b = [0u8; 8];
        conn.read_exact(&mut b).unwrap();
        len = u64::from_be_bytes(b) as usize;
    }
    let mut key = [0u8; 4];
    if masked {
        conn.read_exact(&mut key).unwrap();
    }
    let mut data = vec![0u8; len];
    conn.read_exact(&mut data).unwrap();
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= key[i % 4];
        }
    }
    (h[0] & 15, h[0] & 0x80 != 0, masked, data)
}

#[test]
fn handshake_headers_subprotocol_and_masked_echo() {
    let (tx, rx) = std::sync::mpsc::channel();
    let fake = PlainFake::start(1, move |_, s| {
        let head = upgrade(s, Some("v1.relay"));
        let _ = tx.send(head);
        let (op, fin, masked, data) = client_frame(s);
        assert!(masked && fin);
        let _ = s.write_all(&server_frame(op, true, &data));
        let (op, _, masked, data) = client_frame(s);
        assert!(masked && op == 8);
        let _ = s.write_all(&server_frame(8, true, &data));
    });
    let mut cfg = plain_config();
    cfg.headers = vec![
        ("Authorization".into(), "Bearer abc".into()),
        ("Origin".into(), "https://app.example".into()),
    ];
    cfg.protocols = vec!["v1.relay".into(), "v0".into()];
    let mut ws = connect_ws(&format!("ws://127.0.0.1:{}/v1/host?x=1", fake.port), &cfg).unwrap();
    assert_eq!(ws.subprotocol(), Some("v1.relay"));
    ws.send(&WsMessage::Text("héllo".into())).unwrap();
    assert_eq!(ws.recv().unwrap(), WsMessage::Text("héllo".into()));
    ws.send(&WsMessage::Close(Some((1000, "bye".into()))))
        .unwrap();
    assert_eq!(
        ws.recv().unwrap(),
        WsMessage::Close(Some((1000, "bye".into())))
    );
    assert!(ws.send(&WsMessage::Text("late".into())).is_err());
    fake.finish();
    let head = rx.recv().unwrap();
    assert!(head.starts_with("GET /v1/host?x=1 HTTP/1.1\r\n"), "{head}");
    assert_eq!(head_header(&head, "authorization"), Some("Bearer abc"));
    assert_eq!(head_header(&head, "origin"), Some("https://app.example"));
    assert_eq!(
        head_header(&head, "sec-websocket-protocol"),
        Some("v1.relay, v0")
    );
    assert_eq!(head_header(&head, "sec-websocket-version"), Some("13"));
}

#[test]
fn handshake_rejections() {
    let fake = PlainFake::start(3, |i, s| match i {
        // Not an upgrade at all.
        0 => {
            let _ = read_head(s);
            let _ = s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
        }
        // A subprotocol nobody offered.
        1 => {
            upgrade(s, Some("surprise"));
        }
        // A wrong accept key.
        _ => {
            let _ = read_head(s);
            let _ = s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: AAAAAAAAAAAAAAAAAAAAAAAAAAA=\r\n\r\n");
        }
    });
    let url = format!("ws://127.0.0.1:{}/", fake.port);
    for _ in 0..3 {
        let mut cfg = plain_config();
        cfg.protocols = vec!["offered".into()];
        assert!(matches!(
            connect_ws(&url, &cfg).err(),
            Some(IpcError::Protocol(_))
        ));
    }
    fake.finish();
    // Plain sockets and wrong schemes need explicit permission.
    assert!(connect_ws(&url, &WsClientConfig::default()).is_err());
    assert!(connect_ws("http://127.0.0.1:1/", &plain_config()).is_err());
    let mut cfg = plain_config();
    cfg.headers = vec![("Sec-WebSocket-Key".into(), "x".into())];
    assert!(connect_ws(&url, &cfg).is_err());
    cfg.headers = vec![("X-A".into(), "b\r\nInjected: 1".into())];
    assert!(connect_ws(&url, &cfg).is_err());
}

#[test]
fn ping_pong_and_fragment_reassembly_with_interleaved_control_frames() {
    let fake = PlainFake::start(1, |_, s| {
        upgrade(s, None);
        // "Hel" + ping + "lo, " + "world", the ping arrives between fragments.
        let _ = s.write_all(&server_frame(1, false, b"Hel"));
        let _ = s.write_all(&server_frame(9, true, b"are-you-there"));
        let _ = s.write_all(&server_frame(0, false, b"lo, "));
        let _ = s.write_all(&server_frame(0, true, b"world"));
        let (op, _, masked, data) = client_frame(s);
        assert!(masked && op == 10, "pong expected, got opcode {op}");
        assert_eq!(data, b"are-you-there");
        let _ = s.write_all(&server_frame(2, false, &[1, 2]));
        let _ = s.write_all(&server_frame(0, true, &[3]));
        // Close with a status and reason.
        let mut close = 1001u16.to_be_bytes().to_vec();
        close.extend_from_slice(b"going away");
        let _ = s.write_all(&server_frame(8, true, &close));
        let (op, _, _, data) = client_frame(s);
        assert_eq!(op, 8);
        assert_eq!(&data[..2], &1001u16.to_be_bytes());
    });
    let mut ws = connect_ws(&format!("ws://127.0.0.1:{}/", fake.port), &plain_config()).unwrap();
    // The ping is surfaced (after the automatic pong) before the reassembled message.
    assert_eq!(
        ws.recv().unwrap(),
        WsMessage::Ping(b"are-you-there".to_vec())
    );
    assert_eq!(ws.recv().unwrap(), WsMessage::Text("Hello, world".into()));
    assert_eq!(ws.recv().unwrap(), WsMessage::Binary(vec![1, 2, 3]));
    assert_eq!(
        ws.recv().unwrap(),
        WsMessage::Close(Some((1001, "going away".into())))
    );
    assert!(ws.recv().is_err());
    fake.finish();
}

#[test]
fn client_can_send_fragmented_messages_and_large_frames() {
    let big: String = "x".repeat(70_000);
    let expected = big.clone();
    let fake = PlainFake::start(1, move |_, s| {
        upgrade(s, None);
        let mut frames = vec![];
        loop {
            let (op, fin, masked, data) = client_frame(s);
            assert!(masked);
            frames.push((op, fin, data));
            if fin {
                break;
            }
        }
        let ops: Vec<(u8, bool)> = frames.iter().map(|f| (f.0, f.1)).collect();
        assert_eq!(ops, vec![(1, false), (0, false), (0, true)]);
        let joined: Vec<u8> = frames.into_iter().flat_map(|f| f.2).collect();
        assert_eq!(joined, b"fragmented!");
        // 64-bit length encoding for the large single frame.
        let (op, fin, masked, data) = client_frame(s);
        assert_eq!((op, fin, masked), (1, true, true));
        assert_eq!(data, expected.as_bytes());
    });
    let mut ws = connect_ws(&format!("ws://127.0.0.1:{}/", fake.port), &plain_config()).unwrap();
    ws.send_fragmented(&WsMessage::Text("fragmented!".into()), 4)
        .unwrap();
    ws.send(&WsMessage::Text(big)).unwrap();
    assert!(ws.send_fragmented(&WsMessage::Ping(vec![]), 4).is_err());
    fake.finish();
}

#[test]
fn protocol_violations_close_with_the_right_code() {
    let fake = PlainFake::start(2, |i, s| {
        upgrade(s, None);
        if i == 0 {
            // Reserved bit set.
            let _ = s.write_all(&[0xC1, 0]);
        } else {
            // Invalid UTF-8 in a text frame.
            let _ = s.write_all(&server_frame(1, true, &[0xff, 0xfe]));
        }
        let (op, _, _, data) = client_frame(s);
        assert_eq!(op, 8);
        let code = u16::from_be_bytes([data[0], data[1]]);
        assert_eq!(code, if i == 0 { 1002 } else { 1007 });
    });
    for _ in 0..2 {
        let mut ws =
            connect_ws(&format!("ws://127.0.0.1:{}/", fake.port), &plain_config()).unwrap();
        assert!(ws.recv().is_err());
    }
    fake.finish();
}

#[cfg(unix)]
fn tls_config(pki: &Pki) -> WsClientConfig {
    WsClientConfig {
        tls: TlsConfig::new().with_root_pem(&pki.ca_pem).unwrap(),
        timeout: IO_TIMEOUT,
        ..Default::default()
    }
}

#[cfg(unix)]
#[test]
fn wss_echo_over_tls_with_in_crate_server() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], |pipe| {
        let mut server = WsConnection::accept(pipe).expect("accept");
        loop {
            match server.recv() {
                Ok(m @ (WsMessage::Text(_) | WsMessage::Binary(_))) => server.send(&m).unwrap(),
                Ok(WsMessage::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
    });
    let mut ws = connect_ws(
        &format!("wss://localhost:{}/echo", fake.port),
        &tls_config(&pki),
    )
    .unwrap();
    ws.send(&WsMessage::Text("over tls".into())).unwrap();
    assert_eq!(ws.recv().unwrap(), WsMessage::Text("over tls".into()));
    let blob: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
    ws.send(&WsMessage::Binary(blob.clone())).unwrap();
    assert_eq!(ws.recv().unwrap(), WsMessage::Binary(blob));
    ws.send(&WsMessage::Ping(b"p".to_vec())).unwrap();
    assert_eq!(ws.recv().unwrap(), WsMessage::Pong(b"p".to_vec()));
    ws.send(&WsMessage::Close(Some((1000, String::new()))))
        .unwrap();
    assert!(matches!(
        ws.recv().unwrap(),
        WsMessage::Close(Some((1000, _)))
    ));
    fake.finish();
}

#[test]
fn wss_refuses_untrusted_servers() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], |_| {});
    let url = format!("wss://localhost:{}/", fake.port);
    assert!(
        connect_ws(
            &url,
            &WsClientConfig {
                timeout: IO_TIMEOUT,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn wss_refuses_mismatched_servers() {
    let Some(pki) = Pki::generate() else { return };
    let wrong = pki.leaf("wrong", "DNS:other.example", 2);
    let fake = TlsFake::start(&wrong, &[], |_| {});
    let url = format!("wss://localhost:{}/", fake.port);
    assert!(connect_ws(&url, &tls_config(&pki)).is_err());
}
