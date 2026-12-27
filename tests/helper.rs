//! A tool of the system that waits for a person ends in time, and with the application.
#![cfg(unix)]
use rusty_gui::platform::helper;
use rusty_gui::platform::process::{ExitWatch, GroupSignal, WaitOutcome, signal_process};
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

// In the disposable application only, let the tool run while its launching thread
// loses the processor after fork. Give it back as the application starts to exit.
static LAUNCHER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();

unsafe extern "C" {
    fn pthread_atfork(
        prepare: Option<extern "C" fn()>,
        parent: extern "C" fn(),
        child: Option<extern "C" fn()>,
    ) -> i32;
    fn atexit(callback: extern "C" fn()) -> i32;
}

extern "C" fn pause_launcher() {
    std::thread::park();
}

extern "C" fn resume_launcher() {
    if let Some(thread) = LAUNCHER.get() {
        thread.unpark();
    }
}

fn run_application(limit: Duration) -> ! {
    std::thread::spawn(move || {
        if limit == LONG {
            LAUNCHER.set(std::thread::current()).unwrap();
            // SAFETY: the callback runs only in the parent, on the thread calling fork.
            let registered = unsafe { pthread_atfork(None, pause_launcher, None) };
            assert_eq!(registered, 0);
        }
        // Its number goes to the test through the output both inherit.
        let script = "echo tool $$ >&2; exec sleep 50 2>&-";
        let _ = helper::run(&mut sh(script), b"", limit);
    });
    // The test says when, by any line, or by the end of this process.
    let _ = std::io::stdin().read(&mut [0; 8]);
    // SAFETY: this runs first on exit and wakes only our own thread.
    assert_eq!(unsafe { atexit(resume_launcher) }, 0);
    std::process::exit(0);
}

fn application(limit: u64) -> (std::process::Child, u32) {
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "no_tool_stays_behind_an_application_that_is_gone",
        ])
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

fn ends(pid: u32, watch: ExitWatch) {
    if watch.wait_timeout(Duration::from_secs(10)).unwrap() != WaitOutcome::Exited {
        let _ = signal_process(pid, GroupSignal::Kill);
        panic!("the tool {pid} still waits");
    }
}

#[test]
fn no_tool_stays_behind_an_application_that_is_gone() {
    if let Ok(limit) = std::env::var(PART) {
        run_application(Duration::from_millis(limit.parse().unwrap()));
    }
    // It quits, long before the limit.
    let (mut app, tool) = application(60_000);
    let (watch, _) = ExitWatch::new(tool).unwrap();
    let (quitting, _) = ExitWatch::new(app.id()).unwrap();
    app.stdin.take().unwrap().write_all(b"quit\n").unwrap();
    if quitting.wait_timeout(Duration::from_secs(10)).unwrap() != WaitOutcome::Exited {
        let _ = app.kill();
        let _ = app.wait();
        let _ = signal_process(tool, GroupSignal::Kill);
        panic!("the application could not quit during launch");
    }
    assert!(app.wait().unwrap().success());
    ends(tool, watch);
    // It is killed and can do nothing more. The tool still knows its limit.
    let (mut app, tool) = application(400);
    let (watch, _) = ExitWatch::new(tool).unwrap();
    app.kill().unwrap();
    app.wait().unwrap();
    ends(tool, watch);
}
