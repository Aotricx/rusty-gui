//! TLS client behaviour against local `openssl s_server` fakes with a generated PKI.
//! Only Unix backends accept the generated CA as an extra trust anchor. SChannel
//! uses the system store and must fail explicitly if given a custom root.
//! Local tests skip if the `openssl` executable is missing. CI requires it.
#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;

use common::*;
use rusty_gui::net::tls::{self, TlsConfig, TlsError, TlsVersion};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[cfg(unix)]
fn config(pki: &Pki) -> TlsConfig {
    TlsConfig::new()
        .with_root_pem(&pki.ca_pem)
        .expect("ca pem")
        .with_timeouts(IO_TIMEOUT, IO_TIMEOUT)
}

#[cfg(unix)]
const REPLY: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";

#[cfg(unix)]
fn serve_once(pipe: &mut ServerPipe) {
    let _ = read_head(pipe);
    let _ = pipe.write_all(REPLY);
    let _ = pipe.flush();
    pipe.close();
}

#[cfg(unix)]
fn get(stream: &mut impl std::io::Read) -> Vec<u8> {
    let mut out = vec![];
    let _ = stream.read_to_end(&mut out);
    out
}

#[cfg(unix)]
#[test]
fn handshake_request_and_alpn_with_trusted_root() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], serve_once);
    let mut s = tls::connect("localhost", fake.port, &config(&pki)).expect("connect");
    assert_eq!(s.alpn_protocol(), Some("http/1.1"));
    if let Some(v) = s.protocol_version() {
        assert!(v >= TlsVersion::Tls12);
    }
    s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let body = get(&mut s);
    assert!(
        body.ends_with(b"hello"),
        "{:?}",
        String::from_utf8_lossy(&body)
    );
    fake.finish();
}

#[cfg(unix)]
#[test]
fn ip_literal_is_checked_against_ip_alternative_names() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], serve_once);
    let mut s = tls::connect("127.0.0.1", fake.port, &config(&pki)).expect("ip connect");
    s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    assert!(get(&mut s).ends_with(b"hello"));
    fake.finish();
}

#[cfg(unix)]
#[test]
fn handshake_fixture_serves_a_trusted_client_without_a_script() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    let mut stream = tls::connect("localhost", fake.port, &config(&pki)).expect("trusted server");
    stream.write_all(b"GET / HTTP/1.0\r\n\r\n").unwrap();
    let mut status = [0; 12];
    stream.read_exact(&mut status).unwrap();
    assert!(matches!(&status, b"HTTP/1.0 200" | b"HTTP/1.1 200"));
}

#[test]
fn untrusted_issuer_is_rejected() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    // No root added: the generated CA is not in the system store.
    let err = tls::connect("localhost", fake.port, &TlsConfig::new()).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[cfg(unix)]
#[test]
fn a_different_ca_does_not_vouch_for_the_server() {
    let (Some(pki), Some(other)) = (Pki::generate(), Pki::generate()) else {
        return;
    };
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    let err = tls::connect("localhost", fake.port, &config(&other)).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[cfg(unix)]
#[test]
fn host_name_mismatch_is_rejected_even_with_a_trusted_root() {
    let Some(pki) = Pki::generate() else { return };
    let wrong = pki.leaf("wrong", "DNS:other.example", 2);
    let fake = TlsFake::handshake_only(&wrong, &[]);
    let err = tls::connect("localhost", fake.port, &config(&pki)).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
    let fake = TlsFake::handshake_only(&wrong, &[]);
    let err = tls::connect("127.0.0.1", fake.port, &config(&pki)).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[cfg(unix)]
#[test]
fn expired_certificate_is_rejected() {
    let Some(pki) = Pki::generate() else { return };
    let Some(expired) = pki.expired_leaf() else {
        eprintln!("SKIPPED: this openssl cannot issue back-dated certificates");
        return;
    };
    let fake = TlsFake::handshake_only(&expired, &[]);
    let err = tls::connect("localhost", fake.port, &config(&pki)).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[test]
fn minimum_version_is_enforced() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::handshake_only(&pki.localhost(), &["-tls1_2"]);
    #[cfg(unix)]
    let strict = config(&pki).with_min_version(TlsVersion::Tls13);
    #[cfg(not(unix))]
    let strict = TlsConfig::new().with_min_version(TlsVersion::Tls13);
    let err = tls::connect("localhost", fake.port, &strict).unwrap_err();
    // With system trust, a certificate error alone would not prove the protocol
    // floor. SChannel must refuse the TLS 1.2 peer before verifying its chain.
    #[cfg(windows)]
    assert!(matches!(err, TlsError::Handshake(_)), "{err:?}");
    #[cfg(not(windows))]
    assert!(
        matches!(err, TlsError::Handshake(_) | TlsError::Certificate(_)),
        "{err:?}"
    );
}

#[cfg(unix)]
#[test]
fn tls12_is_negotiable() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &["-tls1_2"], serve_once);
    let mut s = tls::connect("localhost", fake.port, &config(&pki)).expect("tls1.2");
    if let Some(v) = s.protocol_version() {
        assert_eq!(v, TlsVersion::Tls12);
    }
    s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    assert!(get(&mut s).ends_with(b"hello"));
    fake.finish();
}

