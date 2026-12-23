//! Host-grade PTY features: command builder, process-group signalling, exit status, backpressure
//! and the waker hook. Fixtures are `/bin/sh` scripts, so these tests are Unix only.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use rusty_gui::terminal::Pty;
use rusty_gui::terminal::pty::{PosixPty, PtyCommand, PtySignal, PtyWaker};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn sh(script: &str) -> PtyCommand {
    PtyCommand::new("/bin/sh").args(["-c", script])
}

/// Collects output until `needle` shows up or `timeout` passes.
fn read_until(pty: &mut PosixPty, needle: &str, timeout: Duration) -> String {
    let end = Instant::now() + timeout;
    let mut seen = Vec::new();
    while Instant::now() < end {
        seen.extend(pty.wait_output(Duration::from_millis(50)));
        if String::from_utf8_lossy(&seen).contains(needle) {
            break;
        }
    }
    String::from_utf8_lossy(&seen).into_owned()
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn wait_gone(pid: u32) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn wait_exit(pty: &mut PosixPty) -> rusty_gui::terminal::pty::PtyExit {
    pty.wait_exit(Duration::from_secs(10)).expect("child exits")
}

#[test]
fn command_applies_cwd_env_and_size() {
    let dir = std::env::temp_dir().canonicalize().expect("temp dir");
    let cmd = sh("pwd; echo FOO=$FOO; echo TERM=$TERM; stty size; echo HOME=${HOME-unset}")
        .cwd(&dir)
        .env("FOO", "bar baz")
        .env_clear(true)
        .size(100, 30);
    let mut pty = PosixPty::spawn_command(&cmd, None).expect("spawn");
    let out = read_until(&mut pty, "HOME=", Duration::from_secs(5));
    assert!(out.contains(dir.to_str().expect("utf8")), "{out}");
    assert!(out.contains("FOO=bar baz"), "{out}");
    assert!(out.contains("TERM=xterm-256color"), "{out}");
    assert!(out.contains("30 100"), "{out}");
    assert!(
        out.contains("HOME=unset"),
        "env_clear must drop HOME: {out}"
    );
}

#[test]
fn exit_status_reports_code_and_pid() {
    let mut pty = PosixPty::spawn_command(&sh("exit 7"), None).expect("spawn");
    assert!(pty.pid() > 1);
    let status = wait_exit(&mut pty);
    assert_eq!(status.code, Some(7));
    assert_eq!(status.signal, None);
    assert_eq!(pty.exit_status(), Some(status));
}

#[test]
fn resize_reaches_the_child() {
    let mut pty =
        PosixPty::spawn_command(&sh("read x; stty size; sleep 0.1"), None).expect("spawn");
    pty.resize(61, 17).expect("resize");
    pty.write_all(b"go\n").expect("write");
    let out = read_until(&mut pty, "17 61", Duration::from_secs(5));
    assert!(out.contains("17 61"), "{out}");
}

#[test]
fn group_kill_kills_grandchildren() {
    let mut pty = PosixPty::spawn_command(
        &sh("sleep 300 & echo G1=$!; sleep 300 & echo G2=$!; wait"),
        None,
    )
    .expect("spawn");
    let out = read_until(&mut pty, "G2=", Duration::from_secs(5));
    let pid_of = |tag: &str| -> u32 {
        out.split(tag)
            .nth(1)
            .and_then(|r| {
                r.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse()
                    .ok()
            })
            .unwrap_or_else(|| panic!("no {tag} in {out:?}"))
    };
    let (g1, g2) = (pid_of("G1="), pid_of("G2="));
    assert!(alive(g1) && alive(g2));
    pty.signal_group(PtySignal::Kill).expect("kill group");
    let status = wait_exit(&mut pty);
    assert_eq!(status.signal, Some(9));
    assert!(wait_gone(g1), "grandchild {g1} survived the group kill");
    assert!(wait_gone(g2), "grandchild {g2} survived the group kill");
}

#[test]
fn group_signals_term_and_int_end_the_leader() {
    for (sig, number) in [(PtySignal::Term, 15), (PtySignal::Int, 2)] {
        let mut pty =
            PosixPty::spawn_command(&sh("sleep 300 & echo READY; wait"), None).expect("spawn");
        assert!(read_until(&mut pty, "READY", Duration::from_secs(5)).contains("READY"));
        pty.signal_group(sig).expect("signal");
        // Shells differ in how an interrupted `wait` ends (signal death or a 128+n code),
        // but it must end abnormally and promptly.
        let status = wait_exit(&mut pty);
        if sig == PtySignal::Term {
            assert_eq!(status.signal, Some(number), "{status:?}");
        } else {
            assert!(
                status.signal.is_some() || status.code != Some(0),
                "{status:?}"
            );
        }
    }
}

#[test]
fn dropping_the_pty_kills_the_group() {
    let mut pty = PosixPty::spawn_command(&sh("sleep 300 & echo G=$!; wait"), None).expect("spawn");
    let out = read_until(&mut pty, "G=", Duration::from_secs(5));
    let pid: u32 = out
        .split("G=")
        .nth(1)
        .and_then(|r| {
            r.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        })
        .expect("pid");
    drop(pty);
    assert!(wait_gone(pid), "background child outlived its terminal");
}

#[test]
fn signalling_after_exit_is_not_found_and_never_hits_other_processes() {
    let mut pty = PosixPty::spawn_command(&sh("exit 0"), None).expect("spawn");
    wait_exit(&mut pty);
    // Let the group disappear entirely.
    std::thread::sleep(Duration::from_millis(50));
    let err = pty.signal_group(PtySignal::Term).expect_err("group gone");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn waker_fires_on_output_and_on_exit_without_polling() {
    let (tx, rx) = mpsc::channel::<()>();
    let waker: PtyWaker = Arc::new(move || {
        let _ = tx.send(());
    });
    let started = Instant::now();
    let mut pty = PosixPty::spawn_command(&sh("sleep 0.4; echo hi"), Some(waker)).expect("spawn");
    // The reader and process watcher run independently. The exit notification can
    // arrive before the reader has queued the last bytes, even on a successful exit.
    let end = started + Duration::from_secs(5);
    let mut out = Vec::new();
    loop {
        rx.recv_timeout(end.saturating_duration_since(Instant::now()))
            .expect("missing wake for output, EOF or exit");
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "woke early"
        );
        out.extend(pty.try_read());
        if pty.output_closed() && pty.exit_status().is_some() {
            break;
        }
    }
    assert!(String::from_utf8_lossy(&out).contains("hi"));
    assert_eq!(pty.exit_status().and_then(|s| s.code), Some(0));
}

#[test]
fn waker_fires_on_exit_with_no_output() {
    let (tx, rx) = mpsc::channel::<()>();
    let waker: PtyWaker = Arc::new(move || {
        let _ = tx.send(());
    });
    let mut pty = PosixPty::spawn_command(&sh("sleep 0.5"), Some(waker)).expect("spawn");
    let started = Instant::now();
    rx.recv_timeout(Duration::from_secs(5)).expect("exit wake");
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "woke early"
    );
    // The wake means the status is readable right away (allowing the kernel a beat).
    let status = pty.wait_exit(Duration::from_secs(2)).expect("status");
    assert_eq!(status.code, Some(0));
}

