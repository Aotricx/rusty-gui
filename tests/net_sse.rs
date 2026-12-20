//! Server-Sent Events: parser rules and live streams over plaintext and TLS fakes.
#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;

use common::*;
use rusty_gui::ipc::IpcError;
#[cfg(unix)]
use rusty_gui::net::tls::TlsConfig;
use rusty_gui::net::{HttpsClient, Request, SseEvent, SseReader, SseStream};
use std::io::{Cursor, Write};
use std::time::Duration;

fn events(text: &str) -> Vec<SseEvent> {
    SseReader::new(Cursor::new(text.as_bytes().to_vec()))
        .collect::<Result<_, _>>()
        .unwrap()
}

fn ev(event: &str, data: &str, id: Option<&str>) -> SseEvent {
    SseEvent {
        event: event.into(),
        data: data.into(),
        id: id.map(str::to_owned),
    }
}

#[test]
fn parser_follows_the_event_stream_rules() {
    // Multi-line data, default event type, comments, optional space after the colon.
    assert_eq!(
        events(": hi\ndata: a\ndata:b\ndata\n\nevent: ping\ndata: x\n\n"),
        vec![ev("message", "a\nb\n", None), ev("ping", "x", None)]
    );
    // CRLF, bare CR and LF may be mixed, including a CR LF pair split by event boundaries.
    assert_eq!(
        events("data: 1\r\n\r\ndata: 2\r\rdata: 3\n\n"),
        vec![
            ev("message", "1", None),
            ev("message", "2", None),
            ev("message", "3", None)
        ]
    );
    // ids persist until changed; ids with NUL are ignored; retry only accepts digits.
    assert_eq!(
        events("id: 7\ndata: a\n\ndata: b\n\nid: 8\nid: 9\ndata: c\n\nid: x\0y\ndata: d\n\n"),
        vec![
            ev("message", "a", Some("7")),
            ev("message", "b", Some("7")),
            ev("message", "c", Some("9")),
            ev("message", "d", Some("9")),
        ]
    );
    // A blank event (no data) is not dispatched and resets the event type.
    assert_eq!(
        events("event: x\n\ndata: y\n\n"),
        vec![ev("message", "y", None)]
    );
    // A UTF-8 byte order mark is skipped; an unterminated trailing event is dropped.
    assert_eq!(
        events("\u{feff}data: bom\n\ndata: lost"),
        vec![ev("message", "bom", None)]
    );
    // Unknown fields and a field without a colon are ignored or treated as empty values.
    assert_eq!(events("foo: bar\ndata\n\n"), vec![ev("message", "", None)]);
}

#[test]
fn parser_tracks_retry_and_last_event_id_and_bounds_lines() {
    let mut r = SseReader::new(Cursor::new(b"retry: 2500\nid: 41\ndata: x\n\n".to_vec()));
    assert!(r.next_event().unwrap().is_some());
    assert_eq!(r.retry(), Some(Duration::from_millis(2500)));
    assert_eq!(r.last_event_id(), Some("41"));
    assert!(r.next_event().unwrap().is_none());

    let mut big = b"data: ".to_vec();
    big.extend(std::iter::repeat_n(b'x', 5 * 1024 * 1024));
    big.extend_from_slice(b"\n\n");
    assert!(SseReader::new(Cursor::new(big)).next_event().is_err());
}

