//! macOS notifications through `osascript`'s `display notification`.
//!
//! `UNUserNotificationCenter` refuses to work without an app bundle identifier and the
//! legacy `NSUserNotification` is removed from current systems, so this backend uses the
//! one path that works for any process. The title and body are passed as `argv` items to a
//! fixed script, never spliced into its source, so text cannot inject script code.
//! Notifications are shown by the system's script host: clicking one cannot be observed,
//! so this backend is untracked and delivers no events.

use super::{Backend, Notification, NotificationEvent, NotifyError, Slot};
use crate::platform::events::EventSink;
use std::io::Write;
use std::process::{Command, Stdio};

const SCRIPT: &str = "on run argv\n\
display notification (item 2 of argv) with title (item 1 of argv) subtitle (item 3 of argv)\n\
end run\n";

struct Osascript {
    app: String,
}

pub(super) fn create(
    app_name: &str,
    _sink: EventSink<NotificationEvent>,
) -> Result<Box<dyn Backend>, NotifyError> {
    Ok(Box::new(Osascript {
        app: app_name.to_string(),
    }))
}

impl Backend for Osascript {
    fn show(&self, n: &Notification, _slot: Option<Slot>) -> Result<(), NotifyError> {
        let mut child = Command::new("/usr/bin/osascript")
            .arg("-")
            .arg(if n.title.is_empty() {
                &self.app
            } else {
                &n.title
            })
            .arg(&n.body)
            .arg(if n.title.is_empty() { "" } else { &self.app })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(SCRIPT.as_bytes())
                .map_err(|e| NotifyError::Failed(e.to_string()))?;
        }
        let status = child
            .wait()
            .map_err(|e| NotifyError::Failed(e.to_string()))?;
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

    fn can_track(&self) -> bool {
        false
    }
}
