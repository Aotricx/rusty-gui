//! Process table: listing, marker lookup and listening ports against fixture children.
//!
//! The fixture is this test binary re-executed with `PROCTABLE_FIXTURE=listen` through a
//! `/bin/sh` wrapper, so the table has a shell with a grandchild that holds a listening
//! socket and inherits a marker environment variable. Linux and macOS run these live.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(any(target_os = "linux", target_os = "macos"))]

use rusty_gui::platform::proctable::{self, Marker, Support};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MARKER: &str = "RUSTY_GUI_PROCTABLE_MARK";

/// Not a test when run normally. When the parent re-executes this binary with the fixture
/// variable set, it listens, prints its port and sleeps until killed.
#[test]
fn fixture_listener() {
    if std::env::var("PROCTABLE_FIXTURE").as_deref() != Ok("listen") {
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    // libtest has printed "test name ... " without a newline: start a fresh line.
    println!("\nPORT={port}");
    std::thread::sleep(Duration::from_secs(300));
}

struct Fixture {
    shell: Child,
    port: u16,
    value: String,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = rusty_gui::platform::process::kill_process_group(self.shell.id());
        let _ = self.shell.wait();
    }
}

fn spawn_fixture(tag: &str) -> Fixture {
    let exe = std::env::current_exe().expect("exe");
    let value = format!(
        "{tag}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos())
    );
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg("\"$FIXTURE_EXE\" --exact fixture_listener --nocapture --test-threads=1 & wait")
        .env("FIXTURE_EXE", &exe)
        .env("PROCTABLE_FIXTURE", "listen")
        .env(MARKER, &value)
        .stdout(Stdio::piped());
    let mut shell = rusty_gui::platform::process::spawn_group_leader(&mut cmd).expect("spawn");
    let mut lines = BufReader::new(shell.stdout.take().expect("stdout"));
    let mut line = String::new();
    let end = Instant::now() + Duration::from_secs(20);
    let port = loop {
        line.clear();
        assert!(
            lines.read_line(&mut line).expect("read") > 0,
            "fixture died"
        );
        if let Some(p) = line.trim().strip_prefix("PORT=") {
            break p.parse().expect("port");
        }
        assert!(Instant::now() < end, "fixture never reported a port");
    };
    Fixture { shell, port, value }
}

#[test]
fn finds_fixture_by_marker_with_tree_fields() {
    let fx = spawn_fixture("find");
    let found = proctable::find_by_marker(MARKER, &fx.value).expect("table");
    let child = found
        .iter()
        .find(|p| p.pid != fx.shell.id())
        .expect("child");
    assert_eq!(child.ppid, fx.shell.id());
    assert_eq!(child.pgid, Some(fx.shell.id()), "the shell leads the group");
    // macOS hides the environment of Apple-signed system binaries such as /bin/sh, so the
    // shell itself is found only where the OS lets us read it.
    if let Some(shell) = found.iter().find(|p| p.pid == fx.shell.id()) {
        assert_eq!(shell.marker, Marker::Value(fx.value.clone()));
        let argv = shell.argv.as_ref().expect("argv readable for own child");
        assert_eq!(argv.first().map(String::as_str), Some("/bin/sh"));
        assert!(shell.cwd.is_some());
    } else {
        let all = proctable::list(Some(MARKER)).expect("table");
        let shell = all
            .iter()
            .find(|p| p.pid == fx.shell.id())
            .expect("shell is listed");
        assert_eq!(
            shell.marker,
            Marker::Unreadable,
            "hidden, not reported as unset"
        );
        assert_eq!(shell.pgid, Some(shell.pid));
    }
    let child_argv = child.argv.as_ref().expect("child argv");
    assert!(child_argv.iter().any(|a| a == "fixture_listener"));
    assert!(
        proctable::find_by_marker(MARKER, "no-such-value")
            .expect("table")
            .is_empty()
    );
}

#[test]
fn listing_reports_marker_state_for_every_process() {
    let fx = spawn_fixture("state");
    let all = proctable::list(Some(MARKER)).expect("table");
    assert!(all.len() > 3);
    assert!(all.iter().any(|p| p.pid == std::process::id()));
    let me = all
        .iter()
        .find(|p| p.pid == std::process::id())
        .expect("self");
    assert_eq!(me.marker, Marker::Unset, "this test process has no marker");
    let theirs = all
        .iter()
        .find(|p| p.pid != fx.shell.id() && p.ppid == fx.shell.id());
    assert!(matches!(
        theirs.expect("fixture child").marker,
        Marker::Value(_)
    ));
    // Without a marker variable nothing reads environments.
    let bare = proctable::list(None).expect("table");
    assert!(bare.iter().all(|p| p.marker == Marker::Unset));
}

#[test]
fn finds_listening_port_per_pid_and_in_bulk() {
    let fx = spawn_fixture("ports");
    let found = proctable::find_by_marker(MARKER, &fx.value).expect("table");
    let child = found
        .iter()
        .find(|p| p.pid != fx.shell.id())
        .expect("child");
    let ports = proctable::listening_ports_of(child.pid).expect("ports");
    assert!(ports.contains(&fx.port), "{ports:?} vs {}", fx.port);
    assert!(
        proctable::listening_ports_of(fx.shell.id())
            .expect("ports")
            .is_empty(),
        "the wrapper shell holds no sockets"
    );
    let all = proctable::listening_ports().expect("bulk");
    assert!(
        all.iter()
            .any(|l| l.pid == child.pid && l.port == fx.port && l.address.is_loopback()),
        "bulk listing missed the fixture: {:?}",
        all.iter()
            .filter(|l| l.pid == child.pid)
            .collect::<Vec<_>>()
    );
}

