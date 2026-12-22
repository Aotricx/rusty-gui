//! HTTP client behaviour: framing, redirects and credential handling, over plaintext
//! loopback fakes and over TLS fakes.
#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;

use common::*;
use rusty_gui::ipc::{HttpMethod, IpcError};
use rusty_gui::net::tls::TlsConfig;
use rusty_gui::net::{HttpsClient, RedirectPolicy, Request};
use std::io::Read;
use std::io::Write;
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<String>>>;

fn plain_client() -> HttpsClient {
    HttpsClient::new()
        .allow_plain_http(true)
        .with_timeout(IO_TIMEOUT)
}

fn respond(conn: &mut dyn Duplex, response: &str) {
    let _ = conn.write_all(response.as_bytes());
    let _ = conn.flush();
}

fn read_request(conn: &mut dyn Duplex) -> (String, Vec<u8>) {
    let head = read_head(&mut *conn);
    let len = head_header(&head, "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    let _ = conn.read_exact(&mut body);
    (head, body)
}

#[test]
fn get_with_content_length_and_default_headers() {
    let seen: Seen = Default::default();
    let log = seen.clone();
    let fake = PlainFake::start(1, move |_, s| {
        let (head, _) = read_request(s);
        log.lock().unwrap().push(head);
        respond(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello",
        );
    });
    let client = plain_client().with_user_agent("rusty-test/1");
    let res = client
        .get(&format!("http://127.0.0.1:{}/path?q=1", fake.port))
        .unwrap();
    assert_eq!((res.status, res.body_str().unwrap()), (200, "hello"));
    assert_eq!(res.header("content-type"), Some("text/plain"));
    assert_eq!(res.redirects, 0);
    let port = fake.port;
    fake.finish();
    let head = seen.lock().unwrap()[0].clone();
    assert!(head.starts_with("GET /path?q=1 HTTP/1.1\r\n"), "{head}");
    assert_eq!(
        head_header(&head, "host"),
        Some(format!("127.0.0.1:{}", port).as_str())
    );
    assert_eq!(head_header(&head, "user-agent"), Some("rusty-test/1"));
}

#[test]
fn chunked_bodies_are_decoded_including_extensions_and_trailers() {
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\nhello\r\n7\r\n, world\r\n0\r\nX-Trailer: 1\r\n\r\n",
        );
    });
    let res = plain_client()
        .get(&format!("http://127.0.0.1:{}/", fake.port))
        .unwrap();
    assert_eq!(res.body_str().unwrap(), "hello, world");
    fake.finish();
}

#[test]
fn malformed_and_truncated_bodies_are_errors() {
    let fake = PlainFake::start(3, |i, s| {
        let _ = read_request(s);
        match i {
            0 => respond(s, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort"),
            1 => respond(
                s,
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello\r\n",
            ),
            _ => respond(
                s,
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhelloXX",
            ),
        }
    });
    for _ in 0..3 {
        assert!(
            plain_client()
                .get(&format!("http://127.0.0.1:{}/", fake.port))
                .is_err()
        );
    }
    fake.finish();
}

#[test]
fn plain_http_requires_an_explicit_opt_in() {
    let err = HttpsClient::new().get("http://127.0.0.1:9/").unwrap_err();
    assert!(matches!(err, IpcError::Protocol(_)), "{err:?}");
    assert!(HttpsClient::new().get("ftp://example.com/").is_err());
    assert!(HttpsClient::new().get("ws://example.com/").is_err());
}

#[test]
fn redirects_are_returned_to_the_caller_by_default() {
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 302 Found\r\nLocation: /next?a=1\r\nContent-Length: 0\r\n\r\n",
        );
    });
    let res = plain_client()
        .get(&format!("http://127.0.0.1:{}/start", fake.port))
        .unwrap();
    assert_eq!(res.status, 302);
    let target = res.redirect_target().unwrap();
    assert_eq!(target.path, "/next?a=1");
    assert_eq!(target.port, fake.port);
    fake.finish();
}

