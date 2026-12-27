//! The zones of Windows: those it knows by name, the one it is set to, and a change of that one.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::civil::{TimeZone, local_time_zone, local_time_zone_name, local_utc_offset};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const MINUTE: i32 = 60;

/// What Windows calls a zone, its IANA name, and the seconds in which its clocks change with the
/// minutes from UTC before and after.
type Known = (&'static str, &'static str, &'static [(i64, i32, i32)]);
const ZONES: [Known; 5] = [
    (
        "Eastern Standard Time",
        "America/New_York",
        &[
            (1_143_961_200, -300, -240), // 2006, by the rules before 2007
            (1_772_953_200, -300, -240), // 2026
            (1_793_512_800, -240, -300),
            (2_215_062_000, -300, -240), // 2040, after what 32 bits hold
        ],
    ),
    (
        "W. Europe Standard Time",
        "Europe/Berlin",
        &[(1_774_746_000, 60, 120), (1_792_890_000, 120, 60)],
    ),
    // Summer in January.
    (
        "AUS Eastern Standard Time",
        "Australia/Sydney",
        &[
            (1_775_318_400, 660, 600),
            (1_791_043_200, 600, 660),
            (2_216_822_400, 660, 600),
        ],
    ),
    // Half an hour of daylight saving.
    (
        "Lord Howe Standard Time",
        "Australia/Lord_Howe",
        &[(1_775_314_800, 660, 630), (1_791_041_400, 630, 660)],
    ),
    // None at all.
    (
        "India Standard Time",
        "Asia/Kolkata",
        &[(1_774_746_000, 330, 330)],
    ),
];

/// The setting belongs to the whole computer, so the tests that look at it take turns.
static SETTING: Mutex<()> = Mutex::new(());

fn check(zone: &TimeZone, name: &str, changes: &[(i64, i32, i32)]) {
    for (at, before, after) in changes {
        let around = [at - 1, *at].map(|at| zone.offset_at(at));
        let wanted = [before * MINUTE, after * MINUTE];
        assert_eq!(around, wanted, "{name} at {at}");
    }
}

#[test]
fn clocks_change_in_the_right_second_in_the_north_and_in_the_south() {
    for (_, name, changes) in ZONES {
        let zone = TimeZone::named(name).unwrap_or_else(|| panic!("{name} is not known"));
        check(&zone, name, changes);
    }
    assert!(TimeZone::named("Europe/Nowhere").is_none());
}

#[test]
fn the_name_of_the_setting_and_its_rules_are_the_same_zone() {
    let _turn = SETTING.lock().unwrap_or_else(PoisonError::into_inner);
    // A setting made by hand has no name, and nothing to compare.
    let Some(name) = local_time_zone_name() else {
        assert!(!on_a_build_machine(), "the zone of the setting has no name");
        return;
    };
    let zone = TimeZone::named(name).expect("the name is one that the system knows");
    for at in [1_768_000_000, 1_783_000_000] {
        assert_eq!(zone.offset_at(at), local_utc_offset(at), "{at}");
    }
}

fn on_a_build_machine() -> bool {
    std::env::var_os("GITHUB_ACTIONS").is_some()
}

fn tzutil(args: &[&str]) -> Option<String> {
    let out = Command::new("tzutil.exe").args(args).output().ok()?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    out.status.success().then_some(said)
}

/// Sets the zone that was there before, also after a failure.
struct Before(String);
impl Drop for Before {
    fn drop(&mut self) {
        tzutil(&["/s", &self.0]);
        // The program looks again after a second.
        std::thread::sleep(Duration::from_millis(1100));
    }
}

/// Changes the zone of the computer, so it runs only on a build machine that is thrown away.
#[test]
fn a_changed_setting_is_followed_without_a_new_start() {
    if !on_a_build_machine() {
        eprintln!("not run: it would change the clock of this computer");
        return;
    }
    let _turn = SETTING.lock().unwrap_or_else(PoisonError::into_inner);
    let _before = Before(tzutil(&["/g"]).expect("the zone of now"));
    for (key, name, changes) in ZONES {
        tzutil(&["/s", key]).expect("this machine lets its zone be changed");
        let end = Instant::now() + Duration::from_secs(5);
        let told = loop {
            let told = local_time_zone_name();
            // The older name of the same zone.
            let same =
                told == Some(name) || (name == "Asia/Kolkata" && told == Some("Asia/Calcutta"));
            if same || Instant::now() > end {
                break told;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(
            told.is_some_and(|told| told == name || told == "Asia/Calcutta"),
            "{key}: {told:?}"
        );
        check(local_time_zone(), key, changes);
    }
    // Somebody who switched daylight saving off has winter all year.
    tzutil(&["/s", "Eastern Standard Time_dstoff"]).expect("without daylight saving");
    let end = Instant::now() + Duration::from_secs(5);
    while local_utc_offset(1_783_000_000) != -300 * MINUTE {
        assert!(Instant::now() < end, "summer time stays");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(local_utc_offset(1_768_000_000), -300 * MINUTE);
    assert_eq!(local_time_zone_name(), None, "New York has summer time");
}