#[test]
fn backpressure_never_drops_a_300_mb_stream() {
    const TOTAL: usize = 300 * 1024 * 1024;
    let script = format!("head -c {TOTAL} /dev/zero | tr '\\0' x; echo; echo END");
    let mut pty = PosixPty::spawn_command(&sh(&script), None).expect("spawn");
    // With nobody reading, the bounded queue fills and the writer stalls: the child
    // must still be running (and the library must not be buffering without bound).
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        pty.exit_status().is_none(),
        "stream finished without a reader"
    );
    let mut xs = 0usize;
    let mut tail = Vec::new();
    let end = Instant::now() + Duration::from_secs(300);
    while Instant::now() < end {
        let chunk = pty.wait_output(Duration::from_millis(100));
        xs += chunk.iter().filter(|&&b| b == b'x').count();
        tail.extend(chunk.iter().rev().take(16).rev());
        if tail.len() > 64 {
            tail.drain(..tail.len() - 64);
        }
        if String::from_utf8_lossy(&tail).contains("END") {
            break;
        }
    }
    assert_eq!(xs, TOTAL, "bytes were dropped or duplicated");
    assert!(String::from_utf8_lossy(&tail).contains("END"));
}

#[test]
fn output_closes_after_exit_and_queue_is_bounded() {
    let mut pty = PosixPty::spawn_command(&sh("echo bye"), None).expect("spawn");
    let out = read_until(&mut pty, "bye", Duration::from_secs(5));
    assert!(out.contains("bye"));
    wait_exit(&mut pty);
    let end = Instant::now() + Duration::from_secs(5);
    while !pty.output_closed() && Instant::now() < end {
        pty.wait_output(Duration::from_millis(20));
    }
    assert!(pty.output_closed());
    const { assert!(PosixPty::OUTPUT_QUEUE_BYTES <= 4 * 1024 * 1024) };
}

