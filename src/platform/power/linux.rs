//! logind inhibitor lock through `systemd-inhibit`.
//!
//! logind hands the lock out as a file descriptor over D-Bus, and the lock lives exactly as
//! long as that descriptor stays open. `systemd-inhibit` owns the descriptor for the
//! lifetime of the command it wraps, so the wrapped command ends in `tail --pid=<ours> -f
//! /dev/null`: it blocks until this process exits, which also covers a crash. It first writes
//! one line. Only then is the lock held: a refusal can take seconds on a busy machine.
use super::{Mechanism, PowerError, Supply};
use crate::platform::process::{kill_process_group, spawn_group_leader};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub(super) const MECHANISM: Mechanism = Mechanism::SystemdInhibit;

/// How long logind may take to grant or refuse a hold.
const ANSWER: Duration = Duration::from_secs(5);

fn find(names: &[&str]) -> Option<String> {
    ["/usr/bin", "/bin", "/usr/local/bin"]
        .iter()
        .flat_map(|dir| names.iter().map(move |n| format!("{dir}/{n}")))
        .find(|p| std::path::Path::new(p).is_file())
}

pub(super) struct Hold {
    child: Child,
}

impl Hold {
    pub(super) fn acquire(reason: &str) -> Result<Self, PowerError> {
        // Blocking `sleep` needs a seat or authorisation (polkit denies it to a remote login);
        // blocking `idle` alone is always allowed and is what stops automatic suspend.
        Self::first_of(&["idle:sleep", "idle"], reason)
    }

    pub(super) fn acquire_lid(reason: &str) -> Result<Self, PowerError> {
        Self::first_of(&["handle-lid-switch"], reason)
    }

