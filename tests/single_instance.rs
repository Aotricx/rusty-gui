//! Single-instance forwarding over a private socket (or loopback port).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::events::{ServiceEvent, channel_sink};
use rusty_gui::platform::single_instance::{
    InstanceConfig, Launch, LaunchRequest, PrimaryInstance, Transport, acquire,
};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

const T: Duration = Duration::from_secs(5);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-si-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn transports() -> Vec<Transport> {
    #[allow(unused_mut)]
    let mut all = vec![Transport::Loopback];
    #[cfg(unix)]
    all.push(Transport::Native);
    all
}

fn config(dir: &std::path::Path, app: &str, transport: Transport) -> InstanceConfig {
    InstanceConfig::new(app)
        .with_dir(dir)
        .with_transport(transport)
}

fn primary(cfg: &InstanceConfig) -> PrimaryInstance {
    match acquire(cfg, &[]).expect("acquire") {
        Launch::Primary(p) => p,
        Launch::Forwarded => panic!("expected to be the first instance"),
    }
}

fn serve(
    p: PrimaryInstance,
) -> (
    rusty_gui::platform::single_instance::InstanceServer,
    Receiver<LaunchRequest>,
) {
    let (sink, rx) = channel_sink();
    (p.serve(sink).expect("serve"), rx)
}

