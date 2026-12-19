//! Termination signals delivered to a real child process running `examples/signal_fixture`.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};

fn fixture(count: u32) -> (Child, BufReader<ChildStdout>) {
    // `cargo test` (not `--test signals` alone) builds examples next to the test binaries,
    // either beside `deps` or, with a separate build directory, under the profile directory.
    let name = format!("signal_fixture{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().expect("exe");
    let path: PathBuf = exe
        .ancestors()
        .map(|dir| dir.join("examples").join(&name))
        .find(|candidate| candidate.is_file())
        .expect("examples/signal_fixture is built by `cargo test` or `cargo build --example signal_fixture`");
    let mut cmd = Command::new(path);
    cmd.arg(count.to_string()).stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP: Ctrl+Break targets it
    }
    let mut child = cmd.spawn().expect("spawn fixture");
    let mut out = BufReader::new(child.stdout.take().expect("stdout"));
    assert_eq!(
        line(&mut out),
        "IDLE",
        "a timed wait with no signal is None"
    );
    assert_eq!(line(&mut out), "READY");
    (child, out)
}

fn line(out: &mut BufReader<ChildStdout>) -> String {
    let mut text = String::new();
    assert!(out.read_line(&mut text).expect("read") > 0, "fixture died");
    text.trim().to_owned()
}

#[cfg(unix)]
mod unix {
    use super::*;
    use rusty_gui::platform::process::{GroupSignal, signal_process};
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn hup_int_and_term_arrive_in_order_and_the_process_exits_cleanly() {
        let (mut child, mut out) = fixture(3);
        for (signal, name) in [
            (GroupSignal::Hup, "Hangup"),
            (GroupSignal::Int, "Interrupt"),
            (GroupSignal::Term, "Terminate"),
        ] {
            signal_process(child.id(), signal).expect("send");
            assert_eq!(line(&mut out), format!("GOT {name}"));
        }
        let status = child.wait().expect("wait");
        assert!(
            status.success(),
            "no signal may kill the fixture: {status:?}"
        );
        assert_eq!(status.signal(), None);
    }

    #[test]
    fn signals_sent_back_to_back_are_queued_not_lost() {
        let (mut child, mut out) = fixture(2);
        signal_process(child.id(), GroupSignal::Hup).expect("send");
        signal_process(child.id(), GroupSignal::Term).expect("send");
        // POSIX does not order different signals that are pending together.
        let mut got = [line(&mut out), line(&mut out)];
        got.sort();
        assert_eq!(got, ["GOT Hangup", "GOT Terminate"]);
        assert!(child.wait().expect("wait").success());
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    }

    /// Needs a console shared with the test runner; `cargo test` from a terminal has one.
    #[test]
    fn ctrl_break_arrives_as_break() {
        let (mut child, mut out) = fixture(1);
        // SAFETY: plain call; the child is the leader of its own process group.
        assert_ne!(unsafe { GenerateConsoleCtrlEvent(1, child.id()) }, 0);
        assert_eq!(line(&mut out), "GOT Break");
        assert!(child.wait().expect("wait").success());
    }
}
