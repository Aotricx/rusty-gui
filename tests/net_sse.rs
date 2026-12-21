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
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    let client = HttpsClient::new().with_timeout(IO_TIMEOUT);
    let req = Request::get(&format!("https://localhost:{}/", fake.port)).unwrap();
    assert_certificate_rejected(SseStream::open(&client, req, None));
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

/// Yields the chunks in turn; `None` is a read that times out.
struct Script(std::collections::VecDeque<Option<&'static [u8]>>);

impl std::io::Read for Script {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.pop_front() {
            Some(Some(bytes)) => {
                buf[..bytes.len()].copy_from_slice(bytes);
                Ok(bytes.len())
            }
            Some(None) => Err(std::io::ErrorKind::TimedOut.into()),
            None => Ok(0),
        }
    }
}

#[test]
fn a_timeout_mid_event_loses_nothing() {
    let mut reader = SseReader::new(Script(
        [
            Some(&b"event: up\ndata: one\nda"[..]),
            None,
            Some(&b"ta: tw"[..]),
            None,
            Some(&b"o\n\n"[..]),
        ]
        .into(),
    ));
    for _ in 0..2 {
        assert_eq!(
            reader.next_event().unwrap_err().kind(),
            std::io::ErrorKind::TimedOut
        );
    }
    assert_eq!(
        reader.next_event().unwrap(),
        Some(ev("up", "one\ntwo", None))
    );
    assert_eq!(reader.next_event().unwrap(), None);
}

#[test]
fn unusable_ids_and_retry_hints_are_contained() {
    let long = "x".repeat(2000);
    let text = format!("id: good\nid: a\u{1}b\nid: {long}\nretry: 0\ndata: d\n\n");
    let mut reader = SseReader::new(Cursor::new(text.into_bytes()));
    reader.next_event().unwrap();
    assert_eq!(reader.last_event_id(), Some("good"));
    assert_eq!(reader.retry(), Some(Duration::from_millis(100)));
    let mut reader = SseReader::new(Cursor::new(
        b"retry: 99999999999999999999999\ndata: d\n\n".to_vec(),
    ));
    reader.next_event().unwrap();
    assert_eq!(reader.retry(), Some(Duration::from_secs(300)));
}

#[test]
fn a_broken_stream_ends_instead_of_erroring_for_ever() {
    let mut text = b"data: ".to_vec();
    text.resize(rusty_gui::net::sse::MAX_SSE_EVENT_BYTES + 16, b'a');
    let mut reader = SseReader::new(Cursor::new(text));
    assert!(reader.next().is_some_and(|item| item.is_err()));
    assert!(reader.next().is_none());
}

#[test]
fn chunk_framing_survives_timeouts() {
    use rusty_gui::ipc::{HttpMethod, HttpRequest, http_request_stream};
    use std::io::Read;
    struct Wire(Script);
    impl Read for Wire {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for Wire {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let stream = Wire(Script(
        [
            Some(&b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1"[..]),
            None,
            Some(&b"0\r\n0123456789abcdef\r"[..]),
            None,
            Some(&b"\n0\r\nX-T"[..]),
            None,
            Some(&b": v\r\n\r\n"[..]),
        ]
        .into(),
    ));
    let request = HttpRequest::new(HttpMethod::Get, "/");
    let (_, mut body) = http_request_stream(stream, &request, "localhost").unwrap();
    let (mut out, mut timeouts, mut buf) = (Vec::new(), 0, [0u8; 64]);
    loop {
        match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => timeouts += 1,
            Err(e) => panic!("{e}"),
        }
    }
    assert_eq!((out.as_slice(), timeouts), (&b"0123456789abcdef"[..], 3));
    assert!(body.is_finished());
}