fn redirecting_pair(status: &'static str, seen: Seen) -> (PlainFake, PlainFake) {
    let log = seen.clone();
    let target = PlainFake::start(1, move |_, s| {
        let (head, body) = read_request(s);
        log.lock()
            .unwrap()
            .push(format!("{head}\nBODY={}", String::from_utf8_lossy(&body)));
        respond(s, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone");
    });
    let port = target.port;
    let origin = PlainFake::start(1, move |_, s| {
        let _ = read_request(s);
        respond(
            s,
            &format!(
                "HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:{port}/final\r\nContent-Length: 0\r\n\r\n"
            ),
        );
    });
    (origin, target)
}

#[test]
fn method_and_body_follow_the_redirect_status_rules() {
    for (status, method, body) in [
        ("307 Temporary Redirect", "POST", "payload"),
        ("308 Permanent Redirect", "POST", "payload"),
        ("301 Moved Permanently", "GET", ""),
        ("302 Found", "GET", ""),
        ("303 See Other", "GET", ""),
    ] {
        let seen: Seen = Default::default();
        let (origin, target) = redirecting_pair(status, seen.clone());
        let client =
            plain_client()
                .allow_cross_origin_body(true)
                .with_redirects(RedirectPolicy::Follow {
                    max: 3,
                    same_host_only: false,
                });
        let req = Request::new(
            HttpMethod::Post,
            &format!("http://localhost:{}/start", origin.port),
        )
        .unwrap()
        .with_json("payload");
        // `localhost` -> `127.0.0.1` is a cross-host hop; keep the JSON header check separate.
        let res = client.send(&req).unwrap();
        assert_eq!((res.status, res.redirects), (200, 1), "{status}");
        origin.finish();
        target.finish();
        let got = seen.lock().unwrap()[0].clone();
        assert!(
            got.starts_with(&format!("{method} /final HTTP/1.1")),
            "{status}: {got}"
        );
        assert!(got.ends_with(&format!("BODY={body}")), "{status}: {got}");
        if method == "GET" {
            assert!(
                head_header(&got, "content-type").is_none(),
                "{status}: {got}"
            );
        }
        assert_eq!(res.url.path, "/final");
    }
}

#[test]
fn bearer_tokens_and_cookies_never_cross_origins() {
    let seen: Seen = Default::default();
    let (origin, target) = redirecting_pair("302 Found", seen.clone());
    let client = plain_client().with_redirects(RedirectPolicy::Follow {
        max: 3,
        same_host_only: false,
    });
    // Different host name (localhost vs 127.0.0.1): credentials must be dropped.
    let req = Request::get(&format!("http://localhost:{}/start", origin.port))
        .unwrap()
        .with_bearer("secret-token")
        .with_header("Cookie", "session=1")
        .with_header("Proxy-Authorization", "Basic abc")
        .with_header("X-Api-Key", "key-1")
        .with_header("X-Tenant", "tenant-1")
        .with_header("X-Custom", "kept");
    let res = client.with_sensitive_header("x-tenant").send(&req).unwrap();
    assert_eq!(res.status, 200);
    origin.finish();
    target.finish();
    let got = seen.lock().unwrap()[0].clone();
    assert!(!got.to_lowercase().contains("secret-token"), "{got}");
    assert!(head_header(&got, "authorization").is_none(), "{got}");
    assert!(head_header(&got, "cookie").is_none(), "{got}");
    assert!(head_header(&got, "proxy-authorization").is_none(), "{got}");
    assert!(head_header(&got, "x-api-key").is_none(), "{got}");
    assert!(head_header(&got, "x-tenant").is_none(), "{got}");
    assert_eq!(head_header(&got, "x-custom"), Some("kept"));
    assert_eq!(
        head_header(&got, "host"),
        Some(format!("127.0.0.1:{}", res.url.port).as_str())
    );
}

#[test]
fn a_body_does_not_follow_a_redirect_to_another_origin() {
    for status in ["307 Temporary Redirect", "308 Permanent Redirect"] {
        let fake = PlainFake::start(1, move |_, s| {
            let _ = read_request(s);
            respond(
                s,
                &format!(
                    "HTTP/1.1 {status}\r\nLocation: http://other.invalid/\r\nContent-Length: 0\r\n\r\n"
                ),
            );
        });
        let client = plain_client().with_redirects(RedirectPolicy::Follow {
            max: 3,
            same_host_only: false,
        });
        let req = Request::new(
            HttpMethod::Post,
            &format!("http://127.0.0.1:{}/", fake.port),
        )
        .unwrap()
        .with_body("password=1");
        let err = client.send(&req).unwrap_err();
        assert!(
            matches!(err, IpcError::Protocol(m) if m.contains("request body")),
            "{status}: {err}"
        );
        fake.finish();
    }
}

#[test]
fn credentials_are_dropped_on_a_port_change_but_kept_for_the_same_origin() {
    // Same host, different port: another origin, so the token is dropped.
    let seen: Seen = Default::default();
    let log = seen.clone();
    let target = PlainFake::start(1, move |_, s| {
        let (head, _) = read_request(s);
        log.lock().unwrap().push(head);
        respond(s, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    });
    let port = target.port;
    let origin = PlainFake::start(1, move |_, s| {
        let _ = read_request(s);
        respond(
            s,
            &format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/\r\nContent-Length: 0\r\n\r\n"
            ),
        );
    });
    let client = plain_client().with_redirects(RedirectPolicy::Follow {
        max: 2,
        same_host_only: false,
    });
    let req = Request::get(&format!("http://127.0.0.1:{}/", origin.port))
        .unwrap()
        .with_bearer("tok");
    client.send(&req).unwrap();
    origin.finish();
    target.finish();
    assert!(head_header(&seen.lock().unwrap()[0], "authorization").is_none());

    // Same origin (relative Location): the token travels with the request.
    let seen: Seen = Default::default();
    let log = seen.clone();
    let fake = PlainFake::start(2, move |i, s| {
        let (head, _) = read_request(s);
        log.lock().unwrap().push(head);
        if i == 0 {
            respond(
                s,
                "HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n",
            );
        } else {
            respond(s, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        }
    });
    client
        .send(
            &Request::get(&format!("http://127.0.0.1:{}/", fake.port))
                .unwrap()
                .with_bearer("tok"),
        )
        .unwrap();
    fake.finish();
    let seen = seen.lock().unwrap();
    assert_eq!(head_header(&seen[1], "authorization"), Some("Bearer tok"));
}

#[test]
fn redirect_limits_and_host_pinning_are_enforced() {
    // Endless loop hits the hop limit.
    let fake = PlainFake::start(4, |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n",
        );
    });
    let client = plain_client().with_redirects(RedirectPolicy::Follow {
        max: 3,
        same_host_only: false,
    });
    let err = client
        .get(&format!("http://127.0.0.1:{}/", fake.port))
        .unwrap_err();
    assert!(matches!(err, IpcError::Limit("redirects")), "{err:?}");
    fake.finish();

    // same_host_only refuses a hop to another host without connecting.
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:1/x\r\nContent-Length: 0\r\n\r\n",
        );
    });
    let client = plain_client().with_redirects(RedirectPolicy::Follow {
        max: 3,
        same_host_only: true,
    });
    let err = client
        .get(&format!("http://127.0.0.1:{}/", fake.port))
        .unwrap_err();
    assert!(matches!(err, IpcError::Protocol(_)), "{err:?}");
    fake.finish();

    // A redirect without Location is just a response.
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_request(s);
        respond(s, "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n");
    });
    let client = plain_client().with_redirects(RedirectPolicy::Follow {
        max: 3,
        same_host_only: false,
    });
    assert_eq!(
        client
            .get(&format!("http://127.0.0.1:{}/", fake.port))
            .unwrap()
            .status,
        302
    );
    fake.finish();
}

