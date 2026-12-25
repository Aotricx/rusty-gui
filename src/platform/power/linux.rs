//! logind inhibitor lock through `systemd-inhibit`.
//!
//! logind hands the lock out as a file descriptor over D-Bus, and the lock lives exactly as
//! long as that descriptor stays open. `systemd-inhibit` owns the descriptor for the
//! lifetime of the command it wraps, so the wrapped command is `tail --pid=<ours> -f
//! /dev/null`: it blocks until this process exits, which also covers a crash.
use super::{Mechanism, PowerError, Supply};
use crate::platform::process::{kill_process_group, spawn_group_leader};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const MECHANISM: Mechanism = Mechanism::SystemdInhibit;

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
        let mut last = PowerError::Unavailable("no inhibitor tried".into());
        for what in kinds {
            match Self::try_what(&inhibit, &tail, what, reason) {
                Ok(hold) => return Ok(hold),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn try_what(inhibit: &str, tail: &str, what: &str, reason: &str) -> Result<Self, PowerError> {
        let mut cmd = Command::new(inhibit);
        cmd.args([
            &format!("--what={what}"),
            "--who=Rusty GUI",
            &format!("--why={reason}"),
            "--mode=block",
            tail,
            &format!("--pid={}", std::process::id()),
            "-f",
            "/dev/null",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        let mut child =
            spawn_group_leader(&mut cmd).map_err(|e| PowerError::Failed(e.to_string()))?;
        // `systemd-inhibit` exits at once when logind refuses; a live child after a short
        // grace period means the lock is held.
        let deadline = Instant::now() + Duration::from_millis(150);
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut why = String::new();
                    if let Some(mut err) = child.stderr.take() {
                        let _ = err.read_to_string(&mut why);
                    }
                    return Err(PowerError::Unavailable(format!(
                        "systemd-inhibit exited with {status}: {}",
                        why.trim()
                    )));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => return Err(PowerError::Failed(e.to_string())),
            }
        }
        Ok(Self { child })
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
}