#[test]
fn group_kill_removes_fixture_from_the_table() {
    let fx = spawn_fixture("gone");
    let value = fx.value.clone();
    drop(fx);
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if proctable::find_by_marker(MARKER, &value)
            .expect("table")
            .is_empty()
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "fixture still listed after group kill"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn capabilities_are_reported_honestly() {
    let caps = proctable::capabilities();
    assert_eq!(caps.pid, Support::Full);
    assert_ne!(caps.ports, Support::Unavailable);
    assert!(!caps.notes.is_empty());
    assert_eq!(caps.env, Support::SameUser);
    assert_eq!(caps.cwd, Support::SameUser);
}

#[test]
fn unreadable_processes_do_not_fail_the_listing() {
    // pid 1 is owned by another user: it must be listed with its hidden fields marked.
    let all = proctable::list(Some(MARKER)).expect("table");
    if let Some(init) = all.iter().find(|p| p.pid == 1) {
        if init.argv.is_none() {
            assert_ne!(
                init.marker,
                Marker::Unset,
                "unreadable must not read as unset"
            );
        }
    }
}

fn now_ms() -> u64 {
    std::time::UNIX_EPOCH.elapsed().expect("clock").as_millis() as u64
}

#[test]
fn start_time_is_reported_for_every_process_and_never_changes() {
    assert_eq!(proctable::capabilities().start_time, Support::Full);
    let first = proctable::list(None).expect("table");
    assert!(first.iter().all(|p| p.start_time_ms.is_some()));
    let me = std::process::id();
    let mine = |list: &[proctable::ProcessInfo]| {
        list.iter()
            .find(|p| p.pid == me)
            .and_then(|p| p.start_time_ms)
    };
    let started = mine(&first).expect("own start time");
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(mine(&proctable::list(None).expect("table")), Some(started));
    // Linux counts from the whole-second boot time, so allow a second either way.
    assert!(started <= now_ms() + 1000);
}

#[test]
fn start_time_places_a_fresh_child_at_its_spawn_instant() {
    let before = now_ms();
    let mut child = Command::new("sleep").arg("60").spawn().expect("spawn");
    let after = now_ms();
    let listed = proctable::list(None).expect("table");
    let start = listed
        .iter()
        .find(|p| p.pid == child.id())
        .and_then(|p| p.start_time_ms)
        .expect("child start time");
    let _ = child.kill();
    let _ = child.wait();
    assert!(start + 1100 >= before, "{start} vs spawn at {before}");
    assert!(start <= after + 1100, "{start} vs spawn done at {after}");
}

/// A helper that leaves its parent, its group and its session is still a helper; programs of
/// other origin are not, whether or not they show their environment.
#[test]
fn origins_keep_a_detached_helper_and_rule_out_strangers() {
    let ours = spawn_fixture("ours");
    let theirs = spawn_fixture("theirs");
    let child = |fx: &Fixture| {
        proctable::find_by_marker(MARKER, &fx.value)
            .expect("table")
            .iter()
            .find(|p| p.pid != fx.shell.id())
            .expect("child")
            .pid
    };
    let (mine, other) = (child(&ours), child(&theirs));
    let origins = proctable::origins().expect("origins");
    let root = ours.shell.id();
    assert!(!origins.unrelated(root, root));
    assert!(!origins.unrelated(mine, root));
    assert!(origins.unrelated(1, root), "the first process is older");
    if cfg!(target_os = "macos") {
        // Linux keeps start times in steps of 10 ms, too coarse for programs started together.
        let parent = std::process::id();
        assert!(origins.unrelated(parent, root), "its own parent");
        assert!(origins.unrelated(other, root), "started by somebody else");
    }

    // A helper whose own parent has gone still belongs to the program above it.
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg("(sleep 300 >/dev/null & echo $!); read line")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut shell = rusty_gui::platform::process::spawn_group_leader(&mut cmd).expect("spawn");
    let mut line = String::new();
    BufReader::new(shell.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("read");
    let orphan: u32 = line.trim().parse().expect("pid");
    let left = || {
        let all = proctable::list(None).expect("table");
        all.iter().any(|p| p.pid == orphan && p.ppid != shell.id())
    };
    let end = Instant::now() + Duration::from_secs(60);
    while !left() {
        assert!(Instant::now() < end, "the helper never lost its parent");
        std::thread::sleep(Duration::from_millis(5));
    }
    let origins = proctable::origins().expect("origins");
    assert!(!origins.unrelated(orphan, shell.id()));
    // One that ended is out, even before anybody has read its exit code.
    let _ = rusty_gui::platform::process::kill_process_group(shell.id());
    let end = Instant::now() + Duration::from_secs(60);
    while !proctable::origins()
        .expect("origins")
        .unrelated(shell.id(), std::process::id())
    {
        assert!(Instant::now() < end, "a program that ended still counts");
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = shell.wait();
}