#[test]
fn streaming_open_returns_before_the_body_ends() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let fake = PlainFake::start(1, move |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\none\r\n",
        );
        let _ = rx.recv_timeout(IO_TIMEOUT);
        respond(s, "3\r\ntwo\r\n0\r\n\r\n");
    });
    let mut res = plain_client()
        .open(&Request::get(&format!("http://127.0.0.1:{}/", fake.port)).unwrap())
        .unwrap();
    assert_eq!(res.status, 200);
    let mut first = [0u8; 3];
    res.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"one");
    tx.send(()).unwrap();
    let mut rest = String::new();
    res.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "two");
    fake.finish();
}

// --- TLS ---------------------------------------------------------------------------

fn tls_client(pki: &Pki) -> HttpsClient {
    HttpsClient::new()
        .with_tls(TlsConfig::new().with_root_pem(&pki.ca_pem).unwrap())
        .with_timeout(IO_TIMEOUT)
}

#[cfg(unix)]
#[test]
fn https_get_with_bearer_over_tls() {
    let Some(pki) = Pki::generate() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let fake = TlsFake::start(&pki.localhost(), &[], move |pipe| {
        let head = read_head(pipe);
        let _ = tx.send(head);
        let _ = pipe.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nsafe\r\n0\r\n\r\n",
        );
        pipe.close();
    });
    let req = Request::get(&format!("https://localhost:{}/v1/x", fake.port))
        .unwrap()
        .with_bearer("tok");
    let res = tls_client(&pki).send(&req).unwrap();
    assert_eq!(res.body_str().unwrap(), "safe");
    let head = rx.recv().unwrap();
    assert_eq!(head_header(&head, "authorization"), Some("Bearer tok"));
    assert_eq!(
        head_header(&head, "host"),
        Some(format!("localhost:{}", fake.port).as_str())
    );
    fake.finish();
}

