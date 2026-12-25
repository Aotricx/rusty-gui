//! Whether the desktop is set to dark colors, as Linux desktops tell programs.
//!
//! The settings portal answers for every desktop. A desktop that has no preference counts as
//! light, which is what its light mode says, unless its GTK theme is a dark one.

use super::dbus::{Connection, Message, Value};
use std::{
    process::{Command, Stdio},
    time::Duration,
};

/// How long the portal may take. A window can be waiting for the answer.
const PATIENCE: Duration = Duration::from_millis(500);

/// Whether the desktop is set to dark colors. `None` when it does not say.
///
/// This asks another program and can take a moment, half a second at most when it hangs.
#[must_use]
pub fn prefers_dark() -> Option<bool> {
    let bus = Connection::session().ok();
    bus.and_then(|bus| dark(|space, key| portal(&bus, space, key)))
        .or_else(|| dark(gsettings))
}

/// The answer from settings read with `read`.
fn dark(read: impl Fn(&str, &str) -> Option<Value>) -> Option<bool> {
    let theme = || {
        let theme = read("org.gnome.desktop.interface", "gtk-theme")?;
        Some(theme.as_str()?.to_lowercase().contains("dark"))
    };
    match read("org.freedesktop.appearance", "color-scheme").and_then(|v| v.as_u32()) {
        Some(1) => Some(true),
        Some(2) => Some(false),
        Some(_) => Some(theme().unwrap_or(false)),
        None => theme(),
    }
}

/// One setting from the desktop portal.
fn portal(bus: &Connection, space: &str, key: &str) -> Option<Value> {
    let call = Message::method_call(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        "Read",
    )
    .with_body(vec![Value::str(space), Value::str(key)]);
    let mut value = bus.call(call, PATIENCE).ok()?.body.into_iter().next()?;
    // The answer is wrapped twice by the first versions and once by others.
    while let Value::Variant(inner) = value {
        value = *inner;
    }
    Some(value)
}

/// One setting from GNOME's own store, for a desktop without a portal.
fn gsettings(space: &str, key: &str) -> Option<Value> {
    let space = match space {
        "org.freedesktop.appearance" => "org.gnome.desktop.interface",
        space => space,
    };
    let said = Command::new("gsettings")
        .args(["get", space, key])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|said| said.status.success())?;
    let said = String::from_utf8_lossy(&said.stdout);
    Some(match said.trim().trim_matches('\'') {
        "default" => Value::U32(0),
        "prefer-dark" => Value::U32(1),
        "prefer-light" => Value::U32(2),
        other => Value::str(other),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::super::dbus::fake::{FakeBus, FakeReply};
    use super::*;

    #[test]
    fn the_desktop_says_whether_it_is_dark() {
        let bus = FakeBus::start().expect("bus");
        let client = Connection::connect_address(&bus.address()).expect("client");
        for (scheme, theme, wanted) in [
            (Some(1), "Adwaita", Some(true)),
            (Some(2), "Yaru-dark", Some(false)),
            // GNOME's light mode is no preference.
            (Some(0), "Adwaita", Some(false)),
            (Some(0), "Yaru-dark", Some(true)),
            (None, "Mint-Y-Dark", Some(true)),
            (None, "", None),
        ] {
            bus.set_handler(move |m| {
                let key = m.body.get(1).and_then(Value::as_str);
                let value = match (key, scheme) {
                    (Some("color-scheme"), Some(scheme)) => Value::U32(scheme),
                    (Some("gtk-theme"), _) if !theme.is_empty() => Value::str(theme),
                    _ => return FakeReply::Error("org.freedesktop.X".into(), String::new()),
                };
                FakeReply::Return(vec![Value::variant(Value::variant(value))])
            });
            let found = dark(|space, key| portal(&client, space, key));
            assert_eq!(found, wanted, "{scheme:?} {theme}");
        }
    }
}