#[test]
fn plaintext_server_never_downgrades() {
    let fake = PlainFake::start(1, |_, s| {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        let mut sink = [0u8; 64];
        let _ = s.read(&mut sink);
    });
    let err = tls::connect("127.0.0.1", fake.port, &TlsConfig::new()).unwrap_err();
    assert!(
        matches!(
            err,
            TlsError::Handshake(_) | TlsError::Certificate(_) | TlsError::Io(_)
        ),
        "{err:?}"
    );
    fake.finish();
}

#[test]
fn refused_connection_and_bad_input_are_errors() {
    // The client end of an open connection holds its port and never listens on it, so the port
    // stays refused. A listener that was closed can lose its port to another test.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let port = held.local_addr().unwrap().port();
    let cfg = TlsConfig::new().with_timeouts(Duration::from_secs(3), Duration::from_secs(3));
    // Windows retries a refused port for about two seconds, so compare with a plain connect.
    let started = Instant::now();
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    assert!(std::net::TcpStream::connect_timeout(&address, Duration::from_secs(3)).is_err());
    let refusal = started.elapsed();
    let started = Instant::now();
    assert!(tls::connect("127.0.0.1", port, &cfg).is_err());
    // A failed connect has nothing to close, so dropping it must not wait.
    assert!(started.elapsed() < refusal + Duration::from_secs(1));
    for host in ["", "bad host", "a/b", "x\r\ny"] {
        assert!(matches!(
            tls::connect(host, 443, &cfg),
            Err(TlsError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        tls::connect("localhost", 0, &cfg),
        Err(TlsError::InvalidInput(_))
    ));
    assert!(
        TlsConfig::new()
            .with_root_pem(b"not a certificate")
            .is_err()
    );
}

#[test]
fn handshake_times_out_when_the_peer_is_silent() {
    let fake = PlainFake::start(1, |_, s| {
        let mut sink = [0u8; 512];
        let _ = s.read(&mut sink);
        std::thread::sleep(Duration::from_millis(1500));
    });
    let cfg =
        TlsConfig::new().with_timeouts(Duration::from_millis(400), Duration::from_millis(400));
    let started = Instant::now();
    let err = tls::connect("127.0.0.1", fake.port, &cfg).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        matches!(err, TlsError::Timeout | TlsError::Io(_)),
        "{err:?}"
    );
    fake.finish();
}

#[cfg(unix)]
#[test]
fn read_timeout_is_retryable_and_close_is_clean() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], |pipe| {
        let _ = read_head(pipe);
        std::thread::sleep(Duration::from_millis(900));
        let _ = pipe.write_all(b"late");
        let _ = pipe.flush();
        pipe.close();
    });
    let mut s = tls::connect("localhost", fake.port, &config(&pki)).expect("connect");
    s.set_read_timeout(Some(Duration::from_millis(250)))
        .unwrap();
    s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    let mut buf = [0u8; 16];
    let err = s.read(&mut buf).unwrap_err();
    assert!(
        matches!(
            err.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ),
        "{err:?}"
    );
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let rest = get(&mut s);
    assert_eq!(rest, b"late");
    // The peer's close_notify reads as end of stream, repeatedly.
    assert_eq!(s.read(&mut buf).unwrap(), 0);
    s.shutdown().expect("shutdown");
    assert!(s.write(b"x").is_err());
    fake.finish();
}

