//! The formats of the running system, in a process of its own because they are shared.
use rusty_gui::locale::{Formats, current, follow_system, refresh, revision, set_current};

#[test]
fn the_owner_changes_a_setting_while_the_program_runs() {
    // Nothing reads the computer before the application asks for it.
    assert_eq!(*current(), Formats::default());
    assert!(!refresh());
    follow_system();
    let own = current();
    assert!(!refresh(), "a second reading finds nothing new");

    let before = revision();
    let other = Formats::clone(&own).with_hour12(!own.hour12());
    assert!(set_current(other.clone()));
    assert!(!set_current(other));
    assert_eq!(revision(), before + 1);
    assert_ne!(current().time(14, 5), own.time(14, 5));

    #[cfg(target_os = "macos")]
    announce();
    #[cfg(not(target_os = "macos"))]
    assert!(refresh());
    assert_eq!(current(), own);
    assert_eq!(revision(), before + 2);
}

/// The notice CoreFoundation gives this process, and no other, after a change in the settings.
#[cfg(target_os = "macos")]
fn announce() {
    use std::{ffi::c_void, ptr::null_mut};
    type Cf = *mut c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFLocaleCurrentLocaleDidChangeNotification: Cf;
        fn CFNotificationCenterGetLocalCenter() -> Cf;
        fn CFNotificationCenterPostNotification(c: Cf, name: Cf, object: Cf, info: Cf, now: u8);
    }
    // SAFETY: the name is a framework constant and the other arguments may be null.
    unsafe {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetLocalCenter(),
            kCFLocaleCurrentLocaleDidChangeNotification,
            null_mut(),
            null_mut(),
            1,
        );
    }
}
