//! macOS notifications.
//!
//! An application in a bundle sends through `UNUserNotificationCenter` ([`center`]), so its own
//! name and icon appear and clicks come back. That framework raises an exception in a process
//! without a bundle, so a bare binary uses `osascript`'s `display notification` instead: the
//! system's script host shows those, clicking one cannot be observed, and sound, icons, action
//! buttons, replacing and withdrawing are not supported. The title and body are passed as `argv`
//! items to a fixed script, never spliced into its source, so text cannot inject script code.
//!
//! A bundle never falls back to `osascript`. That would go around the person's refusal.

use super::{Backend, Notification, NotificationEvent, NotifyError, Slot, Tracking};
use crate::platform::events::EventSink;
use crate::untrusted::display_text;
use std::io::Write;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

mod center;
pub(super) use center::allow_quietly;
pub(in crate::platform) use center::{request, settings_url, status};

/// Longest title and body handed to the system, in characters.
const MAX_TITLE: usize = 256;
const MAX_BODY: usize = 2048;
/// How long `osascript` may run before it is killed.
const TIMEOUT: Duration = Duration::from_secs(10);

/// `text` without NUL or other controls (an argument holding NUL fails the spawn), capped.
fn argument(text: &str, max: usize) -> String {
    display_text(text).chars().take(max).collect()
}

/// The script's `argv`: heading, body and subtitle.
fn arguments(app: &str, n: &Notification) -> [String; 3] {
    let (heading, subtitle) = if n.title.is_empty() {
        (app, "")
    } else {
        (n.title.as_str(), app)
    };
    [
        argument(heading, MAX_TITLE),
        argument(&n.body, MAX_BODY),
        argument(subtitle, MAX_TITLE),
    ]
}

/// Waits for `child`, killing it at the deadline. It is reaped on every path.
fn reap(mut child: Child, timeout: Duration) -> std::io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => break,
        }
    }
    let _ = child.kill();
    child.wait()
}

const SCRIPT: &str = "on run argv\n\
display notification (item 2 of argv) with title (item 1 of argv) subtitle (item 3 of argv)\n\
end run\n";

struct Osascript {
    app: String,
}

pub(super) fn create(
    app_name: &str,
    sink: EventSink<NotificationEvent>,
) -> Result<Box<dyn Backend>, NotifyError> {
    if center::bundle_id().is_some() {
        return Ok(Box::new(center::Center::new(sink)));
    }
    Ok(Box::new(Osascript {
        app: app_name.to_string(),
    }))
}

impl Backend for Osascript {
    fn show(&self, n: &Notification, _slot: Option<Slot>) -> Result<(), NotifyError> {
        let mut child = Command::new("/usr/bin/osascript")
            .arg("-")
            .args(arguments(&self.app, n))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
        // Dropping stdin closes it, so the script host sees the end of the script.
        let written = child
            .stdin
            .take()
            .map_or(Ok(()), |mut stdin| stdin.write_all(SCRIPT.as_bytes()));
        let status = reap(child, TIMEOUT);
        written.map_err(|e| NotifyError::Failed(e.to_string()))?;
        let status = status.map_err(|e| NotifyError::Failed(e.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(NotifyError::Failed(format!(
                "osascript exited with {status}"
            )))
        }
    }

    fn name(&self) -> &'static str {
        "osascript"
    }

    fn tracking(&self) -> Tracking {
        Tracking::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_carry_no_nul_and_are_capped() {
        let n = Notification::new("a\0b", &"x".repeat(MAX_BODY * 2));
        let args = arguments("App\0", &n);
        assert!(args.iter().all(|a| !a.contains('\0')), "{args:?}");
        assert!(args[0].starts_with('a') && args[0].ends_with('b'));
        assert_eq!(args[1].chars().count(), MAX_BODY);
    }

    #[test]
    fn a_hung_child_is_killed_and_reaped() {
        let child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let status = reap(child, Duration::from_millis(50)).unwrap();
        assert!(!status.success());
    }
}