#[test]
fn legacy_spawn_still_works() {
    let mut pty = PosixPty::spawn("/bin/sh", &["-c", "echo legacy"], 80, 24).expect("spawn");
    assert!(read_until(&mut pty, "legacy", Duration::from_secs(5)).contains("legacy"));
}

#[test]
fn terminate_process_group_ends_a_plain_group() {
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", "sleep 300 & wait"]);
    let mut child = rusty_gui::platform::process::spawn_group_leader(&mut cmd).expect("spawn");
    rusty_gui::platform::process::terminate_process_group(child.id()).expect("terminate");
    let status = child.wait().expect("wait");
    assert!(!status.success());
}

#[test]
fn a_large_paste_is_queued_instead_of_blocking_or_truncating() {
    const TOTAL: usize = 1 << 20;
    let script = format!("stty raw -echo; echo ready; sleep 1; head -c {TOTAL} | wc -c");
    let mut pty = PosixPty::spawn_command(&sh(&script), None).expect("spawn");
    read_until(&mut pty, "ready", Duration::from_secs(10));
    let started = Instant::now();
    pty.write_all(&vec![b'x'; TOTAL]).expect("accepted");
    assert!(started.elapsed() < Duration::from_secs(2));
    let out = read_until(&mut pty, &TOTAL.to_string(), Duration::from_secs(20));
    assert!(out.contains(&TOTAL.to_string()), "{out}");
}

