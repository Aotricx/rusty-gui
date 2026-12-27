//! Process groups and interruptible child-exit waits.

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use rusty_gui::platform::process::{
    ExitWatch, GroupSignal, WaitOutcome, WatchStrategy, assign_to_kill_on_close_job, group_alive,
    kill_process_group, process_group_members, signal_process, spawn_group_leader,
    terminate_process,
};
use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only probes for existence.
    unsafe { kill(pid as i32, 0) == 0 }
}

fn sleeper(seconds: &str) -> std::process::Child {
    spawn_group_leader(Command::new("sleep").arg(seconds)).expect("spawn sleep")
}

/// The system stops a program of another group that reads from the terminal. A login shell does,
/// so an app started from a terminal waited for it in vain.
#[test]
fn a_child_of_a_program_in_a_terminal_does_not_stop_at_the_terminal() {
    const INSIDE: &str = "RUSTY_GUI_TEST_IN_TERMINAL";
    if std::env::var_os(INSIDE).is_none() {
        let itself = std::env::current_exe().expect("this program");
        let name = "a_child_of_a_program_in_a_terminal_does_not_stop_at_the_terminal";
        let command = rusty_gui::terminal::pty::PtyCommand::new(itself.to_string_lossy())
            .args(["--exact", name, "--nocapture"])
            .env(INSIDE, "1");
        let mut pty =
            rusty_gui::terminal::pty::PosixPty::spawn_command(&command, None).expect("a terminal");
        let end = Instant::now() + Duration::from_secs(20);
        let mut said = String::new();
        while !pty.output_closed() && Instant::now() < end {
            said += &String::from_utf8_lossy(&pty.wait_output(Duration::from_millis(50)));
        }
        assert!(said.contains("1 passed"), "{said}");
        return;
    }
    let mut command = Command::new("sh");
    command.args(["-c", "read line < /dev/tty; exit 0"]);
    let mut child = spawn_group_leader(&mut command).expect("spawn");
    let (watch, _) = ExitWatch::new(child.id()).expect("watch");
    let ended = watch.wait_timeout(Duration::from_secs(5));
    let _ = kill_process_group(child.id());
    let _ = child.wait();
    assert_eq!(ended.expect("wait"), WaitOutcome::Exited);
}

/// macOS makes a pipe first and closes it to children a moment later. A process that another thread
/// started in between kept it, and the window of an app that waited for its end never came. Here
/// the moment stands still.
#[cfg(target_os = "macos")]
#[test]
fn a_process_that_stays_keeps_no_pipe_of_another_thread_open() {
    use rusty_gui::platform::helper::limited;
    use rusty_gui::platform::process::inherit_nothing;
    use rusty_gui::terminal::pty::{PosixPty, PtyCommand};
    use std::io::Read;
    use std::os::fd::{AsRawFd, OwnedFd};
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    let still_open = |start: &dyn Fn() -> u32| {
        let (mut read, write) = std::os::unix::net::UnixStream::pair().expect("pair");
        let write = OwnedFd::from(write);
        // SAFETY: opens the number of a pipe of this test to children (F_SETFD).
        assert_eq!(unsafe { fcntl(write.as_raw_fd(), 2, 0) }, 0);
        let pid = start();
        drop(write);
        let (tell, end) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(read.read(&mut [0; 1]).map_err(|e| e.kind())));
        let open = end.recv_timeout(Duration::from_secs(5)).is_err();
        assert!(alive(pid), "it still runs");
        // SAFETY: ends the process this test started.
        unsafe { kill(pid as i32, 9) };
        open
    };
    let sleep = || {
        let mut command = Command::new("/bin/sleep");
        command.arg("30");
        command
    };
    let id = |child: std::io::Result<std::process::Child>| child.expect("spawn").id();
    assert!(still_open(&|| id(sleep().spawn())), "the fault is there");
    assert!(!still_open(&|| id(inherit_nothing(&mut sleep()).spawn())));
    assert!(!still_open(&|| id(spawn_group_leader(&mut sleep()))));
    let long = Duration::from_secs(60);
    assert!(!still_open(&|| id(limited(&mut sleep(), long).spawn())));
    let terminal = std::cell::RefCell::new(None);
    assert!(!still_open(&|| {
        let command = PtyCommand::new("/bin/sleep").args(["30"]);
        let pty = PosixPty::spawn_command(&command, None).expect("terminal");
        terminal.borrow_mut().insert(pty).pid()
    }));
}

