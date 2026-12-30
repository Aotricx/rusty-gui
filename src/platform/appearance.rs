//! Whether the desktop is set to dark colors, and where its window buttons are, as Linux desktops
//! tell programs.
//!
//! The settings portal answers for every desktop. A desktop that has no preference counts as
//! light, which is what its light mode says, unless its GTK theme is a dark one.

use super::dbus::{Connection, Message, Value};
use std::{
    process::{Command, Stdio},
    sync::Arc,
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

/// Whether windows of this desktop have their Close button at the left. `None` when the desktop
/// does not say.
///
/// Desktops publish the order of the buttons for GTK programs, Plasma included. The first way
/// costs a moment, the second starts a short program.
#[must_use]
pub fn close_on_left() -> Option<bool> {
    let published = || super::x11_scale::published(b"Gtk/DecorationLayout");
    let stored = || {
        let layout = gsettings("org.gnome.desktop.wm.preferences", "button-layout")?;
        Some(layout.as_str()?.to_owned())
    };
    published()
        .as_deref()
        .and_then(layout_left)
        .or_else(|| stored().as_deref().and_then(layout_left))
}

/// The side of Close in a layout like `close,minimize:menu`: before the colon is the left.
fn layout_left(layout: &str) -> Option<bool> {
    let has = |side: &str| side.split(',').any(|name| name.trim() == "close");
    let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
    match (has(left), has(right)) {
        (_, true) => Some(false),
        (true, false) => Some(true),
        _ => None,
    }
}

/// Whether the desktop is set to high contrast.
pub(super) fn prefers_contrast() -> bool {
    let bus = Connection::session().ok();
    bus.is_some_and(|bus| contrast(|space, key| portal(&bus, space, key))) || contrast(gsettings)
}

/// The answer from settings read with `read`.
fn contrast(read: impl Fn(&str, &str) -> Option<Value>) -> bool {
    let on = |value: &Value| {
        value.as_bool() == Some(true) || value.as_u32() == Some(1) || value.as_str() == Some("true")
    };
    let theme = || {
        let theme = read("org.gnome.desktop.interface", "gtk-theme")?;
        Some(theme.as_str()?.to_lowercase().contains("highcontrast"))
    };
    read("org.freedesktop.appearance", "contrast").is_some_and(|v| on(&v))
        || read("org.gnome.desktop.a11y.interface", "high-contrast").is_some_and(|v| on(&v))
        || theme().unwrap_or(false)
}

/// Calls `changed` whenever the desktop may have switched between light and dark, to more contrast
/// or its window buttons to the other side, for as long as the answer is kept. `None` when the
/// desktop has nobody who would say so.
///
/// `changed` runs on a thread of its own and must not wait: ask [`prefers_dark`],
/// [`close_on_left`] and [`super::more_contrast`] on another one.
#[must_use]
pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> Option<Watch> {
    watch_on(Connection::session().ok()?, changed)
}

/// Keeps [`watch`] going. Dropping it ends it.
pub struct Watch {
    _bus: Connection,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").finish_non_exhaustive()
    }
}

fn watch_on(bus: Connection, changed: impl Fn() + Send + Sync + 'static) -> Option<Watch> {
    settings_on(bus, move |_, key, _| {
        if matches!(
            key,
            "color-scheme" | "contrast" | "high-contrast" | "gtk-theme" | "button-layout"
        ) {
            changed();
        }
    })
}

/// Calls `changed` with the space, the key and the new value of every setting that changes, as
/// [`watch`] does for the look.
pub(super) fn watch_settings(
    changed: impl Fn(&str, &str, &Value) + Send + Sync + 'static,
) -> Option<Watch> {
    settings_on(Connection::session().ok()?, changed)
}

/// One setting, from the desktop portal or from GNOME's own store.
pub(super) fn setting(space: &str, key: &str) -> Option<Value> {
    let bus = Connection::session().ok();
    bus.and_then(|bus| portal(&bus, space, key))
        .or_else(|| gsettings(space, key))
}

