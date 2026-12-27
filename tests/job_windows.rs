//! What an application asks of Windows when it puts the programs of a conversation to sleep: name
//! all of them, end all of them, and start new ones later. Each program here counts in a file of
//! its own, so that standing still and going on are seen and not assumed.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::process::{
    ExitWatch, WaitOutcome, group_alive, kill_process_group, process_group_members,
    release_process_group, spawn_group_leader, terminate_process,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ROLE: &str = "RUSTY_GUI_JOB_ROLE";
const DIR: &str = "RUSTY_GUI_JOB_DIR";
/// A program that no test ended ends itself after this.
const LONGEST: Duration = Duration::from_secs(90);

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-job-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

/// This test program in another role.
fn program(role: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(std::env::current_exe().expect("exe"));
    cmd.args(["--exact", "a_program_of_the_job"])
        .env(ROLE, role)
        .env(DIR, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// Adds a byte to its own file every 20 ms, until `end` is there or its time is over.
fn count(dir: &Path, end: Option<&str>) {
    let own = dir.join(format!("{}.count", std::process::id()));
    let mut file = std::fs::File::create(own).expect("counter");
    let began = Instant::now();
    while began.elapsed() < LONGEST && !end.is_some_and(|name| dir.join(name).exists()) {
        file.write_all(b".").expect("count");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The roles; an empty test when nobody asked for one.
#[test]
fn a_program_of_the_job() {
    let Ok(role) = std::env::var(ROLE) else {
        return;
    };
    let dir = PathBuf::from(std::env::var_os(DIR).expect("dir"));
    let start = || drop(program("count", &dir).spawn().expect("start"));
    match role.as_str() {
        "count" => count(&dir, None),
        "starts two and counts" => {
            start();
            start();
            count(&dir, None);
        }
        "starts two and ends" => {
            start();
            start();
        }
        "keeps starting" => {
            for _ in 0..150 {
                start();
            }
            count(&dir, None);
        }
        // An application inside the job of another one, with a job of its own.
        "has a job of its own" => {
            let inner = dir.join("inner");
            std::fs::create_dir(&inner).expect("inner");
            let mut leader =
                spawn_group_leader(&mut program("starts two and counts", &inner)).expect("inner");
            counting(&inner, 3);
            let mut members = process_group_members(leader.id()).expect("members");
            members.sort_unstable();
            let told: Vec<_> = members.iter().map(u32::to_string).collect();
            std::fs::write(dir.join("told"), told.join(" ")).expect("tell");
            std::fs::rename(dir.join("told"), dir.join("members")).expect("tell");
            count(&dir, Some("end the inner job"));
            kill_process_group(leader.id()).expect("end the inner job");
            leader.wait().expect("reap");
            count(&dir, None);
        }
        other => panic!("no role {other}"),
    }
}

/// How far each program has counted, by its process id.
fn counts(dir: &Path) -> BTreeMap<u32, usize> {
    let files = std::fs::read_dir(dir).expect("dir").flatten();
    files
        .filter_map(|file| {
            let pid = file.file_name().to_str()?.strip_suffix(".count")?.parse();
            Some((pid.ok()?, std::fs::read(file.path()).ok()?.len()))
        })
        .collect()
}

/// Asks until there is an answer, for 30 seconds at most.
fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(found) = ready() {
            return found;
        }
        assert!(Instant::now() < end, "waited in vain: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits until `n` programs count, each of them further than just now.
fn counting(dir: &Path, n: usize) -> BTreeMap<u32, usize> {
    let before = counts(dir);
    wait("the programs count", || {
        let now = counts(dir);
        let on = |(pid, count): (&u32, &usize)| *count > before.get(pid).copied().unwrap_or(0);
        (now.len() == n && now.iter().all(on)).then_some(now)
    })
}

fn wait_until_none_runs(pids: impl IntoIterator<Item = u32>) {
    for pid in pids {
        wait("the program ends", || (!group_alive(pid)).then_some(()));
    }
}

/// None of the programs in `dir` runs, and none counts on. A program that was making its file when
/// it was ended may show it later: Windows finishes that call first. So those that show up late have
/// to have ended as well, and then it is looked at again.
fn stands_still(dir: &Path) {
    let mut known = counts(dir);
    loop {
        wait_until_none_runs(known.keys().copied());
        let before = counts(dir);
        std::thread::sleep(Duration::from_millis(500));
        let now = counts(dir);
        if now.keys().all(|pid| known.contains_key(pid)) {
            assert_eq!(before, now, "something counts on");
            return;
        }
        known = now;
    }
}

/// Ends the job even when the test fails.
struct Leader(Child);
impl Leader {
    fn start(role: &str, dir: &Path) -> Self {
        Self(spawn_group_leader(&mut program(role, dir)).expect("spawn"))
    }
    fn id(&self) -> u32 {
        self.0.id()
    }
    fn members(&self) -> Vec<u32> {
        process_group_members(self.id()).expect("members")
    }
}
impl Drop for Leader {
    fn drop(&mut self) {
        release_process_group(self.id());
        let _ = self.0.wait();
    }
}

#[test]
fn all_programs_of_a_job_stop_for_good_and_a_new_job_goes_on() {
    for tag in ["ended", "released"] {
        let (old, new) = (
            scratch(&format!("{tag}-old")),
            scratch(&format!("{tag}-new")),
        );
        let leader = Leader::start("starts two and counts", &old);
        let running = counting(&old, 3);
        let members = leader.members();
        for pid in running.keys() {
            assert!(members.contains(pid), "a program is not listed");
        }
        assert!(running.contains_key(&leader.id()));
        assert!(!members.contains(&std::process::id()));
        if tag == "ended" {
            kill_process_group(leader.id()).expect("end the job");
        } else {
            release_process_group(leader.id());
        }
        stands_still(&old);
        assert_eq!(
            process_group_members(leader.id())
                .expect_err("no job")
                .kind(),
            std::io::ErrorKind::NotFound
        );
        let slept = counts(&old);
        let awake = Leader::start("starts two and counts", &new);
        counting(&new, 3);
        assert_eq!(slept, counts(&old), "waking wakes nothing old");
        drop(awake);
        stands_still(&new);
        for dir in [old, new] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// The list grows while it is read, beyond the room that the first question to Windows has.
#[test]
fn programs_that_start_meanwhile_are_listed_and_end_with_the_job() {
    let dir = scratch("growing");
    let leader = Leader::start("keeps starting", &dir);
    let mut seen: Vec<u32> = Vec::new();
    wait("more than 40 programs", || {
        let now = leader.members();
        assert!(
            seen.iter().all(|pid| now.contains(pid)),
            "a program that runs is missing"
        );
        seen = now;
        (seen.len() > 40).then_some(())
    });
    // The leader still starts others.
    kill_process_group(leader.id()).expect("end the job");
    wait_until_none_runs(seen);
    stands_still(&dir);
    drop(leader);
    let _ = std::fs::remove_dir_all(dir);
}

/// The process joins its job just after it was started. What it starts itself has to be inside.
#[test]
fn a_program_that_starts_another_at_once_takes_it_along() {
    for _ in 0..20 {
        let mut cmd = Command::new("cmd");
        cmd.args(["/d", "/c", "ping -n 60 127.0.0.1"])
            .stdout(Stdio::null());
        let leader = Leader(spawn_group_leader(&mut cmd).expect("spawn"));
        wait("both are listed", || {
            (leader.members().len() >= 2).then_some(())
        });
        let both = leader.members();
        kill_process_group(leader.id()).expect("end the job");
        wait_until_none_runs(both);
    }
}

#[test]
fn a_program_that_ends_leaves_the_list_and_the_others_stay() {
    let dir = scratch("ending");
    let mut leader = Leader::start("starts two and ends", &dir);
    let (watch, _) = ExitWatch::new(leader.id()).expect("watch");
    let ended = watch.wait_timeout(Duration::from_secs(30)).expect("wait");
    assert_eq!(ended, WaitOutcome::Exited);
    assert!(leader.0.wait().expect("reap").success());
    let left: Vec<u32> = counting(&dir, 2).into_keys().collect();
    let listed = wait("the leader is gone from the list", || {
        let members = leader.members();
        (!members.contains(&leader.id())).then_some(members)
    });
    assert!(left.iter().all(|pid| listed.contains(pid)));
    assert!(group_alive(leader.id()), "the job outlives its leader");

    for pid in left {
        assert!(leader.members().contains(&pid));
        terminate_process(pid).expect("end one");
        wait("it is gone from the list", || {
            (!leader.members().contains(&pid)).then_some(())
        });
    }
    wait("nothing runs in the job", || {
        (!group_alive(leader.id())).then_some(())
    });
    assert_eq!(leader.members(), []);
    kill_process_group(leader.id()).expect("an empty job ends too");
    drop(leader);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wait_for_an_end_tells_an_end_a_timeout_and_an_interruption_apart() {
    let dir = scratch("watch");
    let leader = Leader::start("count", &dir);
    let (watch, interrupt) = ExitWatch::new(leader.id()).expect("watch");
    let short = Duration::from_millis(50);
    assert_eq!(watch.wait_timeout(short).unwrap(), WaitOutcome::TimedOut);
    let waiting = std::thread::spawn(move || (watch.wait().unwrap(), watch));
    interrupt.interrupt();
    let (outcome, watch) = waiting.join().expect("join");
    assert_eq!(outcome, WaitOutcome::Interrupted);
    assert_eq!(watch.wait().unwrap(), WaitOutcome::Interrupted, "it stays");

    let (watch, _keep) = ExitWatch::new(leader.id()).expect("watch");
    let waiting = std::thread::spawn(move || watch.wait().unwrap());
    kill_process_group(leader.id()).expect("end the job");
    assert_eq!(waiting.join().expect("join"), WaitOutcome::Exited);
    drop(leader);
    let _ = std::fs::remove_dir_all(dir);
}

/// So it is on a build machine, in some terminals, and for an application that another one started.
#[test]
fn a_job_inside_another_ends_alone_and_with_the_outer_one() {
    for end_the_inner_first in [true, false] {
        let dir = scratch(&format!("nested-{end_the_inner_first}"));
        let inner = dir.join("inner");
        let outer = Leader::start("has a job of its own", &dir);
        let told = wait("the inner job", || {
            std::fs::read_to_string(dir.join("members")).ok()
        });
        let told: Vec<u32> = told.split(' ').map(|pid| pid.parse().unwrap()).collect();
        let running = counting(&inner, 3);
        assert!(running.keys().all(|pid| told.contains(pid)));
        assert!(
            !told.contains(&outer.id()),
            "the inner job has only its own"
        );
        let all = outer.members();
        assert!(all.contains(&outer.id()));
        assert!(
            told.iter().all(|pid| all.contains(pid)),
            "the outer has both"
        );
        if end_the_inner_first {
            std::fs::write(dir.join("end the inner job"), "").expect("ask");
            stands_still(&inner);
            counting(&dir, 1);
            wait("the outer job lists its own", || {
                let all = outer.members();
                (!told.iter().any(|pid| all.contains(pid))).then_some(())
            });
        }
        kill_process_group(outer.id()).expect("end the outer job");
        stands_still(&dir);
        stands_still(&inner);
        drop(outer);
        let _ = std::fs::remove_dir_all(dir);
    }
}