#[test]
fn killing_a_group_takes_the_leader_and_its_grandchildren() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "sleep 60 & echo $!; wait"])
        .stdout(Stdio::piped());
    let mut child = spawn_group_leader(&mut cmd).expect("spawn");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("grandchild pid");
    let grandchild: u32 = line.trim().parse().expect("pid");
    assert!(alive(grandchild));

    kill_process_group(child.id()).expect("kill group");
    let status = child.wait().expect("reap leader");
    assert_eq!(status.signal(), Some(9), "leader died of SIGKILL");
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(grandchild) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive(grandchild), "grandchild must die with the group");
}

#[test]
fn dangerous_group_ids_are_refused() {
    for pgid in [0u32, 1, u32::MAX, i32::MAX as u32 + 1] {
        let err = kill_process_group(pgid).expect_err("refused");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "{pgid}");
    }
}

#[test]
fn killing_a_group_that_is_gone_reports_not_found() {
    let mut child = sleeper("60");
    let pgid = child.id();
    kill_process_group(pgid).expect("first kill");
    child.wait().expect("reap");
    // macOS may take a moment longer to forget the group than to give the status.
    let end = Instant::now() + Duration::from_secs(5);
    while group_alive(pgid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    let err = kill_process_group(pgid).expect_err("gone");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

fn each_strategy(f: impl Fn(WatchStrategy)) {
    f(WatchStrategy::Native);
    f(WatchStrategy::Polling);
}

#[test]
fn waiting_reports_exit_without_reaping_the_child() {
    each_strategy(|strategy| {
        let mut child =
            spawn_group_leader(Command::new("sh").args(["-c", "sleep 0.2"])).expect("spawn");
        let (watch, _interrupt) = ExitWatch::with_strategy(child.id(), strategy).expect("watch");
        let started = Instant::now();
        assert_eq!(watch.wait().expect("wait"), WaitOutcome::Exited);
        assert!(started.elapsed() < Duration::from_secs(5));
        // Still reapable: the watcher never consumed the exit status.
        assert!(child.wait().expect("reap").success());
        // And waiting again stays Exited.
        assert_eq!(watch.wait().expect("again"), WaitOutcome::Exited);
    });
}

#[test]
fn another_thread_can_interrupt_a_wait() {
    each_strategy(|strategy| {
        let mut child = sleeper("60");
        let (watch, interrupt) = ExitWatch::with_strategy(child.id(), strategy).expect("watch");
        let started = Instant::now();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            interrupt.interrupt();
        });
        assert_eq!(watch.wait().expect("wait"), WaitOutcome::Interrupted);
        assert!(started.elapsed() < Duration::from_secs(5));
        t.join().expect("thread");
        // Interruption is sticky: later waits return at once.
        assert_eq!(watch.wait().expect("again"), WaitOutcome::Interrupted);
        kill_process_group(child.id()).expect("kill");
        child.wait().expect("reap");
    });
}

#[test]
fn wait_timeout_expires_while_the_child_runs() {
    each_strategy(|strategy| {
        let mut child = sleeper("60");
        let (watch, _i) = ExitWatch::with_strategy(child.id(), strategy).expect("watch");
        let started = Instant::now();
        assert_eq!(
            watch
                .wait_timeout(Duration::from_millis(150))
                .expect("wait"),
            WaitOutcome::TimedOut
        );
        assert!(started.elapsed() >= Duration::from_millis(120));
        kill_process_group(child.id()).expect("kill");
        assert_eq!(
            watch.wait_timeout(Duration::from_secs(5)).expect("wait"),
            WaitOutcome::Exited
        );
        child.wait().expect("reap");
    });
}

#[test]
fn an_unreaped_zombie_and_a_reaped_child_both_count_as_exited() {
    each_strategy(|strategy| {
        let mut child = spawn_group_leader(&mut Command::new("true")).expect("spawn");
        std::thread::sleep(Duration::from_millis(200)); // exited, not yet reaped
        let (watch, _i) = ExitWatch::with_strategy(child.id(), strategy).expect("watch");
        assert_eq!(
            watch.wait_timeout(Duration::from_secs(5)).expect("zombie"),
            WaitOutcome::Exited
        );
        let pid = child.id();
        child.wait().expect("reap");
        let (watch, _i) = ExitWatch::with_strategy(pid, strategy).expect("watch gone");
        assert_eq!(
            watch.wait_timeout(Duration::from_secs(5)).expect("gone"),
            WaitOutcome::Exited
        );
    });
}

