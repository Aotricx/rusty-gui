//! Live check of macOS notifications from an application bundle.
//!
//! Run it through `scripts/check-macos-notifications.sh`, which builds a signed throwaway app
//! around it. It asks for quiet permission only, so no prompt and no banner appears, and it takes
//! back every notification it sends.
//!
//! Without arguments it runs the checks as an application. `notification_check helper`
//! runs as a helper process of the same bundle, which must not be able to notify.

#[cfg(target_os = "macos")]
fn main() {
    let helper = std::env::args().any(|a| a == "helper");
    // `open` starts the application without arguments.
    let failed = if helper { app::helper() } else { app::run() };
    println!("RESULT {}", if failed == 0 { "ok" } else { "failed" });
    std::process::exit(i32::from(failed != 0));
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("this check is for macOS");
}

#[cfg(target_os = "macos")]
mod app {
    use rusty_gui::platform::events::channel_sink;
    use rusty_gui::platform::notify::{
        CloseReason, Delivery, Notification, NotificationEvent, Notifier, NotifyError,
        allow_quietly,
    };
    use rusty_gui::platform::permissions::{self, Permission, Status};
    use std::ffi::{c_char, c_void};
    use std::time::Duration;

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, secs: f64, ret: u8) -> i32;
    }

    struct Checks(usize);
    impl Checks {
        fn that(&mut self, what: &str, ok: bool, detail: impl std::fmt::Debug) {
            println!("{} {what}: {detail:?}", if ok { "ok  " } else { "FAIL" });
            self.0 += usize::from(!ok);
        }
    }

    pub fn helper() -> usize {
        let mut checks = Checks(0);
        let (sink, _events) = channel_sink::<NotificationEvent>();
        match Notifier::new("Helper", sink) {
            Ok(notifier) => {
                let sent = notifier.notify(&Notification::new("Helper", "must not appear"));
                let refused = matches!(sent, Err(NotifyError::Unavailable(_)));
                checks.that("a helper cannot notify", refused, &sent);
            }
            Err(e) => checks.that("a helper gets a notifier", false, e),
        }
        // It can read the application's status. Asking must return at once, without a prompt.
        let before = permissions::status(&Permission::Notifications);
        let asked = permissions::request(&Permission::Notifications);
        let same = asked == before && before != Status::NotApplicable;
        checks.that("a helper reads but does not ask", same, (before, asked));
        checks.0
    }

    pub fn run() -> usize {
        // SAFETY: `+[NSApplication sharedApplication]` on the main thread.
        unsafe {
            let shared: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const c_void);
            shared(
                objc_getClass(c"NSApplication".as_ptr()),
                sel_registerName(c"sharedApplication".as_ptr()),
            );
        }
        // On the main thread the question is never put, so this must return without a prompt.
        let before = permissions::request(&Permission::Notifications);
        let worker = std::thread::spawn(move || checks(before));
        while !worker.is_finished() {
            // SAFETY: runs the main thread's own run loop for a short slice.
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 0) };
        }
        worker.join().unwrap_or(1)
    }

    fn checks(before: Status) -> usize {
        let mut checks = Checks(0);
        println!("     status at the start: {before:?}");
        println!(
            "     settings page: {:?}",
            permissions::settings_url(&Permission::Notifications)
        );
        let quiet = allow_quietly();
        checks.that("quiet permission", quiet == Status::Granted, quiet);
        if quiet != Status::Granted {
            return checks.0; // Going on would put a prompt on the screen.
        }

        let (sink, events) = channel_sink::<NotificationEvent>();
        let notifier = match Notifier::new("Notification check", sink) {
            Ok(notifier) => notifier,
            Err(e) => {
                checks.that("a notifier", false, e);
                return checks.0;
            }
        };
        let name = notifier.backend_name();
        checks.that("the bundle's backend", name == "user-notifications", name);

        let message = |token: &str| {
            Notification::new("Notification check", "This one is taken back by itself.")
                .with_token(token)
                .with_thread("check")
                .with_category("im.received")
                .with_action("read", "Mark read")
                .with_action("dismiss", "Dismiss")
                .with_sound(false)
        };
        let withdrawn = |token: &str| NotificationEvent::Closed {
            token: token.into(),
            reason: CloseReason::Programmatic,
        };
        // The token sits in the notification itself, so finding it by token proves both that the
        // system accepted and lists the notification and that the token survives the trip.
        let odd = "chat \"1\" \u{e9}\n2";
        let sent = notifier.notify(&message(odd));
        checks.that("shown", matches!(sent, Ok(Delivery::Tracked)), &sent);
        std::thread::sleep(Duration::from_secs(1));
        let back = notifier.withdraw(odd);
        checks.that("listed and withdrawn", matches!(back, Ok(true)), &back);
        let event = events.recv_timeout(Duration::from_secs(1));
        checks.that("its event", event == Ok(withdrawn(odd)), &event);
        std::thread::sleep(Duration::from_millis(500));
        let again = notifier.withdraw(odd);
        checks.that("gone", matches!(again, Ok(false)), &again);

        for token in ["old", "new"] {
            let sent = notifier.notify(&message(token).with_tag("same"));
            checks.that("tagged", sent.is_ok(), &sent);
            std::thread::sleep(Duration::from_secs(1));
        }
        let old = notifier.withdraw("old");
        checks.that("the tag replaced the first", matches!(old, Ok(false)), &old);
        let new = notifier.withdraw("new");
        checks.that("by the second", matches!(new, Ok(true)), &new);

        let status = permissions::status(&Permission::Notifications);
        checks.that("still allowed", status == Status::Granted, status);
        checks.0
    }
}
