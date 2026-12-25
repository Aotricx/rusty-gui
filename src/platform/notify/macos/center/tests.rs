//! What can be proven without a bundle: the notification objects themselves, the delegate's
//! answers to a response, and the lifetime of the blocks. `scripts/check-macos-notifications.sh`
//! covers the system's side.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call.

use super::*;
use crate::platform::events::channel_sink;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;

unsafe extern "C" {
    fn _Block_copy(block: *const c_void) -> *mut c_void;
    fn _Block_release(block: *const c_void);
}

thread_local! {
    /// Property values of the stand-in objects, by object and selector.
    static VALUES: RefCell<HashMap<(usize, usize), usize>> = RefCell::default();
}

extern "C" fn property(this: Id, name: Sel) -> Id {
    VALUES.with_borrow(|v| {
        v.get(&(this as usize, name as usize))
            .map_or(ptr::null_mut(), |v| *v as Id)
    })
}

/// An object with these properties. `UNNotification` and `UNNotificationResponse` have no
/// public initializer.
fn stand_in(values: &[(&str, Id)]) -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let class = *CLASS.get_or_init(|| unsafe {
        let class = objc_allocateClassPair(cls("NSObject"), c"RustyGuiStandIn".as_ptr(), 0);
        for name in ["request", "notification", "actionIdentifier"] {
            class_addMethod(class, sel(name), property as *const c_void, c"@@:".as_ptr());
        }
        objc_registerClassPair(class);
        class as usize
    });
    let object = unsafe { msg_id(class as Id, sel("new")) };
    VALUES.with_borrow_mut(|v| {
        for (name, value) in values {
            v.insert((object as usize, sel(name) as usize), *value as usize);
        }
    });
    object
}

fn notification(n: &Notification, sender: &str) -> Id {
    stand_in(&[("request", unsafe { build(n, sender) })])
}

fn response(n: &Notification, sender: &str, action: &str) -> Id {
    let action = unsafe { text(action) };
    stand_in(&[
        ("notification", notification(n, sender)),
        ("actionIdentifier", action),
    ])
}

fn open_id() -> String {
    unsafe { string(UNNotificationDefaultActionIdentifier) }.unwrap()
}
fn dismiss_id() -> String {
    unsafe { string(UNNotificationDismissActionIdentifier) }.unwrap()
}

/// A completion handler that counts its calls and keeps its argument.
#[repr(C)]
struct Counter {
    handler: Handler,
    calls: AtomicUsize,
    options: AtomicUsize,
}
unsafe extern "C" fn count(block: *const Handler, options: usize) {
    let counter = unsafe { &*block.cast::<Counter>() };
    counter.calls.fetch_add(1, Ordering::SeqCst);
    counter.options.store(options, Ordering::SeqCst);
}
impl Counter {
    fn new() -> Self {
        Self {
            handler: Handler {
                isa: ptr::addr_of!(_NSConcreteStackBlock).cast(),
                flags: 0,
                reserved: 0,
                invoke: count as *const c_void,
            },
            calls: AtomicUsize::new(0),
            options: AtomicUsize::new(0),
        }
    }
}

#[test]
fn only_an_app_bundle_with_an_identifier_uses_the_center() {
    let id = || Some("com.example.app".to_string());
    assert_eq!(app_bundle(id(), "/Applications/Example.app"), id());
    // A bare binary has its folder as its bundle, and can carry an identifier of its own.
    assert_eq!(app_bundle(None, "/usr/local/bin"), None);
    assert_eq!(app_bundle(id(), "/usr/local/bin"), None);
    assert_eq!(app_bundle(None, "/Applications/Example.app"), None);
    assert_eq!(
        app_bundle(Some(String::new()), "/Applications/Example.app"),
        None
    );
    assert_eq!(bundle_id(), None, "a test binary is bare");
    assert!(matches!(center(), Err(NotifyError::Unavailable(_))));
    assert_eq!(status(), Status::NotApplicable);
    assert_eq!(request(), Status::NotApplicable);
    assert_eq!(allow_quietly(), Status::NotApplicable);
}

#[test]
fn settings_open_on_the_apps_own_page() {
    let page = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
    assert_eq!(settings_link(None), page);
    assert_eq!(
        settings_link(Some("com.example.app-2")),
        format!("{page}?id=com.example.app-2")
    );
    assert_eq!(settings_link(Some("com.example&x=1")), page);
}

