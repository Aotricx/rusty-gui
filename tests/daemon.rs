//! Detached daemons: survival after the starter exits, find and talk again, fd hygiene.
//!
//! The daemon fixture is this test binary re-executed in a mode selected by
//! `DAEMON_FIXTURE`: `serve` listens on a Unix socket, publishes it and echoes lines;
//! `fds` prints which descriptors above 2 it holds; `starter` plays the application that
//! spawns a daemon and then quits.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use rusty_gui::platform::daemon::{DaemonCommand, DaemonDir, Endpoint, publish_endpoint};
use rusty_gui::platform::process::kill_process_group;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-daemon-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir.canonicalize().expect("canonical")
}

/// Entry point of the fixture roles; a plain no-op test when not re-executed.
#[test]
fn fixture_role() {
    let Ok(role) = std::env::var("DAEMON_FIXTURE") else {
        return;
    };
    match role.as_str() {
        "serve" => {
            let sock = PathBuf::from(std::env::var("DAEMON_SOCKET").expect("socket"));
            let listener = UnixListener::bind(&sock).expect("bind");
            publish_endpoint(&Endpoint::Unix(sock)).expect("publish");
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                if reader.read_line(&mut line).is_ok() {
                    let _ = (&stream).write_all(format!("echo:{line}").as_bytes());
                }
            }
        }
        "fds" => {
            // Descriptor 3 must be the chosen one; nothing else above 2 may be open.
            let mut open = Vec::new();
            for fd in 3..256 {
                if std::fs::metadata(format!("/dev/fd/{fd}")).is_ok() {
                    open.push(fd);
                }
            }
            println!("OPEN={open:?}");
        }
        "starter" => {
            let dir = DaemonDir::new(std::env::var("DAEMON_DIR").expect("dir")).expect("dir");
            let exe = std::env::current_exe().expect("exe");
            let cmd = DaemonCommand::new(exe.to_str().expect("utf8"))
                .args(["--exact", "fixture_role", "--nocapture"])
                .env("DAEMON_FIXTURE", "serve")
                .env(
                    "DAEMON_SOCKET",
                    std::env::var("DAEMON_SOCKET").expect("socket"),
                );
            let record = dir
                .spawn("chat-host", cmd, Duration::from_secs(20))
                .expect("spawn");
            assert!(record.endpoint.is_some(), "daemon never published");
            // Quit immediately: the daemon must survive.
        }
        _ => {}
    }
}

fn starter(dir: &PathBuf, sock: &PathBuf) {
    let status = Command::new(std::env::current_exe().expect("exe"))
        .args(["--exact", "fixture_role", "--nocapture"])
        .env("DAEMON_FIXTURE", "starter")
        .env("DAEMON_DIR", dir)
        .env("DAEMON_SOCKET", sock)
        .status()
        .expect("run starter");
    assert!(status.success(), "starter failed");
}

fn ask(dir: &DaemonDir, text: &str) -> String {
    let mut stream = dir.connect("chat-host").expect("connect");
    stream
        .write_all(format!("{text}\n").as_bytes())
        .expect("write");
    let mut out = String::new();
    BufReader::new(&mut stream)
        .read_line(&mut out)
        .expect("read");
    out
}

#[test]
fn daemon_survives_its_starter_and_is_found_and_talked_to_again() {
    let root = scratch("survive");
    let dir = DaemonDir::new(root.join("daemons")).expect("dir");
    let sock = root.join("d.sock");
    starter(&root.join("daemons"), &sock);
    // The starter process is gone; the daemon must still be there.
    let record = dir.find("chat-host").expect("find").expect("daemon alive");
    assert_eq!(record.endpoint, Some(Endpoint::Unix(sock)));
    assert_eq!(ask(&dir, "hello"), "echo:hello\n");
    assert_eq!(ask(&dir, "again"), "echo:again\n");
    // Own session and group: the daemon leads its own process group.
    let all = rusty_gui::platform::proctable::list(None).expect("table");
    let me = all.iter().find(|p| p.pid == record.pid).expect("in table");
    assert_eq!(me.pgid, Some(record.pid), "setsid made it a group leader");
    kill_process_group(record.pid).expect("stop daemon");
    let end = Instant::now() + Duration::from_secs(5);
    while dir.find("chat-host").expect("find").is_some() {
        assert!(Instant::now() < end, "record never went stale");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !root.join("daemons/chat-host.json").exists(),
        "stale record removed"
    );
}

