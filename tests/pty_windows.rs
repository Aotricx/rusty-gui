//! A terminal on Windows with the shell every computer has.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::terminal::Pty;
use rusty_gui::terminal::pty::{ConPty, PtyCommand};
use std::time::{Duration, Instant};

/// Collects output until `needle` shows up, or gives up after a while.
fn read_until(pty: &mut ConPty, needle: &str) -> String {
    let end = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    while Instant::now() < end && !String::from_utf8_lossy(&seen).contains(needle) {
        seen.extend(pty.wait_output(Duration::from_millis(50)));
    }
    String::from_utf8_lossy(&seen).into_owned()
}

/// The shell once took over the input and output of the program that opened the terminal. It read
/// the end of that input, and the terminal stayed empty. Run this with both going to a file too.
#[test]
fn a_shell_talks_to_its_own_terminal() {
    let shell = PtyCommand::new("cmd.exe").args(["/d", "/q", "/k"]);
    let mut pty = ConPty::spawn_command(&shell, None).expect("a terminal");
    pty.write_all(b"set /a 41+1000\r").expect("input");
    let seen = read_until(&mut pty, "1041");
    assert!(seen.contains("1041"), "{seen:?}");
    pty.write_all(b"exit 7\r").expect("input");
    let end = pty.wait_exit(Duration::from_secs(20)).expect("an end");
    assert_eq!(end.code, Some(7));
}

/// Whoever holds the terminals in the background was started in a process group of its own. Such
/// a program ignores Ctrl+C, and the programs it starts did so too.
#[test]
#[allow(unsafe_code)]
fn ctrl_c_ends_a_program_when_the_host_ignores_it() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *const std::ffi::c_void, add: i32) -> i32;
    }
    // SAFETY: no handler and 1 makes this process ignore Ctrl+C, as documented.
    assert_ne!(unsafe { SetConsoleCtrlHandler(std::ptr::null(), 1) }, 0);
    let ping = PtyCommand::new("ping.exe").args(["-t", "127.0.0.1"]);
    let mut pty = ConPty::spawn_command(&ping, None).expect("a terminal");
    let seen = read_until(&mut pty, "TTL");
    assert!(seen.contains("TTL"), "{seen:?}");
    pty.write_all(b"\x03").expect("input");
    assert!(pty.wait_exit(Duration::from_secs(20)).is_some());
}
