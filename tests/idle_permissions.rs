//! Idle time and permission probes against the real OS, plus the Linux D-Bus idle monitors
//! against the fake bus. Nothing here prompts or changes a setting.
#![allow(clippy::expect_used)]
#[cfg(any(unix, windows))]
use rusty_gui::platform::idle;
use rusty_gui::platform::permissions::{self, Permission, Status};
#[cfg(any(unix, windows))]
use std::time::Duration;

#[cfg(target_os = "macos")]
#[test]
fn macos_idle_time_is_a_live_reading() {
    let first = idle::idle_time().expect("HIDIdleTime");
    assert!(first < Duration::from_secs(60 * 60 * 24 * 365));
    // Idle time only grows between reads unless the user touches input.
    std::thread::sleep(Duration::from_millis(1200));
    let second = idle::idle_time().expect("HIDIdleTime");
    assert!(
        second >= first + Duration::from_millis(900) || second < first,
        "idle {first:?} then {second:?}: either it advanced by the sleep or input reset it"
    );
    assert!(idle::idle_seconds().expect("seconds") <= second.as_secs() + 2);
}

/// Nobody touches a build machine, so there the time is long until this test moves the pointer.
#[cfg(windows)]
#[test]
fn windows_idle_time_grows_until_somebody_moves_the_pointer() {
    use rusty_gui::platform::synth::Input;
    let first = idle::idle_time().expect("GetLastInputInfo");
    std::thread::sleep(Duration::from_millis(1200));
    let second = idle::idle_time().expect("GetLastInputInfo");
    assert!(
        second >= first + Duration::from_millis(900) || second < first,
        "idle {first:?} then {second:?}: either it advanced by the sleep or input reset it"
    );
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        eprintln!("not run: it would move the pointer of this computer");
        return;
    }
    let mut input = Input::system().expect("input");
    input
        .move_to(rusty_gui::Point::new(40., 40.))
        .expect("move");
    input
        .move_to(rusty_gui::Point::new(80., 60.))
        .expect("move");
    let after = idle::idle_time().expect("GetLastInputInfo");
    assert!(after < Duration::from_secs(1), "still idle for {after:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_idle_from_the_session_bus() {
    use rusty_gui::platform::dbus::fake::{FakeBus, FakeReply};
    use rusty_gui::platform::dbus::{Connection, Value};
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| match m.interface.as_deref() {
        Some("org.gnome.Mutter.IdleMonitor") => FakeReply::Return(vec![Value::U64(4500)]),
        _ => FakeReply::Error(
            "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            "no".into(),
        ),
    });
    let conn = Connection::connect_address(&bus.address()).expect("connect");
    assert_eq!(
        idle::idle_from_bus(&conn).expect("mutter"),
        Duration::from_millis(4500)
    );
    bus.set_handler(|m| match m.interface.as_deref() {
        Some("org.freedesktop.ScreenSaver") => FakeReply::Return(vec![Value::U32(1200)]),
        _ => FakeReply::Error(
            "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            "no".into(),
        ),
    });
    assert_eq!(
        idle::idle_from_bus(&conn).expect("kde"),
        Duration::from_millis(1200)
    );
    bus.set_handler(|_| {
        FakeReply::Error(
            "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            "no".into(),
        )
    });
    assert!(idle::idle_from_bus(&conn).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_idle_without_a_display_or_bus_is_an_error_not_zero() {
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none()
    {
        assert!(idle::idle_time().is_err());
        assert!(idle::idle_from_x11().is_err());
    }
}

#[test]
fn permission_probes_do_not_prompt_and_settings_links_are_well_formed() {
    for p in [
        Permission::ScreenRecording,
        Permission::Accessibility,
        Permission::Microphone,
        Permission::FullDiskAccess,
    ] {
        let status = permissions::status(&p);
        if cfg!(target_os = "macos") {
            assert_ne!(status, Status::NotApplicable, "{p}");
            let url = permissions::settings_url(&p).expect("a macOS pane");
            assert!(
                url.starts_with("x-apple.systempreferences:com.apple.preference.security?Privacy_")
            );
        } else if cfg!(target_os = "linux") {
            assert_eq!(status, Status::NotApplicable, "{p}");
            assert!(permissions::settings_url(&p).is_none());
            assert!(permissions::open_settings(&p).is_err());
        }
    }
    if cfg!(target_os = "macos") {
        let urls: Vec<_> = [
            Permission::ScreenRecording,
            Permission::Accessibility,
            Permission::Microphone,
            Permission::Automation("com.apple.finder".into()),
            Permission::FullDiskAccess,
        ]
        .iter()
        .filter_map(permissions::settings_url)
        .collect();
        let unique: std::collections::HashSet<_> = urls.iter().collect();
        assert_eq!(urls.len(), 5);
        assert_eq!(unique.len(), 5);
    }
}

#[test]
fn notifications_have_no_permission_outside_an_app_bundle() {
    let p = Permission::Notifications;
    assert_eq!(permissions::status(&p), Status::NotApplicable);
    // Nothing to ask, so this returns at once instead of prompting.
    assert_eq!(permissions::request(&p), Status::NotApplicable);
    let url = permissions::settings_url(&p);
    assert_eq!(url.is_some(), cfg!(target_os = "macos"));
    assert!(url.is_none_or(|url| url.contains("com.apple.Notifications-Settings.extension")));
}

#[cfg(target_os = "macos")]
#[test]
fn automation_probe_for_a_missing_target_does_not_prompt() {
    let status = permissions::status(&Permission::Automation("com.example.not-running".into()));
    assert_eq!(status, Status::NotApplicable);
}

#[test]
fn permission_names_read_well() {
    assert_eq!(Permission::ScreenRecording.to_string(), "Screen Recording");
    assert_eq!(
        Permission::Automation("com.apple.finder".into()).to_string(),
        "Automation (com.apple.finder)"
    );
}