#[test]
fn interrupting_before_waiting_returns_immediately() {
    let mut child = sleeper("60");
    let (watch, interrupt) = ExitWatch::new(child.id()).expect("watch");
    interrupt.interrupt();
    interrupt.interrupt(); // idempotent, never blocks
    assert_eq!(watch.wait().expect("wait"), WaitOutcome::Interrupted);
    kill_process_group(child.id()).expect("kill");
    child.wait().expect("reap");
}

#[test]
fn a_single_process_can_be_signalled_without_its_group() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "sleep 60 & echo $!; wait"])
        .stdout(Stdio::piped());
    let mut leader = spawn_group_leader(&mut cmd).expect("spawn");
    let mut line = String::new();
    BufReader::new(leader.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("grandchild pid");
    let grandchild: u32 = line.trim().parse().expect("pid");

    signal_process(leader.id(), GroupSignal::Term).expect("signal leader only");
    assert_eq!(leader.wait().expect("reap").signal(), Some(15));
    assert!(alive(grandchild), "the grandchild is not signalled");
    kill_process_group(leader.id()).expect("clean up the group");
}

#[test]
fn terminate_process_sends_sigterm() {
    let mut child = sleeper("60");
    terminate_process(child.id()).expect("terminate");
    assert_eq!(child.wait().expect("reap").signal(), Some(15));
}

#[test]
fn single_process_signals_refuse_dangerous_ids_and_report_missing_ones() {
    for pid in [0u32, 1, u32::MAX, i32::MAX as u32 + 1] {
        let err = signal_process(pid, GroupSignal::Term).expect_err("refused");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "{pid}");
    }
    let mut child = sleeper("60");
    let pid = child.id();
    kill_process_group(pid).expect("kill");
    child.wait().expect("reap");
    let err = signal_process(pid, GroupSignal::Term).expect_err("gone");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn group_alive_follows_the_whole_group_not_just_its_leader() {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "sleep 60 & echo $!; wait"])
        .stdout(Stdio::piped());
    let mut leader = spawn_group_leader(&mut cmd).expect("spawn");
    let pgid = leader.id();
    let mut line = String::new();
    BufReader::new(leader.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("grandchild pid");
    assert!(group_alive(pgid));

    signal_process(pgid, GroupSignal::Kill).expect("kill leader only");
    leader.wait().expect("reap leader");
    assert!(group_alive(pgid), "the grandchild keeps the group alive");

    kill_process_group(pgid).expect("kill group");
    let deadline = Instant::now() + Duration::from_secs(5);
    while group_alive(pgid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!group_alive(pgid), "an empty group is not alive");
}

#[test]
fn group_alive_is_false_for_ids_that_are_never_ours() {
    for pgid in [0u32, 1, u32::MAX, i32::MAX as u32 + 1] {
        assert!(!group_alive(pgid), "{pgid}");
    }
}

#[test]
fn the_kill_on_close_job_is_a_no_op_on_unix() {
    let mut child = sleeper("60");
    assign_to_kill_on_close_job(child.id()).expect("no-op");
    assign_to_kill_on_close_job(u32::MAX).expect("no-op even for an id that does not exist");
    kill_process_group(child.id()).expect("kill");
    child.wait().expect("reap");
}

#[test]
#[cfg(target_os = "linux")]
fn a_start_waits_out_an_executable_that_is_still_open_for_writing() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("rg-busy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("busy.sh");
    let mut file = std::fs::File::create(&path).expect("create");
    file.write_all(b"#!/bin/sh\nexit 7\n").expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    // While the file is open for writing, exec fails with ETXTBSY; it closes shortly after.
    let closer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(file);
    });
    let mut child = spawn_group_leader(&mut Command::new(&path)).expect("started after the close");
    assert_eq!(child.wait().expect("wait").code(), Some(7));
    closer.join().expect("closer");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_group_lists_its_programs() {
    let mut leader = Command::new("sh");
    leader.args(["-c", "sleep 30 & sleep 30 & wait"]);
    let mut leader = spawn_group_leader(&mut leader).expect("spawn");
    let end = Instant::now() + Duration::from_secs(10);
    let mut inside = Vec::new();
    while inside.len() != 3 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
        inside = process_group_members(leader.id()).expect("members");
    }
    kill_process_group(leader.id()).expect("kill");
    leader.wait().expect("reap");
    assert_eq!(inside.len(), 3, "{inside:?}");
    assert!(inside.contains(&leader.id()));
}