#[test]
fn authorization_values_are_allowed_denied_or_not_asked() {
    assert_eq!(status_of(0), Status::NotDetermined);
    assert_eq!(status_of(1), Status::Denied);
    assert_eq!(status_of(2), Status::Granted);
    assert_eq!(status_of(3), Status::Granted);
}

#[test]
fn a_request_carries_the_text_as_data() {
    let _pool = Pool::new();
    let n = Notification::new("Ada \"<b>\"", "one\ntwo & \u{202E}three\0")
        .with_token("chat \"1\"\0é")
        .with_thread("chat-1")
        .with_category("im.received")
        .with_action("read", "Mark read")
        .with_tag("t")
        .with_sound(false);
    unsafe {
        let request = build(&n, "me:0");
        let read = |from: Id, name: &str| string(msg_id(from, sel(name)));
        assert_eq!(read(request, "identifier").as_deref(), Some("tag:t"));
        let content = msg_id(request, sel("content"));
        assert_eq!(read(content, "title").as_deref(), Some("Ada \"<b>\""));
        assert_eq!(
            read(content, "body").as_deref(),
            Some("one\ntwo & <U+202E>three<U+0000>")
        );
        assert_eq!(read(content, "threadIdentifier").as_deref(), Some("chat-1"));
        assert_eq!(
            read(content, "categoryIdentifier"),
            Some(category_name(&n)),
            "the category with these buttons"
        );
        assert!(msg_id(content, sel("sound")).is_null());
        let shown = stand_in(&[("request", request)]);
        assert_eq!(info(shown, TOKEN).as_deref(), Some("chat \"1\"\0é"));
        assert_eq!(info(shown, SENDER).as_deref(), Some("me:0"));
        assert_eq!(info(shown, FRONT), None);

        let n = Notification::new("t", "").with_banner_in_front(true);
        let request = build(&n, "me:0");
        assert!(!msg_id(msg_id(request, sel("content")), sel("sound")).is_null());
        assert!(info(stand_in(&[("request", request)]), FRONT).is_some());
        assert_ne!(
            read(request, "identifier"),
            read(build(&n, "me:0"), "identifier"),
            "without a tag nothing is replaced"
        );
    }
}

#[test]
fn buttons_become_background_actions_of_one_category() {
    let _pool = Pool::new();
    let n = Notification::new("t", "b")
        .with_action("read", "Mark read")
        .with_action("dismiss", "Dismiss");
    let mut known = Vec::new();
    assert!(remember(&mut known, &n));
    assert!(!remember(&mut known, &n), "the same buttons again");
    unsafe {
        let category = category(&known[0]);
        assert_eq!(msg_usize(category, sel("options")), REPORT_DISMISS);
        let actions: Vec<_> = objects(msg_id(category, sel("actions")))
            .map(|a| {
                let read = |name| string(msg_id(a, sel(name))).unwrap();
                (
                    read("identifier"),
                    read("title"),
                    msg_usize(a, sel("options")),
                )
            })
            .collect();
        assert_eq!(
            actions,
            [
                ("action:read".into(), "Mark read".into(), 0),
                ("action:dismiss".into(), "Dismiss".into(), 0)
            ]
        );
    }
    for i in 0..MAX_CATEGORIES * 2 {
        let id = i.to_string();
        remember(
            &mut known,
            &Notification::new("t", "b").with_action(&id, "x"),
        );
    }
    assert_eq!(known.len(), MAX_CATEGORIES);
}

