//! Keep-awake against the real OS power services; each test inspects the system's own
//! assertion listing so the hold is proven, not assumed.
#![allow(clippy::expect_used)]
#![cfg(any(target_os = "macos", target_os = "linux", windows))]
use rusty_gui::platform::power::{KeepAwake, Mechanism};
#[cfg(not(windows))]
use std::process::Command;

#[cfg(not(windows))]
fn listing() -> String {
    #[cfg(target_os = "macos")]
    let out = Command::new("pmset").args(["-g", "assertions"]).output();
    #[cfg(target_os = "linux")]
    let out = Command::new("systemd-inhibit").arg("--list").output();
    String::from_utf8_lossy(&out.expect("power listing tool").stdout).into_owned()
}

/// On Linux a helper process registers the hold, so it can appear a moment after it is taken, and seconds
/// after on a busy machine.
#[cfg(not(windows))]
fn is_listed(reason: &str) -> bool {
    (0..200).any(|_| {
        listing().contains(reason) || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            false
        }
    })
}

#[cfg(not(windows))]
#[test]
fn hold_is_visible_to_the_os_and_released_on_drop() {
    let reason = format!("rusty-gui keep-awake test {}", std::process::id());
    let hold = match KeepAwake::acquire(&reason) {
        Ok(h) => h,
        Err(e) => panic!("{e}"),
    };
    #[cfg(target_os = "macos")]
    assert_eq!(hold.mechanism(), Mechanism::IoPmAssertion);
    #[cfg(target_os = "linux")]
    assert_eq!(hold.mechanism(), Mechanism::SystemdInhibit);
    assert!(is_listed(&reason), "assertion listed while held");
    drop(hold);
    let mut gone = false;
    for _ in 0..200 {
        if !listing().contains(&reason) {
            gone = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(gone, "assertion released after drop");
}

#[cfg(not(windows))]
#[test]
fn holds_are_independent() {
    let a = KeepAwake::acquire("rusty-gui keep-awake a");
    let b = KeepAwake::acquire("rusty-gui keep-awake b");
    if let (Ok(a), Ok(b)) = (a, b) {
        drop(a);
        assert!(is_listed("rusty-gui keep-awake b"));
        drop(b);
    }
}

/// A hold for a closed lid is either listed as one or refused with a reason, never pretended.
#[test]
fn a_lid_hold_is_real_or_refused_with_a_reason() {
    let reason = format!("rusty-gui lid test {}", std::process::id());
    match KeepAwake::acquire_lid(&reason) {
        #[cfg(windows)]
        Ok(_) => panic!("Windows has none"),
        #[cfg(not(windows))]
        Ok(_hold) => assert!(is_listed(&reason)),
        Err(e) => assert!(
            e.to_string().len() > "keep-awake unavailable: ".len(),
            "{e}"
        ),
    }
}

/// The reading agrees with the system's own tool, and makes sense everywhere else.
#[test]
fn the_supply_says_what_the_computer_runs_on() {
    let Some(supply) = rusty_gui::platform::power::supply() else {
        return;
    };
    assert!(supply.percent.is_none_or(|p| p <= 100));
    assert!(supply.battery || supply.percent.is_none(), "{supply:?}");
    if cfg!(target_os = "macos") {
        let told = std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .output()
            .expect("pmset");
        let told = String::from_utf8_lossy(&told.stdout).into_owned();
        assert_eq!(
            supply.on_battery,
            told.contains("'Battery Power'"),
            "{told}"
        );
        assert_eq!(supply.battery, told.contains("InternalBattery"), "{told}");
    }
}

/// Nobody can put the computer to sleep in a test, so this holds what can be held: it ends, and not
/// before its time.
#[test]
fn a_wait_that_counts_sleep_is_never_short() {
    for ms in [0, 1, 40] {
        let time = std::time::Duration::from_millis(ms);
        let began = std::time::Instant::now();
        rusty_gui::platform::power::wait_through_sleep(time);
        assert!(
            began.elapsed() >= time,
            "{ms} ms took {:?}",
            began.elapsed()
        );
    }
}

/// How often Windows lists this program among those that keep the computer awake. It tells only an
/// administrator, so `None` on most computers. It names programs, and no reasons.
#[cfg(windows)]
fn listed() -> Option<usize> {
    let out = std::process::Command::new("powercfg.exe")
        .arg("/requests")
        .output()
        .expect("powercfg");
    let own = std::env::current_exe().expect("exe");
    let own = own
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    let text = String::from_utf8_lossy(&out.stdout);
    out.status.success().then(|| text.matches(&own).count())
}

#[cfg(windows)]
#[test]
fn windows_lists_each_hold_until_it_is_dropped() {
    let Some(before) = listed() else {
        let build_machine = std::env::var_os("GITHUB_ACTIONS").is_some();
        assert!(!build_machine, "a build machine runs this as administrator");
        eprintln!("not run: only an administrator sees the list");
        return;
    };
    assert_eq!(before, 0);
    let first = KeepAwake::acquire("rusty-gui keep-awake a").expect("hold");
    assert_eq!(first.mechanism(), Mechanism::ExecutionState);
    assert!(listed() > Some(0), "held");
    let second = KeepAwake::acquire("rusty-gui keep-awake b").expect("hold");
    drop(first);
    assert!(listed() > Some(0), "the other one still holds");
    drop(second);
    assert_eq!(listed(), Some(0), "released");
}