    fn first_of(kinds: &[&str], reason: &str) -> Result<Self, PowerError> {
        let inhibit = find(&["systemd-inhibit"]).ok_or_else(|| {
            PowerError::Unavailable(
                "systemd-inhibit was not found (it needs systemd-logind)".into(),
            )
        })?;
        let tail =
            find(&["tail"]).ok_or_else(|| PowerError::Unavailable("tail was not found".into()))?;
        let sh = find(&["sh"]).ok_or_else(|| PowerError::Unavailable("sh was not found".into()))?;
        let mut last = PowerError::Unavailable("no inhibitor tried".into());
        for what in kinds {
            match Self::try_what([&inhibit, &sh, &tail], what, reason) {
                Ok(hold) => return Ok(hold),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn try_what(
        [inhibit, sh, tail]: [&str; 3],
        what: &str,
        reason: &str,
    ) -> Result<Self, PowerError> {
        let mut cmd = Command::new(inhibit);
        cmd.args([
            &format!("--what={what}"),
            "--who=Rusty GUI",
            &format!("--why={reason}"),
            "--mode=block",
            sh,
            "-c",
            "echo; exec \"$0\" \"$@\" >/dev/null",
            tail,
            &format!("--pid={}", std::process::id()),
            "-f",
            "/dev/null",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let child = spawn_group_leader(&mut cmd).map_err(|e| PowerError::Failed(e.to_string()))?;
        // From here on every way out ends the helper.
        let mut hold = Self { child };
        let (tell, told) = std::sync::mpsc::channel();
        let out = hold.child.stdout.take();
        std::thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || {
                let held = out.is_some_and(|mut out| out.read_exact(&mut [0]).is_ok());
                let _ = tell.send(held);
            })
            .map_err(|e| PowerError::Failed(e.to_string()))?;
        match told.recv_timeout(ANSWER) {
            Ok(true) => Ok(hold),
            Ok(false) => {
                let status = (hold.child.wait()).map_err(|e| PowerError::Failed(e.to_string()))?;
                let mut why = String::new();
                if let Some(mut err) = hold.child.stderr.take() {
                    let _ = err.read_to_string(&mut why);
                }
                Err(PowerError::Unavailable(format!(
                    "systemd-inhibit exited with {status}: {}",
                    why.trim()
                )))
            }
            Err(_) => Err(PowerError::Unavailable(
                "systemd-logind did not answer".into(),
            )),
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let _ = kill_process_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn supply() -> Option<Supply> {
    read_supply(std::path::Path::new("/sys/class/power_supply"))
}

pub(super) fn saving() -> bool {
    read_saving(std::path::Path::new("/sys/firmware/acpi/platform_profile"))
}

fn read_saving(profile: &std::path::Path) -> bool {
    std::fs::read_to_string(profile).is_ok_and(|p| p.trim() == "low-power")
}

/// The kernel's list of power supplies: one folder each, with a file for each fact.
fn read_supply(list: &std::path::Path) -> Option<Supply> {
    let mut mains = None;
    let mut discharging = false;
    let mut charges = Vec::new();
    for entry in std::fs::read_dir(list).ok()?.flatten() {
        let fact = |name: &str| {
            std::fs::read_to_string(entry.path().join(name))
                .map(|text| text.trim().to_owned())
                .unwrap_or_default()
        };
        // The battery of a mouse or a headset is listed too.
        if fact("scope") == "Device" {
            continue;
        }
        if fact("type") == "Battery" {
            discharging |= fact("status") == "Discharging";
            charges.push(fact("capacity").parse::<u8>().ok().map(|p| p.min(100)));
        } else if let Ok(online) = fact("online").parse::<u8>() {
            // Several plugs are possible, and one that delivers is enough.
            mains = Some(mains == Some(true) || online != 0);
        }
    }
    if mains.is_none() && charges.is_empty() {
        return None;
    }
    Some(Supply {
        on_battery: match mains {
            Some(plugged) => !plugged && !charges.is_empty(),
            None => discharging,
        },
        percent: charges.iter().flatten().min().copied(),
        battery: !charges.is_empty(),
    })
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn wait_through_sleep(time: Duration) -> bool {
    use std::ffi::{c_int, c_long};
    const CLOCK_BOOTTIME: c_int = 7;
    const TIMER_ABSTIME: c_int = 1;
    const EINTR: c_int = 4;
    #[repr(C)]
    struct Timespec {
        sec: c_long,
        nsec: c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, out: *mut Timespec) -> c_int;
        fn clock_nanosleep(
            clock: c_int,
            flags: c_int,
            until: *const Timespec,
            left: *mut Timespec,
        ) -> c_int;
    }
    let mut until = Timespec { sec: 0, nsec: 0 };
    // SAFETY: `until` is a live timespec, written once during the call.
    if unsafe { clock_gettime(CLOCK_BOOTTIME, &raw mut until) } != 0 {
        return false;
    }
    let nsec = until.nsec + time.subsec_nanos() as c_long;
    let sec = c_long::try_from(time.as_secs()).unwrap_or(c_long::MAX);
    until.sec = until.sec.saturating_add(sec);
    until.sec = until.sec.saturating_add(nsec / 1_000_000_000);
    until.nsec = nsec % 1_000_000_000;
    loop {
        // SAFETY: `until` is a valid point in time. An absolute wait writes no rest.
        match unsafe {
            clock_nanosleep(
                CLOCK_BOOTTIME,
                TIMER_ABSTIME,
                &raw const until,
                std::ptr::null_mut(),
            )
        } {
            0 => return true,
            EINTR => {}
            _ => return false,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(super) fn wait_through_sleep(_time: Duration) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_list_says_what_the_computer_runs_on() {
        let dir = std::env::temp_dir().join(format!("rg-supply-{}", std::process::id()));
        let plug = [("type", "Mains"), ("online", "0")];
        let cell = [
            ("type", "Battery"),
            ("status", "Discharging"),
            ("capacity", "41"),
        ];
        let mouse = [
            ("type", "Battery"),
            ("scope", "Device"),
            ("capacity", "5"),
            ("status", "Discharging"),
        ];
        let write = |name: &str, facts: &[(&str, &str)]| {
            let folder = dir.join(name);
            std::fs::create_dir_all(&folder).expect("folder");
            for (fact, value) in facts {
                std::fs::write(folder.join(fact), format!("{value}\n")).expect("fact");
            }
        };
        std::fs::create_dir_all(&dir).expect("dir");
        assert_eq!(read_supply(&dir), None);
        // A desktop with a wireless mouse.
        write("AC", &[plug[0], ("online", "1")]);
        write("hid-mouse", &mouse);
        let seen = |s: Option<Supply>| s.map(|s| (s.on_battery, s.percent, s.battery));
        assert_eq!(seen(read_supply(&dir)), Some((false, None, false)));
        // A laptop that is plugged in, and then is not.
        write("BAT0", &cell);
        assert_eq!(seen(read_supply(&dir)), Some((false, Some(41), true)));
        write("AC", &plug);
        assert_eq!(seen(read_supply(&dir)), Some((true, Some(41), true)));
        std::fs::remove_dir_all(&dir).expect("clean");
        assert_eq!(read_supply(&dir), None);
    }

    #[test]
    fn the_platform_profile_says_whether_energy_is_saved() {
        let file = std::env::temp_dir().join(format!("rg-profile-{}", std::process::id()));
        assert!(!read_saving(&file), "a computer without profiles");
        for (profile, saves) in [("balanced\n", false), ("low-power\n", true)] {
            std::fs::write(&file, profile).expect("profile");
            assert_eq!(read_saving(&file), saves);
        }
        std::fs::remove_file(&file).expect("clean");
    }
}
