//! STARTTLS: a plaintext greeting and `STARTTLS` exchange on a socket, then `tls::upgrade`
//! against a local `openssl s_server` reached through an in-process byte relay.
//! Tests skip when the `openssl` command line tool is missing.
#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;

use common::*;
use rusty_gui::net::tls::{self, TlsConfig, TlsError};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

fn config(pki: &Pki) -> TlsConfig {
    TlsConfig::new()
        .with_root_pem(&pki.ca_pem)
        .expect("ca pem")
        .with_timeouts(IO_TIMEOUT, IO_TIMEOUT)
}

fn read_line(s: &mut TcpStream) -> String {
    let mut line = vec![];
    let mut b = [0u8; 1];
    while s.read_exact(&mut b).is_ok() {
        line.push(b[0]);
        if b.as_slice() == b"\n" {
            break;
        }
    }
    String::from_utf8_lossy(&line).into_owned()
}

/// Speaks `greeting`, waits for a STARTTLS command, answers it (`go` lines), then either
/// relays raw bytes to the TLS server on `tls_port` or goes silent.
fn starttls_server(tls_port: u16, relay: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    thread::spawn(move || {
        let Ok((mut c, _)) = listener.accept() else {
            return;
        };
        let _ = c.write_all(b"* OK ready\r\n");
        let line = read_line(&mut c);
        assert!(line.contains("STARTTLS"), "{line:?}");
        let _ = c.write_all(b"a1 OK begin TLS\r\n");
        if !relay {
            thread::sleep(Duration::from_secs(5));
            return;
        }
        let Ok(mut up) = TcpStream::connect(("127.0.0.1", tls_port)) else {
            return;
        };
        let (mut c2, mut up2) = (c.try_clone().unwrap(), up.try_clone().unwrap());
        let t = thread::spawn(move || {
            let _ = std::io::copy(&mut c2, &mut up2);
            let _ = up2.shutdown(std::net::Shutdown::Both);
        });
        let _ = std::io::copy(&mut up, &mut c);
        let _ = c.shutdown(std::net::Shutdown::Both);
        let _ = t.join();
    });
    port
}

fn plain_phase(port: u16) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    assert_eq!(read_line(&mut s), "* OK ready\r\n");
    s.write_all(b"a1 STARTTLS\r\n").unwrap();
    assert_eq!(read_line(&mut s), "a1 OK begin TLS\r\n");
    s
}

#[cfg(unix)]
fn echo(pipe: &mut ServerPipe) {
    let mut buf = [0u8; 256];
    while let Ok(n) = pipe.read(&mut buf) {
        if n == 0 {
            break;
        }
        let _ = pipe.write_all(&buf[..n]);
        let _ = pipe.flush();
    }
}

#[cfg(unix)]
#[test]
fn plaintext_exchange_then_upgrade_then_encrypted_echo() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::start(&pki.localhost(), &[], echo);
    let port = starttls_server(fake.port, true);
    let mut s = tls::upgrade(plain_phase(port), "localhost", &config(&pki)).expect("upgrade");
    assert_eq!(s.alpn_protocol(), Some("http/1.1"));
    s.write_all(b"hello over tls\n").unwrap();
    let mut got = [0u8; 15];
    s.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"hello over tls\n");
    // A megabyte survives the relay and framing in both directions (chunked echo, so the
    // single stream never deadlocks on full buffers).
    let data: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
    let mut back = Vec::with_capacity(data.len());
    for chunk in data.chunks(4096) {
        s.write_all(chunk).unwrap();
        let mut b = vec![0u8; chunk.len()];
        s.read_exact(&mut b).unwrap();
        back.extend_from_slice(&b);
    }
    assert_eq!(back, data);
    drop(s);
    fake.finish();
}

#[cfg(unix)]
#[test]
fn host_name_mismatch_is_rejected_after_the_plaintext_phase() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    let port = starttls_server(fake.port, true);
    let err = tls::upgrade(plain_phase(port), "mail.example.com", &config(&pki)).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[cfg(windows)]
#[test]
fn schannel_rejects_custom_roots_after_the_plaintext_phase() {
    let Some(pki) = Pki::generate() else { return };
    let port = starttls_server(1, false);
    let err = tls::upgrade(plain_phase(port), "localhost", &config(&pki)).unwrap_err();
    assert!(
        matches!(err, TlsError::InvalidInput(reason) if reason.contains("custom root")),
        "{err:?}"
    );
}

#[test]
fn untrusted_issuer_is_rejected() {
    let Some(pki) = Pki::generate() else { return };
    let fake = TlsFake::handshake_only(&pki.localhost(), &[]);
    let port = starttls_server(fake.port, true);
    let err = tls::upgrade(plain_phase(port), "localhost", &TlsConfig::new()).unwrap_err();
    assert!(matches!(err, TlsError::Certificate(_)), "{err:?}");
}

#[test]
fn handshake_times_out_when_the_server_never_answers() {
    let port = starttls_server(1, false);
    let cfg =
        TlsConfig::new().with_timeouts(Duration::from_millis(600), Duration::from_millis(600));
    let started = Instant::now();
    let err = tls::upgrade(plain_phase(port), "localhost", &cfg).unwrap_err();
    assert!(matches!(err, TlsError::Timeout), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn invalid_host_is_rejected_before_any_io() {
    let (a, _b) = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l)
    };
    let err = tls::upgrade(a, "bad host!", &TlsConfig::new()).unwrap_err();
    assert!(matches!(err, TlsError::InvalidInput(_)), "{err:?}");
}