/// The sinks are shared by the process, so everything that routes through them is one test.
#[test]
fn responses_reach_the_notifier_that_sent_the_notification() {
    let _pool = Pool::new();
    let (sink, first) = channel_sink();
    let one = Center::new(sink);
    let (sink, second) = channel_sink();
    let two = Center::new(sink);
    let n = Notification::new("t", "b").with_token("chat-1");
    let activated = |action: &str| NotificationEvent::Activated {
        token: "chat-1".into(),
        action: action.into(),
    };

    unsafe {
        assert!(
            respond(response(&n, &two.sender, &open_id())),
            "a click brings the application forward"
        );
        assert_eq!(second.try_recv(), Ok(activated(DEFAULT_ACTION)));
        assert!(first.try_recv().is_err());

        assert!(!respond(response(&n, &one.sender, "action:read")));
        assert_eq!(first.try_recv(), Ok(activated("read")));
        assert!(!respond(response(&n, &one.sender, &dismiss_id())));
        assert_eq!(
            first.try_recv(),
            Ok(NotificationEvent::Closed {
                token: "chat-1".into(),
                reason: CloseReason::Dismissed
            })
        );
        assert!(!respond(response(&n, &one.sender, "com.example.unknown")));
        assert!(first.try_recv().is_err());

        // From an earlier run, and from a notifier that is gone.
        respond(response(&n, "0:9", "action:read"));
        assert_eq!(first.try_recv(), Ok(activated("read")));
        drop(one);
        respond(response(&n, "0:9", "action:read"));
        assert_eq!(second.try_recv(), Ok(activated("read")));
        assert!(first.try_recv().is_err());

        // Through the delegate object, which finishes the framework's handler exactly once.
        let done = Counter::new();
        let response = response(&n, &two.sender, "action:read");
        send!(delegate(),
            "userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:",
            ptr::null_mut() => Id, response => Id, &done.handler => *const Handler; ());
        assert_eq!(second.try_recv(), Ok(activated("read")));
        assert_eq!(done.calls.load(Ordering::SeqCst), 1);
        drop(two);
        respond(response);
    }
}

#[test]
fn in_front_a_banner_appears_only_when_asked_for() {
    let _pool = Pool::new();
    for (front, expected) in [
        (false, SHOW_LIST),
        (true, SHOW_LIST | SHOW_BANNER | SHOW_SOUND),
    ] {
        let n = Notification::new("t", "b").with_banner_in_front(front);
        let done = Counter::new();
        unsafe {
            send!(delegate(),
                "userNotificationCenter:willPresentNotification:withCompletionHandler:",
                ptr::null_mut() => Id, notification(&n, "me:0") => Id,
                &done.handler => *const Handler; ());
        }
        assert_eq!(done.calls.load(Ordering::SeqCst), 1);
        assert_eq!(done.options.load(Ordering::SeqCst), expected);
    }
}

#[test]
fn a_block_keeps_its_reply_exactly_as_long_as_the_system_keeps_the_block() {
    let reply: Arc<Reply<usize>> = Arc::new((Mutex::new(None), Condvar::new()));
    let block = Block::new(on_settings as *const c_void, &reply);
    assert_eq!(Arc::strong_count(&reply), 1, "the literal only borrows");
    unsafe {
        let heap = _Block_copy(ptr::from_ref(&block).cast());
        assert_eq!(Arc::strong_count(&reply), 2);
        let again = _Block_copy(heap);
        assert_eq!(Arc::strong_count(&reply), 2, "one heap block, retained");
        _Block_release(again);
        assert_eq!(Arc::strong_count(&reply), 2);

        // The waiting side leaves first, as after a timeout. The handler still has its reply.
        let watch = Arc::downgrade(&reply);
        drop(reply);
        Block::answer(heap.cast::<Block<usize>>(), 7);
        assert_eq!(watch.upgrade().and_then(|r| *lock(&r.0)), Some(7));
        // Released without having to run: nothing leaks and nothing is freed twice.
        _Block_release(heap);
        assert!(watch.upgrade().is_none());
    }
}

#[test]
fn waiting_ends_with_the_answer_or_at_the_deadline() {
    let answered = ask_and_wait(
        on_added as *const c_void,
        ANSWER_WAIT,
        |block: *const Block<Option<String>>| {
            let heap = unsafe { _Block_copy(block.cast()) } as usize;
            std::thread::spawn(move || unsafe {
                let block = heap as *const Block<Option<String>>;
                let call: unsafe extern "C" fn(*const Block<Option<String>>, Id) =
                    std::mem::transmute((*block).invoke);
                call(block, ptr::null_mut());
                _Block_release(block.cast());
            });
        },
    );
    assert_eq!(answered, Some(None));
    let silent = ask_and_wait::<usize>(
        on_settings as *const c_void,
        Duration::from_millis(20),
        |_| {},
    );
    assert_eq!(silent, None);
}
