//! A tool of the system that waits for a person ends in time, and with the application.
#![cfg(unix)]
use rusty_gui::platform::helper;
use std::io::{ErrorKind, Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

const LONG: Duration = Duration::from_secs(60);

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]).stdout(Stdio::piped());
    command
}

#[test]
fn a_tool_that_answers_is_heard_and_one_that_waits_is_ended() {
    let heard = helper::run(&mut sh("read a; echo \"$a!\"; exit 3"), b"yes\n", LONG).unwrap();
    assert_eq!(heard.stdout, b"yes!\n");
    assert_eq!(heard.status.code(), Some(3));
    // It hangs as `security` does behind a question nobody answers.
    let short = Duration::from_millis(200);
    let waited = helper::run(&mut sh("exec sleep 50"), b"", short).unwrap_err();
    assert_eq!(waited.kind(), ErrorKind::TimedOut);
}

/// The tool is gone, but what it left behind holds its output open.
#[test]
fn what_a_tool_said_is_there_as_soon_as_it_has_ended() {
    let began = std::time::Instant::now();
    let heard = helper::run(&mut sh("sleep 20 & echo $!"), b"", LONG).unwrap();
    assert!(began.elapsed() < Duration::from_secs(10));
    let left = String::from_utf8(heard.stdout).unwrap();
    let ended = Command::new("kill").arg(left.trim()).status().unwrap();
    assert!(ended.success(), "it was still there: {left}");
}

const PART: &str = "HELPER_TEST_PART";

/// The application in the test below, with a tool that waits. Only that test starts it.
#[test]
fn application_that_quits_while_a_tool_waits() {
    let Ok(limit) = std::env::var(PART) else {
        return;
    };
    let limit = Duration::from_millis(limit.parse().unwrap());
    std::thread::spawn(move || {
        // Its number goes to the test through the output both inherit.
        let script = "echo tool $$ >&2; exec sleep 50 2>&-";
        let _ = helper::run(&mut sh(script), b"", limit);
    });
    // The test says when, by any line, or by the end of this process.
    let _ = std::io::stdin().read(&mut [0; 8]);
    std::process::exit(0);
}

fn application(limit: u64) -> (std::process::Child, i32) {
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "application_that_quits_while_a_tool_waits"])
        .args(["--nocapture", "--test-threads=1"])
        .env(PART, limit.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    let mut pipe = app.stderr.take().unwrap();
    let mut one = [0];
    while !(said.contains("tool ") && said.ends_with('\n')) {
        assert_eq!(
            pipe.read(&mut one).unwrap(),
            1,
            "it started no tool: {said}"
        );
        said.push(one[0] as char);
    }
    let pid = said.rsplit("tool ").next().unwrap().trim().parse();
    (app, pid.unwrap())
}

fn ends(pid: i32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    for _ in 0..1000 {
        // SAFETY: signal 0 only asks whether the process exists.
        if unsafe { kill(pid, 0) } != 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the tool {pid} still waits");
}

#[test]
fn no_tool_stays_behind_an_application_that_is_gone() {
    // It quits, long before the limit.
    let (mut app, tool) = application(60_000);
    app.stdin.take().unwrap().write_all(b"quit\n").unwrap();
    app.wait().unwrap();
    ends(tool);
    // It is killed and can do nothing more. The tool still knows its limit.
    let (mut app, tool) = application(400);
    app.kill().unwrap();
    app.wait().unwrap();
    ends(tool);
}