#[test]
fn https_rejects_untrusted_servers() {
    let Some(pki) = Pki::generate() else { return };
    // No extra root: the generated CA is unknown, so the request must fail.
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    assert_certificate_rejected(
        HttpsClient::new()
            .with_timeout(IO_TIMEOUT)
            .get(&format!("https://localhost:{}/", fake.port)),
    );
}

#[cfg(windows)]
#[test]
fn https_surfaces_schannel_custom_root_error_before_sending_a_request() {
    use rusty_gui::net::tls::TlsError;
    let Some(pki) = Pki::generate() else { return };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let req = Request::get(&format!("https://{}/", listener.local_addr().unwrap()))
        .unwrap()
        .with_bearer("tok");
    let err = tls_client(&pki).send(&req).unwrap_err();
    let IpcError::Io(err) = err else {
        panic!("expected a TLS configuration error: {err:?}");
    };
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(matches!(
        err.get_ref().and_then(|e| e.downcast_ref::<TlsError>()),
        Some(TlsError::InvalidInput(reason)) if reason.contains("custom root")
    ));
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(unix)]
#[test]
fn https_never_downgrades_redirects() {
    let Some(pki) = Pki::generate() else { return };
    // https -> http redirects are refused even when following is on and plain is allowed.
    let fake = TlsFake::start(&pki.localhost(), &[], |pipe| {
        let _ = read_head(pipe);
        let _ = pipe.write_all(
            b"HTTP/1.1 302 Found\r\nLocation: http://localhost:1/\r\nContent-Length: 0\r\n\r\n",
        );
        pipe.close();
    });
    let client = tls_client(&pki)
        .allow_plain_http(true)
        .with_redirects(RedirectPolicy::Follow {
            max: 3,
            same_host_only: false,
        });
    let err = client
        .get(&format!("https://localhost:{}/", fake.port))
        .unwrap_err();
    assert!(matches!(err, IpcError::Protocol(_)), "{err:?}");
    fake.finish();
}

#[cfg(unix)]
#[test]
fn https_redirect_to_another_tls_host_drops_the_token() {
    let Some(pki) = Pki::generate() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let target = TlsFake::start(&pki.localhost(), &[], move |pipe| {
        let _ = tx.send(read_head(pipe));
        let _ = pipe.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        pipe.close();
    });
    let port = target.port;
    let origin = TlsFake::start(&pki.localhost(), &[], move |pipe| {
        let _ = read_head(pipe);
        let _ = pipe.write_all(
            format!("HTTP/1.1 301 Moved\r\nLocation: https://127.0.0.1:{port}/moved\r\nContent-Length: 0\r\n\r\n").as_bytes(),
        );
        pipe.close();
    });
    let client = tls_client(&pki).with_redirects(RedirectPolicy::Follow {
        max: 2,
        same_host_only: false,
    });
    let req = Request::get(&format!("https://localhost:{}/", origin.port))
        .unwrap()
        .with_bearer("tok");
    let res = client.send(&req).unwrap();
    assert_eq!((res.status, res.redirects), (200, 1));
    let head = rx.recv().unwrap();
    assert!(head.starts_with("GET /moved"), "{head}");
    assert!(head_header(&head, "authorization").is_none(), "{head}");
    origin.finish();
    target.finish();
}