fn settings_on(
    bus: Connection,
    changed: impl Fn(&str, &str, &Value) + Send + Sync + 'static,
) -> Option<Watch> {
    const SETTINGS: &str = "org.freedesktop.portal.Settings";
    bus.on_signal(Arc::new(move |said| {
        if said.interface.as_deref() != Some(SETTINGS)
            || said.member.as_deref() != Some("SettingChanged")
        {
            return;
        }
        if let [Value::Str(space), Value::Str(key), value, ..] = said.body.as_slice() {
            let mut value = value;
            while let Value::Variant(inner) = value {
                value = inner;
            }
            changed(space, key, value);
        }
    }));
    let rule = format!("type='signal',interface='{SETTINGS}',member='SettingChanged'");
    let ask = Message::method_call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "AddMatch",
    )
    .with_body(vec![Value::str(rule)]);
    bus.call(ask, PATIENCE).ok()?;
    Some(Watch { _bus: bus })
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
    fn close_stands_where_the_desktop_puts_it() {
        for (layout, left) in [
            ("appmenu:close", Some(false)),
            (":minimize,maximize,close", Some(false)),
            ("close,minimize,maximize:", Some(true)),
            ("close, minimize:appmenu", Some(true)),
            ("icon:minimize,maximize", None),
            ("", None),
        ] {
            assert_eq!(layout_left(layout), left, "{layout}");
        }
    }

    #[test]
    fn a_desktop_asks_for_contrast_in_one_of_three_ways() {
        let says = |wanted: &'static str, value: Value| {
            contrast(move |_, key| (key == wanted).then(|| value.clone()))
        };
        assert!(says("contrast", Value::U32(1)));
        assert!(!says("contrast", Value::U32(0)));
        assert!(says("high-contrast", Value::str("true")));
        assert!(!says("high-contrast", Value::str("false")));
        assert!(says("gtk-theme", Value::str("HighContrastInverse")));
        assert!(!says("gtk-theme", Value::str("Adwaita")));
    }

    #[test]
    fn a_portal_can_report_high_contrast_as_a_boolean() {
        let bus = FakeBus::start().expect("bus");
        let client = Connection::connect_address(&bus.address()).expect("client");
        bus.set_handler(|m| {
            if m.body.get(1).and_then(Value::as_str) == Some("high-contrast") {
                FakeReply::Return(vec![Value::variant(Value::Bool(true))])
            } else {
                FakeReply::Error("org.freedesktop.X".into(), String::new())
            }
        });
        assert!(contrast(|space, key| portal(&client, space, key)));
    }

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

    #[test]
    fn a_switch_between_light_and_dark_is_heard_at_once() {
        let bus = FakeBus::start().expect("bus");
        let client = Connection::connect_address(&bus.address()).expect("client");
        let (tell, heard) = std::sync::mpsc::channel();
        let watch = watch_on(client, move || {
            let _ = tell.send(());
        });
        assert!(watch.is_some());
        let says = |space: &str, key: &str| {
            let path = "/org/freedesktop/portal/desktop";
            let interface = "org.freedesktop.portal.Settings";
            let value = Value::variant(Value::U32(1));
            bus.emit(
                Message::signal(path, interface, "SettingChanged").with_body(vec![
                    Value::str(space),
                    Value::str(key),
                    value,
                ]),
            );
        };
        says("org.gnome.desktop.interface", "clock-format");
        for (space, key) in [
            ("org.freedesktop.appearance", "color-scheme"),
            ("org.gnome.desktop.wm.preferences", "button-layout"),
        ] {
            says(space, key);
            heard.recv_timeout(Duration::from_secs(10)).expect("heard");
        }
        drop(watch);
        // Only the one that matters was passed on.
        assert!(heard.recv_timeout(Duration::from_secs(10)).is_err());
    }
}