#[test]
fn live_stream_delivers_events_as_they_arrive() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (seen_tx, seen_rx) = std::sync::mpsc::channel();
    let fake = PlainFake::start(1, move |_, s| {
        let head = read_head(s);
        let _ = seen_tx.send(head);
        let _ = s.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nTransfer-Encoding: chunked\r\n\r\n",
        );
        let first = "retry: 100\nid: 1\ndata: first\n\n";
        let _ = write!(s, "{:x}\r\n{first}\r\n", first.len());
        let _ = s.flush();
        let _ = rx.recv_timeout(IO_TIMEOUT);
        let second = "event: update\ndata: {\"n\":2}\n\n";
        let _ = write!(s, "{:x}\r\n{second}\r\n0\r\n\r\n", second.len());
    });
    let client = HttpsClient::new()
        .allow_plain_http(true)
        .with_timeout(IO_TIMEOUT);
    let req = Request::get(&format!("http://127.0.0.1:{}/events", fake.port))
        .unwrap()
        .with_bearer("tok");
    let mut stream = SseStream::open(&client, req, Some("0")).unwrap();
    // The first event arrives while the response is still open.
    assert_eq!(
        stream.next_event().unwrap(),
        Some(ev("message", "first", Some("1")))
    );
    assert_eq!(stream.last_event_id(), Some("1"));
    assert_eq!(stream.retry(), Some(Duration::from_millis(100)));
    tx.send(()).unwrap();
    assert_eq!(
        stream.next_event().unwrap(),
        Some(ev("update", "{\"n\":2}", Some("1")))
    );
    assert_eq!(stream.next_event().unwrap(), None);
    let head = seen_rx.recv().unwrap();
    assert_eq!(head_header(&head, "accept"), Some("text/event-stream"));
    assert_eq!(head_header(&head, "last-event-id"), Some("0"));
    assert_eq!(head_header(&head, "authorization"), Some("Bearer tok"));
    fake.finish();
}

#[test]
fn wrong_status_or_content_type_is_refused() {
    let fake = PlainFake::start(2, |i, s| {
        let _ = read_head(s);
        if i == 0 {
            let _ = s.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n");
        } else {
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 0\r\n\r\n",
            );
        }
    });
    let client = HttpsClient::new()
        .allow_plain_http(true)
        .with_timeout(IO_TIMEOUT);
    for _ in 0..2 {
        let req = Request::get(&format!("http://127.0.0.1:{}/", fake.port)).unwrap();
        let err = SseStream::open(&client, req, None).err().expect("refused");
        assert!(matches!(err, IpcError::Protocol(_)), "{err:?}");
    }
    fake.finish();
}

#[test]
fn idle_timeout_surfaces_as_an_error() {
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_head(s);
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
        std::thread::sleep(Duration::from_millis(1500));
    });
    let client = HttpsClient::new()
        .allow_plain_http(true)
        .with_timeout(Duration::from_millis(300));
    let req = Request::get(&format!("http://127.0.0.1:{}/", fake.port)).unwrap();
    let mut stream = SseStream::open(&client, req, None).unwrap();
    let err = stream.next_event().unwrap_err();
    assert!(
        matches!(
            err.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ),
        "{err:?}"
    );
    fake.finish();
}

#[test]
fn event_stream_rejects_untrusted_servers() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], |_| {});
    let client = HttpsClient::new().with_timeout(IO_TIMEOUT);
    let req = Request::get(&format!("https://localhost:{}/", fake.port)).unwrap();
    assert!(matches!(
        SseStream::open(&client, req, None),
        Err(IpcError::Io(_))
    ));
}

#[cfg(unix)]
#[test]
fn event_stream_over_tls_until_close() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], |pipe| {
        let _ = read_head(pipe);
        // No framing at all: the body runs until the server closes the connection.
        let _ = pipe.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: over tls\n\n",
        );
        pipe.close();
    });
    let client = HttpsClient::new()
        .with_tls(TlsConfig::new().with_root_pem(&pki.ca_pem).unwrap())
        .with_timeout(IO_TIMEOUT);
    let req = Request::get(&format!("https://localhost:{}/", fake.port)).unwrap();
    let mut stream = SseStream::open(&client, req, None).unwrap();
    assert_eq!(
        stream.next_event().unwrap(),
        Some(ev("message", "over tls", None))
    );
    assert_eq!(stream.next_event().unwrap(), None);
    fake.finish();
}