#[test]
fn second_spawn_of_a_live_name_is_refused_and_bad_names_rejected() {
    let root = scratch("dupe");
    let dir = DaemonDir::new(root.join("daemons")).expect("dir");
    starter(&root.join("daemons"), &root.join("d.sock"));
    let exe = std::env::current_exe().expect("exe");
    let again = dir.spawn(
        "chat-host",
        DaemonCommand::new(exe.to_str().expect("utf8")),
        Duration::from_secs(1),
    );
    assert_eq!(
        again.expect_err("duplicate").kind(),
        std::io::ErrorKind::AlreadyExists
    );
    let bad = dir.spawn(
        "../evil",
        DaemonCommand::new("/bin/sh"),
        Duration::from_secs(1),
    );
    assert_eq!(
        bad.expect_err("bad name").kind(),
        std::io::ErrorKind::InvalidInput
    );
    let pid = dir.find("chat-host").expect("find").expect("alive").pid;
    kill_process_group(pid).expect("stop");
}

#[test]
fn a_recycled_pid_is_not_mistaken_for_the_daemon() {
    let root = scratch("recycle");
    let dir = DaemonDir::new(root.join("daemons")).expect("dir");
    // A record naming a live pid (ours) with a token we never gave it.
    std::fs::write(
        root.join("daemons/ghost.json"),
        format!(
            r#"{{"name":"ghost","pid":{},"token":"deadbeef"}}"#,
            std::process::id()
        ),
    )
    .expect("write");
    assert_eq!(dir.find("ghost").expect("find"), None);
}

#[test]
fn the_record_holds_the_start_time_and_a_pid_started_at_another_time_is_not_the_daemon() {
    let root = scratch("started");
    let dir = DaemonDir::new(root.join("daemons")).expect("dir");
    starter(&root.join("daemons"), &root.join("d.sock"));
    let record = dir.find("chat-host").expect("find").expect("alive");
    let all = rusty_gui::platform::proctable::list(None).expect("table");
    let me = all.iter().find(|p| p.pid == record.pid).expect("in table");
    assert!(record.started.is_some(), "start time recorded");
    assert_eq!(record.started, me.start_time_ms);
    // The same pid and token with another start time is a recycled pid.
    let path = root.join("daemons/chat-host.json");
    let text = std::fs::read_to_string(&path).expect("read");
    let started = record.started.expect("started");
    let forged = text.replace(
        &format!("\"started\":{started}"),
        &format!("\"started\":{}", started + 60_000),
    );
    assert_ne!(forged, text, "the record names the start time");
    std::fs::write(&path, forged).expect("write");
    assert_eq!(dir.find("chat-host").expect("find"), None);
    kill_process_group(record.pid).expect("stop");
}

#[test]
fn only_the_chosen_descriptors_are_inherited() {
    let root = scratch("fds");
    let dir = DaemonDir::new(root.join("daemons")).expect("dir");
    let log = root.join("fds.log");
    // A descriptor WITHOUT close-on-exec would leak into an ordinary child.
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    let leak = std::fs::File::open("/etc/hosts").expect("leak candidate");
    // SAFETY: F_SETFD (2) on a descriptor we own, clearing FD_CLOEXEC.
    assert_eq!(
        unsafe { fcntl(std::os::fd::AsRawFd::as_raw_fd(&leak), 2, 0) },
        0
    );
    let chosen = std::fs::File::open("/etc/hosts").expect("chosen");
    let exe = std::env::current_exe().expect("exe");
    let cmd = DaemonCommand::new(exe.to_str().expect("utf8"))
        .args(["--exact", "fixture_role", "--nocapture"])
        .env("DAEMON_FIXTURE", "fds")
        .log(&log)
        .inherit(chosen.into());
    let record = dir
        .spawn("fds", cmd, Duration::from_millis(1))
        .expect("spawn");
    let end = Instant::now() + Duration::from_secs(10);
    let mut text = String::new();
    while !text.contains("OPEN=") {
        text.clear();
        std::fs::File::open(&log)
            .and_then(|mut f| f.read_to_string(&mut text))
            .ok();
        assert!(Instant::now() < end, "daemon printed nothing: {text}");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(leak);
    // Exactly the chosen descriptor, as fd 3, and nothing else.
    assert!(text.contains("OPEN=[3]"), "{text}");
    let _ = kill_process_group(record.pid);
}