/// Sends `head`, then one byte at a time, each well inside the per-read timeout.
fn drip(head: &'static str) -> PlainFake {
    PlainFake::start(1, move |_, s| {
        let _ = read_request(s);
        respond(s, head);
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if s.write_all(b"a").is_err() {
                break;
            }
        }
    })
}

#[test]
fn every_new_connection_obeys_the_total_timeout() {
    // On Windows, about one new connection in six could not be cut off.
    let clients: Vec<_> = (0..24)
        .map(|_| {
            std::thread::spawn(|| {
                let fake = drip("HTTP/1.1 200 OK\r\nX-Slow: ");
                let limit = std::time::Duration::from_millis(300);
                let url = format!("http://127.0.0.1:{}/", fake.port);
                let started = std::time::Instant::now();
                let result = plain_client().with_total_timeout(limit).get(&url);
                let took = started.elapsed();
                fake.finish();
                (result.is_err(), took)
            })
        })
        .collect();
    for client in clients {
        let (failed, took) = client.join().expect("client");
        assert!(
            failed && took < std::time::Duration::from_secs(5),
            "{took:?}"
        );
    }
}

#[test]
fn a_dripping_server_cannot_outlast_the_total_timeout() {
    let client = plain_client().with_total_timeout(std::time::Duration::from_millis(500));
    for (head, streaming) in [
        ("HTTP/1.1 200 OK\r\nX-Slow: ", false),
        ("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n", false),
        // A body that ends at close must not pass off the cut as its end.
        ("HTTP/1.1 200 OK\r\n\r\n", false),
        ("HTTP/1.1 200 OK\r\nX-Slow: ", true),
    ] {
        let fake = drip(head);
        let req = Request::get(&format!("http://127.0.0.1:{}/", fake.port)).unwrap();
        let started = std::time::Instant::now();
        let err = if streaming {
            client.open(&req).err()
        } else {
            client.send(&req).err()
        };
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(
            matches!(&err, Some(IpcError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut),
            "{head:?}: {err:?}"
        );
        fake.finish();
    }
}

#[test]
fn debug_output_hides_credentials() {
    let fake = PlainFake::start(1, |_, s| {
        let _ = read_request(s);
        respond(
            s,
            "HTTP/1.1 200 OK\r\nSet-Cookie: sid=s3cr3t7\r\nContent-Length: 7\r\n\r\ns3cr3t7",
        );
    });
    let req = Request::get(&format!(
        "http://127.0.0.1:{}/a?access_token=s3cr3t7",
        fake.port
    ))
    .unwrap()
    .with_bearer("s3cr3t7")
    .with_header("Cookie", "sid=s3cr3t7")
    .with_header("Accept", "text/plain")
    .with_body("s3cr3t7");
    let res = plain_client().send(&req).unwrap();
    fake.finish();
    let text = format!("{req:?} {res:?} {:?}", res.url);
    assert!(!text.contains("s3cr3t7"), "{text}");
    assert!(!text.contains("104, 117, 110"), "{text}");
    assert!(
        text.contains("text/plain") && text.contains("body_len: 7"),
        "{text}"
    );
    let ws = rusty_gui::net::WsClientConfig {
        headers: vec![("Authorization".into(), "Bearer s3cr3t7".into())],
        protocols: vec!["token.s3cr3t7".into()],
        ..Default::default()
    };
    let mut handshake = rusty_gui::ipc::WsHandshake::new("/s?t=s3cr3t7", "h");
    handshake.headers = ws.headers.clone();
    handshake.protocols = ws.protocols.clone();
    let text = format!("{ws:?} {handshake:?}");
    assert!(!text.contains("s3cr3t7"), "{text}");
}
