//! Windows job objects: kill-on-close assignment and group liveness (compile-checked on
//! other hosts, run on Windows).
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::process::{
    assign_to_kill_on_close_job, group_alive, kill_process_group, spawn_group_leader,
    terminate_process,
};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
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
