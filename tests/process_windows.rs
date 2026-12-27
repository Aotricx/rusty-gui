//! Windows job objects: kill-on-close assignment and group liveness (compile-checked on
//! other hosts, run on Windows).
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::process::{
    assign_to_kill_on_close_job, group_alive, kill_process_group, process_group_members,
    release_process_group, spawn_group_leader, terminate_process,
};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn IsProcessInJob(process: *mut c_void, job: *mut c_void, result: *mut i32) -> i32;
}

fn sleeper() -> Command {
    let mut cmd = Command::new("ping");
    cmd.args(["-n", "60", "127.0.0.1"]);
    cmd.stdout(std::process::Stdio::null());
    cmd
}

fn wait_until_gone(pgid: u32) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while group_alive(pgid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    !group_alive(pgid)
}

#[test]
fn assigned_processes_join_the_kill_on_close_job() {
    let mut child = sleeper().spawn().expect("spawn");
    assign_to_kill_on_close_job(child.id()).expect("assign");
    let mut inside = 0;
    // SAFETY: valid process handle; a null job asks about membership in any job.
    let ok = unsafe { IsProcessInJob(child.as_raw_handle(), std::ptr::null_mut(), &mut inside) };
    assert!(ok != 0 && inside != 0, "the process must be in a job");
    child.kill().expect("kill");
    child.wait().expect("reap");
    let err = assign_to_kill_on_close_job(child.id()).expect_err("gone");
    assert!(matches!(
        err.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
    ));
}

#[test]
fn group_alive_tracks_a_job_and_a_plain_process() {
    let mut leader = spawn_group_leader(&mut sleeper()).expect("spawn");
    assert!(group_alive(leader.id()));
    kill_process_group(leader.id()).expect("kill job");
    leader.wait().expect("reap");
    assert!(!group_alive(leader.id()));

    let mut plain = sleeper().spawn().expect("spawn");
    assert!(group_alive(plain.id()));
    terminate_process(plain.id()).expect("terminate");
    plain.wait().expect("reap");
    assert!(wait_until_gone(plain.id()));
    assert!(!group_alive(0));
}

/// Starts two helpers behind a shell when the test below runs it, and ends at once.
#[test]
#[allow(clippy::zombie_processes)] // It is to outlive the one that started it.
fn starts_a_helper_and_ends() {
    if std::env::var_os("RUSTY_GUI_HELPERS").is_some() {
        sleeper().spawn().expect("helper");
    }
}

#[test]
fn a_job_lists_its_programs_also_when_the_one_that_started_them_has_gone() {
    let mut leader = Command::new("cmd");
    let own = std::env::current_exe().expect("exe");
    leader
        // Word for word: cmd does not know the quoting of other programs.
        .raw_arg(format!(
            "/d /s /c \"\"{}\" --exact starts_a_helper_and_ends & ping -n 60 127.0.0.1\"",
            own.display()
        ))
        .env("RUSTY_GUI_HELPERS", "1")
        .stdout(std::process::Stdio::null());
    let mut leader = spawn_group_leader(&mut leader).expect("spawn");
    // The shell, its own ping, and the ping whose parent has ended.
    let end = Instant::now() + Duration::from_secs(20);
    let mut inside = Vec::new();
    while inside.len() != 3 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        inside = process_group_members(leader.id()).expect("members");
    }
    assert_eq!(inside.len(), 3, "{inside:?}");
    assert!(inside.contains(&leader.id()));
    assert!(!inside.contains(&std::process::id()));
    leader.kill().expect("kill the shell alone");
    leader.wait().expect("reap");
    let left = process_group_members(leader.id()).expect("still a job");
    assert_eq!(left.len(), 2, "{left:?}");
    release_process_group(leader.id());
    assert!(process_group_members(leader.id()).is_err());
    let end = Instant::now() + Duration::from_secs(5);
    while left.iter().any(|pid| group_alive(*pid)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !left.iter().any(|pid| group_alive(*pid)),
        "all ended with the job"
    );
}
