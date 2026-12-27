//! Programs that go on when the application that started them has gone, on Windows. The program is
//! this test in another role, chosen by `DAEMON_FIXTURE`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::daemon::{DaemonCommand, DaemonDir, Endpoint, publish_endpoint};
use rusty_gui::platform::process::{
    group_alive, kill_process_group, release_process_group, spawn_group_leader,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(30);

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-daemon-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn own_program() -> String {
    let exe = std::env::current_exe().expect("exe");
    exe.to_str().expect("utf8").to_owned()
}

/// The roles; an empty test when nobody asked for one.
#[test]
fn fixture_role() {
    let Ok(role) = std::env::var("DAEMON_FIXTURE") else {
        return;
    };
    let dir = || PathBuf::from(std::env::var_os("DAEMON_DIR").expect("dir"));
    match role.as_str() {
        "serve" => {
            // Nobody waits longer for a test that failed.
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(120));
                std::process::exit(1);
            });
            println!("serving in {:?}", std::env::current_dir().expect("dir"));
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
            let address = listener.local_addr().expect("address");
            publish_endpoint(&Endpoint::Tcp(address)).expect("publish");
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_ok() {
                    let _ = (&stream).write_all(format!("echo:{line}").as_bytes());
                }
            }
        }
        "starter" => {
            let command = DaemonCommand::new(own_program())
                .args(["--exact", "fixture_role", "--nocapture"])
                .env("DAEMON_FIXTURE", "serve")
                .cwd(dir())
                .log(dir().join("log"));
            let dir = DaemonDir::new(dir()).expect("dir");
            let record = dir.spawn("chat-host", command, LONG).expect("spawn");
            assert!(record.endpoint.is_some(), "it never published");
        }
        // As every other program is started, for comparison.
        "ordinary starter" => {
            let mut ping = Command::new("ping");
            ping.args(["-n", "60", "127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let pid = ping.spawn().expect("spawn").id();
            std::fs::write(dir().join("pid"), pid.to_string()).expect("tell");
        }
        other => panic!("no role {other}"),
    }
}

fn starter(role: &str, dir: &Path) -> Command {
    let mut command = Command::new(own_program());
    command
        .args(["--exact", "fixture_role", "--nocapture"])
        .env("DAEMON_FIXTURE", role)
        .env("DAEMON_DIR", dir);
    command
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

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !ready() {
        assert!(Instant::now() < end, "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_daemon_survives_its_starter_and_is_found_and_talked_to_again() {
    let root = scratch("survive");
    let status = starter("starter", &root).status().expect("run");
    assert!(status.success());
    let dir = DaemonDir::new(&root).expect("dir");
    let record = dir.find("chat-host").expect("find").expect("it runs");
    assert!(record.started.is_some(), "the start time tells it apart");
    assert_eq!(ask(&dir, "hello"), "echo:hello\n");
    assert_eq!(ask(&dir, "again"), "echo:again\n");
    let log = std::fs::read_to_string(root.join("log")).expect("log");
    assert!(log.contains("serving in"), "its output goes to the log");
    assert!(log.contains("rg-daemon-survive"), "it runs in its folder");

    let again = dir.spawn("chat-host", DaemonCommand::new("cmd"), LONG);
    let again = again.expect_err("one of that name runs");
    assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);

    kill_process_group(record.pid).expect("end it");
    wait_until("the record goes with it", || {
        dir.find("chat-host").expect("find").is_none()
    });
    assert!(!root.join("chat-host.json").exists());
    wait_until("its folder is free", || {
        std::fs::remove_dir_all(&root).is_ok()
    });
}

#[test]
fn a_program_that_ends_at_once_is_told_at_once() {
    let root = scratch("early");
    let dir = DaemonDir::new(&root).expect("dir");
    let command = DaemonCommand::new("cmd").args(["/d", "/c", "exit", "3"]);
    let began = Instant::now();
    let error = dir.spawn("early", command, LONG).expect_err("it ended");
    assert!(began.elapsed() < LONG / 2);
    assert!(error.to_string().contains("before readiness"), "{error}");
    assert!(!root.join("early.json").exists());
    let _ = std::fs::remove_dir_all(root);
}

/// Whether what `role` starts keeps the output of the starter open after its end.
fn keeps_the_output_open(role: &str, dir: &Path) -> bool {
    let mut starter = starter(role, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("run");
    let mut output = starter.stdout.take().expect("pipe");
    let (tell, closed) = mpsc::channel();
    std::thread::spawn(move || tell.send(output.read_to_end(&mut Vec::new())));
    assert!(starter.wait().expect("reap").success());
    closed.recv_timeout(Duration::from_secs(5)).is_err()
}

/// A shell and every program that collects the output of another wait for the end of that output.
/// They waited as long as the daemon ran.
#[test]
fn a_daemon_does_not_keep_the_output_of_its_starter_open() {
    let root = scratch("pipe");
    let ordinary = keeps_the_output_open("ordinary starter", &root);
    let ping = std::fs::read_to_string(root.join("pid")).expect("pid");
    let ping: u32 = ping.parse().expect("pid");
    assert!(group_alive(ping));
    kill_process_group(ping).expect("end it");
    assert!(ordinary, "Windows hands the pipe on by itself");

    let kept = keeps_the_output_open("starter", &root);
    let dir = DaemonDir::new(&root).expect("dir");
    let record = dir.find("chat-host").expect("find").expect("it runs");
    kill_process_group(record.pid).expect("end it");
    assert!(!kept, "the daemon has the pipe of its starter");
    wait_until("its folder is free", || {
        std::fs::remove_dir_all(&root).is_ok()
    });
}

/// Nothing leaves a job that forbids it, and those of this library do.
#[test]
fn a_daemon_started_inside_a_job_of_this_library_ends_with_it() {
    let root = scratch("job");
    let mut leader = spawn_group_leader(&mut starter("starter", &root)).expect("run");
    assert!(leader.wait().expect("reap").success());
    let dir = DaemonDir::new(&root).expect("dir");
    assert_eq!(ask(&dir, "hello"), "echo:hello\n");
    release_process_group(leader.id());
    wait_until("it ends with the job", || {
        dir.find("chat-host").expect("find").is_none()
    });
    wait_until("its folder is free", || {
        std::fs::remove_dir_all(&root).is_ok()
    });
}
