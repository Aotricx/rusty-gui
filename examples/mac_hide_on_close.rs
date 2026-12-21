//! Smoke test for the AppKit close policy. Only touches the example's own windows.
//! Pass --quit to request application termination while the main window is hidden.
#[cfg(not(target_os = "macos"))]
fn main() {}
#[cfg(target_os = "macos")]
fn main() -> Result<(), String> {
    smoke::run()
}

#[cfg(target_os = "macos")]
mod smoke {
    use rusty_gui::{
        WindowAction, WindowCommandExecutor, WindowConfig, WindowHandle,
        platform::{WindowContent, macos::MacWindowExecutor as Executor, run_windows},
        prelude::*,
        window::WindowSettings,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Probe(Text, Arc<AtomicUsize>);
    impl Widget for Probe {
        fn id(&self) -> WidgetId {
            self.0.id()
        }
        fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
            self.0.measure(c, ctx)
        }
        fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
            self.0.layout(r, ctx)
        }
        fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
            self.0.paint(c, ctx)
        }
        fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
            if matches!(e, Event::Wake | Event::User(_)) {
                self.1.fetch_add(1, Ordering::Relaxed);
            }
            EventResponse::IGNORED
        }
    }
    fn check(ok: bool, what: &str) {
        if !ok {
            eprintln!("Failed: {what}");
            std::process::exit(1);
        }
    }

    // Invoke the Dock reopen callback directly on this example's NSApplication delegate.
    fn reopen() {
        use std::ffi::c_void;
        type Id = *mut c_void;
        #[link(name = "objc")]
        unsafe extern "C" {
            fn objc_getClass(name: *const std::ffi::c_char) -> Id;
            fn sel_registerName(name: *const std::ffi::c_char) -> Id;
            fn objc_msgSend();
        }
        unsafe {
            let get: unsafe extern "C" fn(Id, Id) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            let app = get(
                objc_getClass(c"NSApplication".as_ptr()),
                sel_registerName(c"sharedApplication".as_ptr()),
            );
            if std::env::args().any(|arg| arg == "--quit") {
                let terminate: unsafe extern "C" fn(Id, Id, Id) =
                    std::mem::transmute(objc_msgSend as *const c_void);
                println!("Requesting Quit with hidden owner");
                terminate(
                    app,
                    sel_registerName(c"terminate:".as_ptr()),
                    std::ptr::null_mut(),
                );
                return;
            }
            let delegate = get(app, sel_registerName(c"delegate".as_ptr()));
            let call: unsafe extern "C" fn(Id, Id, Id, u8) -> u8 =
                std::mem::transmute(objc_msgSend as *const c_void);
            call(
                delegate,
                sel_registerName(c"applicationShouldHandleReopen:hasVisibleWindows:".as_ptr()),
                app,
                1,
            );
        }
    }
    pub fn run() -> Result<(), String> {
        let events = Arc::new(AtomicUsize::new(0));
        let probe = Probe(Text::new("Hide on user close"), events.clone());
        let handle = WindowHandle::new();
        let mut main = WindowSettings::from(WindowConfig::desktop(
            "Hide on close",
            360,
            200,
            Theme::default_dark(),
        ));
        main.handle = Some(handle.clone());
        let other = WindowSettings::from(WindowConfig::desktop(
            "Regular window",
            360,
            200,
            Theme::default_dark(),
        ));
        Executor::defer(move |ex| {
            let ids = ex.ids();
            check(ids.len() == 2, "two windows");
            let (a, b) = (ids[0], ids[1]);
            check(ex.set_hide_on_close(a, true).is_ok(), "opt in");
            check(ex.apply(a, WindowAction::Focus).is_ok(), "focus");
            check(
                ex.perform_close(a).is_ok() && matches!(ex.is_visible(a), Ok(false)),
                "hide",
            );
            check(
                handle.wake() && handle.post_user_event(1, "hello"),
                "enqueue",
            );
            Executor::defer(move |ex| {
                check(
                    events.load(Ordering::Relaxed) == 2,
                    "hidden wake and user events",
                );
                check(
                    matches!(ex.is_visible(b), Ok(true)),
                    "regular window survives",
                );
                reopen();
                check(matches!(ex.is_visible(a), Ok(true)), "Dock reopen");
                check(
                    ex.perform_close(a).is_ok() && matches!(ex.is_visible(a), Ok(false)),
                    "rehide",
                );
                check(
                    ex.apply(a, WindowAction::Focus).is_ok()
                        && matches!(ex.is_visible(a), Ok(true)),
                    "explicit focus",
                );
                check(
                    ex.perform_close(a).is_ok() && matches!(ex.is_visible(a), Ok(false)),
                    "hide owner before ordinary close",
                );
                check(
                    ex.perform_close(b).is_ok() && !ex.ids().contains(&b),
                    "ordinary close",
                );
                check(
                    matches!(ex.is_visible(a), Ok(false)),
                    "owner remains hidden when companion closes",
                );
                check(
                    ex.set_hide_on_close(a, false).is_ok() && matches!(ex.is_visible(a), Ok(true)),
                    "disable restores hidden window",
                );
                check(ex.set_hide_on_close(a, true).is_ok(), "opt in again");
                check(
                    ex.perform_close(a).is_ok() && matches!(ex.is_visible(a), Ok(false)),
                    "hide before explicit close",
                );
                println!(
                    "AppKit hide, hidden events, Dock reopen, focus, ordinary close and opt-out passed"
                );
                check(
                    ex.apply(a, WindowAction::Close).is_ok(),
                    "programmatic close",
                );
                check(!handle.wake(), "programmatic close invalidates handle");
            });
        });
        run_windows([
            (main, WindowContent::Widget(Box::new(probe))),
            (
                other,
                WindowContent::Widget(Box::new(Text::new("Regular close"))),
            ),
        ])
    }
}