#[test]
fn a_second_launch_forwards_show_and_argv_to_the_first() {
    for transport in transports() {
        let dir = scratch("fwd");
        let cfg = config(&dir, "app", transport);
        let (server, rx) = serve(primary(&cfg));
        let argv = vec![
            "app".to_string(),
            "--open".to_string(),
            "ünï code.txt".to_string(),
        ];
        assert!(matches!(
            acquire(&cfg, &argv).expect("second"),
            Launch::Forwarded
        ));
        let got = rx.recv_timeout(T).expect("request");
        assert_eq!(got.command, "show");
        assert_eq!(got.argv, argv);
        assert!(got.cwd.is_some());
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn many_simultaneous_launches_are_all_forwarded() {
    for transport in transports() {
        let dir = scratch("many");
        let cfg = config(&dir, "app", transport);
        let (server, rx) = serve(primary(&cfg));
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let cfg = cfg.clone();
                std::thread::spawn(move || {
                    let r = acquire(&cfg, &[format!("arg{i}")]).expect("acquire");
                    assert!(matches!(r, Launch::Forwarded));
                })
            })
            .collect();
        for t in threads {
            t.join().expect("thread");
        }
        let mut seen: Vec<String> = (0..8)
            .map(|_| rx.recv_timeout(T).expect("request").argv.remove(0))
            .collect();
        seen.sort();
        assert_eq!(seen, (0..8).map(|i| format!("arg{i}")).collect::<Vec<_>>());
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_launch_during_startup_waits_for_the_first_to_start_serving() {
    for transport in transports() {
        let dir = scratch("startup");
        let cfg = config(&dir, "app", transport);
        let p = primary(&cfg);
        let (sink, rx) = channel_sink();
        let starter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            p.serve(sink).expect("serve")
        });
        assert!(matches!(
            acquire(&cfg, &["late".into()]).expect("second"),
            Launch::Forwarded
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("request").argv,
            vec!["late".to_string()]
        );
        drop(starter.join().expect("join"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn closing_the_first_instance_cleans_up_so_the_next_becomes_first() {
    for transport in transports() {
        let dir = scratch("cleanup");
        let cfg = config(&dir, "app", transport);
        let (server, _rx) = serve(primary(&cfg));
        drop(server);
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            // Windows removes no file that is open, so the lock stays there.
            .filter(|n| cfg!(unix) || !n.ends_with(".lock"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        drop(primary(&cfg));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The lock file goes with the first instance. Who opened it just before must not take the lock of
/// a file that is gone, or two would run.
#[test]
fn while_instances_come_and_go_only_one_is_the_first() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = scratch("handover");
    let cfg = config(&dir, "app", Transport::Loopback);
    let running = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..50 {
                    // One that ends while it is asked is no answer, and that is fine here.
                    if let Ok(Launch::Primary(first)) = acquire(&cfg, &[]) {
                        assert_eq!(running.fetch_add(1, Ordering::SeqCst), 0, "two at once");
                        std::thread::yield_now();
                        running.fetch_sub(1, Ordering::SeqCst);
                        drop(first);
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dropped_primary_that_never_served_also_cleans_up() {
    let dir = scratch("neverserved");
    let cfg = config(&dir, "app", Transport::Loopback);
    drop(primary(&cfg));
    drop(primary(&cfg));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_stale_socket_from_a_crashed_instance_is_replaced() {
    let dir = scratch("stale");
    let cfg = config(&dir, "app", Transport::Native);
    // Leave a dead socket file behind, as a killed process would.
    let sock = dir.join("app.sock");
    let dead = std::os::unix::net::UnixListener::bind(&sock).expect("bind");
    drop(dead); // closed, but the file remains
    assert!(sock.exists());
    let (server, rx) = serve(primary(&cfg));
    assert!(matches!(
        acquire(&cfg, &["x".into()]).expect("second"),
        Launch::Forwarded
    ));
    assert_eq!(
        rx.recv_timeout(T).expect("request").argv,
        vec!["x".to_string()]
    );
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_socket_and_its_directory_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("perms");
    let cfg = config(&dir, "app", Transport::Native);
    let p = primary(&cfg);
    let mode = std::fs::metadata(dir.join("app.sock"))
        .expect("sock")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o077,
        0,
        "socket must not be reachable by others: {mode:o}"
    );
    drop(p);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn different_apps_do_not_collide_and_ids_cannot_escape_the_directory() {
    let dir = scratch("ids");
    let a = primary(&config(&dir, "alpha", Transport::Loopback));
    let b = primary(&config(&dir, "beta", Transport::Loopback));
    let evil = primary(&config(&dir, "../../escape", Transport::Loopback));
    drop((a, b, evil));
    let parent = dir.parent().expect("parent");
    assert!(!parent.join("escape.port").exists());
    assert!(!parent.join("escape.lock").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_loopback_port_requires_the_secret_in_the_port_file() {
    let dir = scratch("token");
    let cfg = config(&dir, "app", Transport::Loopback);
    let (server, rx) = serve(primary(&cfg));
    let file = std::fs::read_to_string(dir.join("app.port")).expect("port file");
    let mut lines = file.lines();
    let port: u16 = lines.next().expect("port").parse().expect("number");
    let token = lines.next().expect("token").to_string();
    assert!(token.len() >= 32);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("app.port"))
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    let send = |line: String| -> String {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
        s.set_read_timeout(Some(T)).expect("timeout");
        s.write_all(line.as_bytes()).expect("write");
        let mut reply = String::new();
        let _ = s.read_to_string(&mut reply);
        reply
    };
    let bad = send("{\"v\":1,\"token\":\"wrong\",\"cmd\":\"show\",\"argv\":[\"evil\"]}\n".into());
    assert_eq!(bad.trim(), "err");
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "bad token must not deliver"
    );
    let good = send(format!(
        "{{\"v\":1,\"token\":\"{token}\",\"cmd\":\"show\",\"argv\":[\"fine\"]}}\n"
    ));
    assert_eq!(good.trim(), "ok");
    assert_eq!(
        rx.recv_timeout(T).expect("good request").argv,
        vec!["fine".to_string()]
    );
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn garbage_and_oversized_input_never_hurt_the_server() {
    for transport in transports() {
        let dir = scratch("garbage");
        let cfg = config(&dir, "app", transport);
        let (server, rx) = serve(primary(&cfg));
        // Raw connections that send junk, a huge line, and nothing at all.
        let junk: Vec<Vec<u8>> = vec![
            b"\x00\x01\x02 not json\n".to_vec(),
            vec![b'a'; 200_000],
            b"{\"v\":1,\"cmd\":\"show\",\"argv\":\"not-an-array\"}\n".to_vec(),
            b"{\"v\":99,\"cmd\":\"show\"}\n".to_vec(),
            b"".to_vec(),
        ];
        for bytes in junk {
            if let Some(mut s) = raw_connect(&dir, "app", transport) {
                let _ = s.write_all(&bytes);
                let _ = s.shutdown();
            }
        }
        assert!(matches!(
            acquire(&cfg, &["ok".into()]).expect("second"),
            Launch::Forwarded
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("request").argv,
            vec!["ok".to_string()]
        );
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }
}

trait Shutdown {
    fn shutdown(&mut self) -> std::io::Result<()>;
}

enum Raw {
    Tcp(std::net::TcpStream),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}
impl Write for Raw {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Raw::Tcp(s) => s.write(b),
            #[cfg(unix)]
            Raw::Unix(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Shutdown for Raw {
    fn shutdown(&mut self) -> std::io::Result<()> {
        match self {
            Raw::Tcp(s) => s.shutdown(std::net::Shutdown::Write),
            #[cfg(unix)]
            Raw::Unix(s) => s.shutdown(std::net::Shutdown::Write),
        }
    }
}

fn raw_connect(dir: &std::path::Path, app: &str, transport: Transport) -> Option<Raw> {
    match transport {
        Transport::Loopback => {
            let file = std::fs::read_to_string(dir.join(format!("{app}.port"))).ok()?;
            let port: u16 = file.lines().next()?.parse().ok()?;
            std::net::TcpStream::connect(("127.0.0.1", port))
                .ok()
                .map(Raw::Tcp)
        }
        #[cfg(unix)]
        Transport::Native => {
            std::os::unix::net::UnixStream::connect(dir.join(format!("{app}.sock")))
                .ok()
                .map(Raw::Unix)
        }
        #[cfg(not(unix))]
        Transport::Native => None,
    }
}

#[cfg(unix)]
#[test]
fn quitting_does_not_hang_when_the_socket_file_is_gone() {
    let dir = scratch("gone");
    let cfg = config(&dir, "app", Transport::Native);
    let (server, _rx) = serve(primary(&cfg));
    std::fs::remove_file(dir.join("app.sock")).expect("remove socket");
    let (done, dropped) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(server);
        let _ = done.send(());
    });
    dropped.recv_timeout(T).expect("drop returns");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dripping_client_does_not_block_later_launches() {
    for transport in transports() {
        let dir = scratch("drip");
        let cfg = config(&dir, "app", transport);
        let (server, rx) = serve(primary(&cfg));
        let mut slow = raw_connect(&dir, "app", transport).expect("connect");
        slow.write_all(b"{").expect("first byte");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let drip = std::thread::spawn(move || {
            // Each byte arrives well inside any per-read timeout.
            while !flag.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                if slow.write_all(b" ").is_err() {
                    break;
                }
            }
        });
        assert!(matches!(
            acquire(&cfg, &["ok".into()]).expect("second"),
            Launch::Forwarded
        ));
        assert_eq!(
            rx.recv_timeout(T).expect("request").argv,
            vec!["ok".to_string()]
        );
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        drip.join().expect("drip");
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn arguments_too_long_to_forward_fail_at_once() {
    for transport in transports() {
        let dir = scratch("long");
        let cfg = config(&dir, "app", transport);
        let (server, _rx) = serve(primary(&cfg));
        let argv = vec!["a".repeat(70_000)];
        assert_eq!(
            acquire(&cfg, &argv).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::InvalidInput)
        );
        drop(server);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn launch_requests_round_trip_through_user_events() {
    let req = LaunchRequest {
        command: "show".into(),
        argv: vec!["a b".into(), "\"quoted\"".into(), "ü".into()],
        cwd: Some("/tmp/x".into()),
    };
    let ev = rusty_gui::Event::User(rusty_gui::UserEvent {
        tag: LaunchRequest::TAG,
        data: req.encode(),
    });
    assert_eq!(LaunchRequest::from_event(&ev), Some(req));
    let other = rusty_gui::Event::User(rusty_gui::UserEvent {
        tag: 1,
        data: String::new(),
    });
    assert_eq!(LaunchRequest::from_event(&other), None);
}