#[cfg(unix)]
#[test]
fn client_shutdown_is_seen_as_end_of_stream_by_the_server() {
    let Some(pki) = Pki::generate() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let fake = TlsFake::start(&pki.localhost(), &[], move |pipe| {
        let head = read_head(pipe);
        let mut rest = vec![];
        let eof = pipe.read_to_end(&mut rest).is_ok();
        let _ = tx.send((head, eof));
    });
    let mut s = tls::connect("localhost", fake.port, &config(&pki)).expect("connect");
    s.write_all(b"POST / HTTP/1.1\r\n\r\n").unwrap();
    s.shutdown().unwrap();
    let (head, eof) = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("server saw close");
    assert!(head.starts_with("POST"));
    assert!(eof);
    fake.finish();
}

#[cfg(unix)]
#[test]
fn megabyte_round_trip_in_both_directions() {
    let Some(pki) = Pki::generate() else { return };
    let payload: Vec<u8> = (0..1_000_000u32).map(|i| (i * 31 % 251) as u8).collect();
    let expected = payload.clone();
    let fake = TlsFake::start(&pki.localhost(), &[], move |pipe| {
        let mut got = vec![0u8; expected.len()];
        pipe.read_exact(&mut got).unwrap();
        assert!(got == expected, "client payload differs");
        pipe.write_all(&got).unwrap();
        pipe.close();
    });
    let mut s = tls::connect("localhost", fake.port, &config(&pki)).expect("connect");
    let mut writer_data = payload.clone();
    let mut s2 = &mut s;
    s2.write_all(&writer_data).unwrap();
    writer_data.clear();
    let echoed = get(&mut s2);
    assert_eq!(echoed.len(), payload.len());
    assert!(echoed == payload);
    fake.finish();
}

/// Run with `cargo test -- --ignored public_https_endpoint` on a machine with internet.
/// Sends only a bare `HEAD /` request: no user data.
#[test]
#[ignore = "needs internet access"]
fn public_https_endpoint() {
    let cfg = TlsConfig::new();
    let mut s = tls::connect("example.com", 443, &cfg).expect("connect to example.com");
    assert_eq!(s.alpn_protocol(), Some("http/1.1"));
    s.write_all(b"HEAD / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.starts_with("HTTP/1.1 200") || text.starts_with("HTTP/1.1 3"),
        "{text}"
    );
    eprintln!(
        "negotiated {:?}, alpn {:?}",
        s.protocol_version(),
        s.alpn_protocol()
    );
}

#[test]
fn a_dripping_server_cannot_outlast_the_connect_timeout() {
    let fake = PlainFake::start(1, |_, s| {
        let mut sink = [0u8; 512];
        let _ = s.read(&mut sink);
        // The start of a large handshake record, then its body a byte at a time.
        let _ = s.write_all(&[22, 3, 3, 0x20, 0]);
        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(100));
            if s.write_all(&[0]).is_err() {
                break;
            }
        }
    });
    let cfg = TlsConfig::new().with_timeouts(Duration::from_millis(500), Duration::from_secs(10));
    let started = Instant::now();
    assert!(tls::connect("127.0.0.1", fake.port, &cfg).is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
    fake.finish();
}

/// An app quits while a thread of it just opens a connection. OpenSSL's own clean-up at the end of
/// the program took away what that thread was using, and the program crashed instead of ending.
#[cfg(target_os = "linux")]
#[test]
fn a_program_ends_well_while_it_opens_connections() {
    let me = std::env::current_exe().expect("test program");
    for round in 0..40 {
        let ended = std::process::Command::new(&me)
            .args(["--exact", "ends_while_connecting", "--ignored"])
            .env("ENDS_WHILE_CONNECTING", round.to_string())
            .output()
            .expect("child");
        assert!(ended.status.success(), "round {round}: {}", ended.status);
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "helper process for a_program_ends_well_while_it_opens_connections"]
fn ends_while_connecting() {
    let Ok(round) = std::env::var("ENDS_WHILE_CONNECTING") else {
        return;
    };
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("server");
    let port = server.local_addr().expect("address").port();
    std::thread::spawn(move || for _ in server.incoming() {});
    let (tell, told) = std::sync::mpsc::channel();
    for _ in 0..4 {
        let tell = tell.clone();
        std::thread::spawn(move || {
            loop {
                let _ = tls::connect("localhost", port, &TlsConfig::new());
                let _ = tell.send(());
            }
        });
    }
    // After a few connections, each time at another moment.
    let connections = 4 + round.parse::<usize>().expect("round") % 8;
    assert_eq!(told.iter().take(connections).count(), connections);
    std::process::exit(0);
}