#[test]
fn a_child_that_never_reads_stops_further_input_after_one_large_paste() {
    let mut pty =
        PosixPty::spawn_command(&sh("stty raw -echo; echo ready; sleep 60"), None).expect("spawn");
    read_until(&mut pty, "ready", Duration::from_secs(10));
    pty.write_all(&vec![b'x'; 9 << 20])
        .expect("one paste is taken whole");
    let refused = pty.write_all(b"y").expect_err("the queue is bounded");
    assert_eq!(refused.kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn a_transport_with_a_waker_never_asks_to_be_polled() {
    let waker: PtyWaker = Arc::new(|| {});
    let mut idle = PosixPty::spawn_command(&sh("sleep 5"), Some(waker)).expect("spawn");
    assert!(!idle.needs_poll());
}

#[test]
fn an_endless_wait_returns_when_the_child_exits() {
    let mut pty = PosixPty::spawn_command(&sh("exit 3"), None).expect("spawn");
    let status = pty.wait_exit(Duration::MAX).expect("child exits");
    assert_eq!(status.code, Some(3));
}

#[test]
fn drop_hangs_up_members_left_behind_by_an_exited_leader() {
    let dir = std::env::temp_dir().join(format!("rusty-gui-survivor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let log = dir.join("hangups");
    // The member counts hang-ups for at most five seconds. The kernel sends one when the
    // leader exits; dropping the PTY must send another.
    let script = format!(
        "(trap 'echo hup >> \"{log}\"' HUP; echo armed >> \"{log}\"; i=0; \
         while [ $i -lt 100 ]; do sleep 0.05; i=$((i+1)); done) & \
         while [ ! -s \"{log}\" ]; do sleep 0.02; done",
        log = log.display()
    );
    let mut pty = PosixPty::spawn_command(&sh(&script), None).expect("spawn");
    wait_exit(&mut pty);
    let count = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .matches("hup")
            .count()
    };
    let settle = || std::thread::sleep(Duration::from_millis(100));
    settle();
    settle();
    settle();
    let before = count();
    drop(pty);
    let end = Instant::now() + Duration::from_secs(3);
    while count() <= before && Instant::now() < end {
        settle();
    }
    let after = count();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(after > before, "{before} hang-ups before, {after} after");
}

#[test]
fn terminals_open_while_others_close() {
    // macOS answers some of these opens with an internal "open it again" code.
    let openers: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                (0..60)
                    .filter_map(|_| PosixPty::spawn("/usr/bin/true", &[], 20, 5).err())
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let failures: Vec<_> = openers
        .into_iter()
        .flat_map(|t| t.join().expect("opener"))
        .collect();
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_terminal_takes_ctrl_c_when_the_application_ignores_it() {
    unsafe extern "C" {
        fn signal(number: i32, handler: usize) -> usize;
    }
    // Ignoring the interrupt here stands for an application started in the background.
    // SAFETY: 1 is SIG_IGN, and the previous handler is put back.
    let before = unsafe { signal(2, 1) };
    let pty = PosixPty::spawn_command(&sh("echo READY; exec sleep 300"), None);
    unsafe { signal(2, before) };
    let mut pty = pty.expect("spawn");
    assert!(read_until(&mut pty, "READY", Duration::from_secs(5)).contains("READY"));
    pty.write_all(b"\x03").expect("ctrl c");
    assert_eq!(wait_exit(&mut pty).signal, Some(2));
}

/// The threads of a terminal sleep while its program is silent: an idle terminal must not cost
/// battery. Counted by the system, so it does not depend on how busy the computer is.
#[cfg(target_os = "linux")]
#[test]
fn a_silent_terminal_never_wakes() {
    let wakes = || -> u64 {
        let tasks = std::fs::read_dir("/proc/self/task").unwrap();
        tasks
            .filter_map(|t| std::fs::read_to_string(t.ok()?.path().join("status")).ok())
            .filter(|s| s.starts_with("Name:\tpty-reader") || s.starts_with("Name:\tpty-writer"))
            .filter_map(|s| {
                let line = s.lines().find(|l| l.starts_with("voluntary_ctxt"))?;
                line.split_whitespace().last()?.parse::<u64>().ok()
            })
            .sum()
    };
    // Alone in a process of its own, so no other test's terminal is counted.
    if std::env::var_os("PTY_HOST_ALONE").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_silent_terminal_never_wakes", "--nocapture"])
            .env("PTY_HOST_ALONE", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut pty = PosixPty::spawn_command(&sh("echo on; read line"), None).unwrap();
    read_until(&mut pty, "on", Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(200));
    let before = wakes();
    std::thread::sleep(Duration::from_secs(1));
    assert!(wakes() - before <= 1, "woke {} times", wakes() - before);
}

/// Nothing wakes the waiting threads now and then any more, so closing has to do it.
#[test]
fn closing_ends_a_silent_terminal_and_one_that_never_reads() {
    for script in [
        "trap '' HUP; sleep 300",
        "stty raw -echo; echo on; sleep 300",
    ] {
        let mut pty = PosixPty::spawn_command(&sh(script), None).unwrap();
        if script.contains("echo on") {
            read_until(&mut pty, "on", Duration::from_secs(60));
            let _ = pty.write_all(&vec![b'x'; 256 * 1024]);
        }
        let (done, closed) = mpsc::channel();
        std::thread::spawn(move || {
            drop(pty);
            let _ = done.send(());
        });
        assert!(
            closed.recv_timeout(Duration::from_secs(60)).is_ok(),
            "{script}"
        );
    }
}
