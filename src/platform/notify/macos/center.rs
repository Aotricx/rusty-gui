//! `UNUserNotificationCenter` for an application in a bundle.
//!
//! Nothing about a shown notification is kept here. Its token travels in the request's
//! `userInfo` and comes back with the click, so a notification that waited for hours still
//! reports, and there is no table to bound.
//!
//! # Threads
//! Requests are made on the caller's thread. Their completion handlers run on a queue of the
//! framework and only store an answer and wake the caller. The delegate methods run on whichever
//! thread the framework picks; they read immutable objects, call the sink (which is
//! `Send + Sync`) and reach AppKit only through the main queue.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call.

use super::{MAX_BODY, MAX_TITLE, argument};
use crate::platform::events::EventSink;
use crate::platform::macos::{
    Bool, Id, Sel, bring_forward, class_addMethod, cls, msg_id, msg_usize, msg_void, msg_void_id,
    objc_msgSend, pthread_main_np, sel,
};
use crate::platform::macos_native::{objects, string};
use crate::platform::notify::{
    Backend, CloseReason, DEFAULT_ACTION, Notification, NotificationAction, NotificationEvent,
    NotifyError, Slot, Tracking,
};
use crate::platform::permissions::Status;
use std::ffi::{CString, c_char, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {
    static UNNotificationDefaultActionIdentifier: Id;
    static UNNotificationDismissActionIdentifier: Id;
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    /// The shared application object, null until something in this process created it.
    static NSApp: Id;
}
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    static _NSConcreteStackBlock: [*const c_void; 0];
}

/// How long the notification daemon may take to answer.
const ANSWER_WAIT: Duration = Duration::from_secs(5);
/// How long the person may take to answer the permission prompt.
const PROMPT_WAIT: Duration = Duration::from_secs(60);
/// Longest action label, in characters. A button shows far less.
const MAX_LABEL: usize = 64;
/// How many different sets of action buttons stay registered.
const MAX_CATEGORIES: usize = 32;

// UNAuthorizationOptions
const ASK_SOUND: usize = 1 << 1;
const ASK_ALERT: usize = 1 << 2;
const ASK_PROVISIONAL: usize = 1 << 6;
// UNNotificationPresentationOptions
const SHOW_SOUND: usize = 1 << 1;
const SHOW_LIST: usize = 1 << 3;
const SHOW_BANNER: usize = 1 << 4;
/// `UNNotificationCategoryOptionCustomDismissAction`: closing one is reported as well.
const REPORT_DISMISS: usize = 1;

// Keys of `userInfo`.
const TOKEN: &str = "token";
const SENDER: &str = "sender";
const FRONT: &str = "front";
/// Keeps an application's action ids apart from the system's.
const ACTION: &str = "action:";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Sends a message with arguments. The caller states the exact C types of the method.
macro_rules! send {
    ($obj:expr, $name:expr $(, $arg:expr => $ty:ty)* ; $ret:ty) => {{
        let f: unsafe extern "C" fn(Id, Sel $(, $ty)*) -> $ret =
            std::mem::transmute(objc_msgSend as *const c_void);
        f($obj, sel($name) $(, $arg)*)
    }};
}

/// Releases what this thread autoreleased; worker threads have no pool of their own.
struct Pool(Id);
impl Pool {
    fn new() -> Self {
        // SAFETY: creates a pool for the current thread, drained on the same thread below:
        // `Pool` holds a raw pointer, so it cannot be sent to another.
        Self(unsafe { msg_id(cls("NSAutoreleasePool"), sel("new")) })
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        // SAFETY: the pool made in `new`, drained once.
        unsafe { msg_void(self.0, sel("drain")) }
    }
}

/// An autoreleased `NSString` with exactly this text. `stringWithUTF8String:` would end a token
/// at its first NUL.
unsafe fn text(value: &str) -> Id {
    unsafe {
        let made = send!(msg_id(cls("NSString"), sel("alloc")), "initWithBytes:length:encoding:",
            value.as_ptr().cast() => *const c_void, value.len() => usize, 4 => usize; Id);
        msg_id(made, sel("autorelease"))
    }
}

unsafe fn array(items: &[Id]) -> Id {
    unsafe {
        send!(cls("NSArray"), "arrayWithObjects:count:",
            items.as_ptr() => *const Id, items.len() => usize; Id)
    }
}

// ------------------------------------------------------------------ the process and its bundle

/// The identifier when `path` is an application bundle that has one.
fn app_bundle(identifier: Option<String>, path: &str) -> Option<String> {
    let app = Path::new(path).extension().is_some_and(|e| e == "app");
    identifier.filter(|id| app && !id.is_empty())
}

/// This process's application bundle. `None` for a bare binary, for which
/// `currentNotificationCenter` would raise an exception.
pub(super) fn bundle_id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| {
        let _pool = Pool::new();
        // SAFETY: plain property reads. A null receiver answers null, which reads as `None`.
        unsafe {
            let bundle = msg_id(cls("NSBundle"), sel("mainBundle"));
            let path = string(msg_id(bundle, sel("bundlePath")))?;
            app_bundle(string(msg_id(bundle, sel("bundleIdentifier"))), &path)
        }
    })
    .as_deref()
}

/// Whether this process is the application itself. A daemon, a command-line tool or a helper
/// started from the same executable has the same bundle but never creates `NSApplication`. It
/// must not take the delegate, and with it the clicks, from the application.
fn is_the_app() -> bool {
    // SAFETY: a pointer-sized variable that AppKit writes once on the main thread; the atomic
    // load makes reading it from another thread sound.
    let app = unsafe { AtomicPtr::from_ptr(ptr::addr_of!(NSApp).cast_mut()) };
    !app.load(Ordering::Acquire).is_null()
}

/// The notification center, only in a process where asking for it is safe.
fn center() -> Result<Id, NotifyError> {
    if bundle_id().is_none() {
        return Err(NotifyError::Unavailable("not an application bundle".into()));
    }
    // SAFETY: the process has a bundle.
    let center = unsafe {
        msg_id(
            cls("UNUserNotificationCenter"),
            sel("currentNotificationCenter"),
        )
    };
    if center.is_null() {
        return Err(NotifyError::Unavailable("no notification center".into()));
    }
    Ok(center)
}

// ---------------------------------------------------------------------------- completion blocks

/// Where a completion handler puts its answer for the thread that waits.
type Reply<T> = (Mutex<Option<T>>, Condvar);

#[repr(C)]
struct Descriptor {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C" fn(*mut c_void, *const c_void),
    dispose: unsafe extern "C" fn(*const c_void),
}

/// An Objective-C block that captures one reference to a [`Reply`].
///
/// The literal starts on the caller's stack and only borrows the reference: the caller's `Arc`
/// outlives the call. The framework copies the block to the heap to keep it, which runs `copy`
/// and takes a reference of its own, and `dispose` gives it back when the heap block is freed.
/// The reply therefore lives as long as either side needs it, whether the handler runs once,
/// after the caller stopped waiting, or never.
#[repr(C)]
struct Block<T: 'static> {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: *const c_void,
    descriptor: *const Descriptor,
    reply: *const Reply<T>,
}

/// `BLOCK_HAS_COPY_DISPOSE`: the descriptor carries the two helpers.
const HAS_COPY_DISPOSE: i32 = 1 << 25;

impl<T: 'static> Block<T> {
    const DESCRIPTOR: &'static Descriptor = &Descriptor {
        reserved: 0,
        size: size_of::<Self>(),
        copy: Self::copy,
        dispose: Self::dispose,
    };

    /// `invoke` must be an `extern "C"` function that takes the block and then the arguments
    /// the framework documents for the handler.
    fn new(invoke: *const c_void, reply: &Arc<Reply<T>>) -> Self {
        Self {
            isa: ptr::addr_of!(_NSConcreteStackBlock).cast(),
            flags: HAS_COPY_DISPOSE,
            reserved: 0,
            invoke,
            descriptor: Self::DESCRIPTOR,
            reply: Arc::as_ptr(reply),
        }
    }

    /// The runtime has copied the block's bytes, `reply` included.
    unsafe extern "C" fn copy(_to: *mut c_void, from: *const c_void) {
        // SAFETY: `from` is a live block of this type, so its reply came from an `Arc` with at
        // least one reference left.
        unsafe { Arc::increment_strong_count((*from.cast::<Self>()).reply) }
    }

    unsafe extern "C" fn dispose(block: *const c_void) {
        // SAFETY: a heap copy of this type, freed once: this is the reference `copy` took.
        unsafe { Arc::decrement_strong_count((*block.cast::<Self>()).reply) }
    }

    /// Hands `value` to the waiting thread.
    ///
    /// # Safety
    /// `block` must be a live block of this type, as it is while its handler runs.
    unsafe fn answer(block: *const Self, value: T) {
        // SAFETY: the block is live, and holds a reference to the answer.
        let reply = unsafe { &*(*block).reply };
        *lock(&reply.0) = Some(value);
        reply.1.notify_all();
    }
}

/// Runs `start` with a block and waits for the handler. `None` when it did not run in time.
fn ask_and_wait<T: 'static>(
    invoke: *const c_void,
    wait: Duration,
    start: impl FnOnce(*const Block<T>),
) -> Option<T> {
    let reply: Arc<Reply<T>> = Arc::new((Mutex::new(None), Condvar::new()));
    let block = Block::new(invoke, &reply);
    start(&block);
    let (mut answer, _) = reply
        .1
        .wait_timeout_while(lock(&reply.0), wait, |answer| answer.is_none())
        .unwrap_or_else(|p| p.into_inner());
    answer.take()
}

unsafe fn error_text(error: Id) -> Option<String> {
    if error.is_null() {
        return None;
    }
    let text = unsafe { string(msg_id(error, sel("localizedDescription"))) };
    Some(text.unwrap_or_else(|| "unknown error".into()))
}

/// `void (^)(UNNotificationSettings *)`
unsafe extern "C" fn on_settings(block: *const Block<usize>, settings: Id) {
    unsafe { Block::answer(block, msg_usize(settings, sel("authorizationStatus"))) }
}
/// `void (^)(BOOL, NSError *)`
unsafe extern "C" fn on_permission(block: *const Block<Option<String>>, _: Bool, error: Id) {
    unsafe { Block::answer(block, error_text(error)) }
}
/// `void (^)(NSError *)`
unsafe extern "C" fn on_added(block: *const Block<Option<String>>, error: Id) {
    unsafe { Block::answer(block, error_text(error)) }
}
/// `void (^)(NSArray<UNNotification *> *)`: the identifier and token of each.
unsafe extern "C" fn on_delivered(block: *const Block<Vec<(String, String)>>, shown: Id) {
    unsafe {
        let all = objects(shown).filter_map(|notification| {
            let request = msg_id(notification, sel("request"));
            let id = string(msg_id(request, sel("identifier")))?;
            Some((id, info(notification, TOKEN)?))
        });
        Block::answer(block, all.collect());
    }
}

// ---------------------------------------------------------------------------------- permission

/// `UNAuthorizationStatus` as the application sees it.
fn status_of(raw: usize) -> Status {
    match raw {
        0 => Status::NotDetermined,
        1 => Status::Denied,
        // Authorized, provisional (quiet) and ephemeral.
        _ => Status::Granted,
    }
}

fn authorization(center: Id) -> Result<Status, NotifyError> {
    ask_and_wait(on_settings as *const c_void, ANSWER_WAIT, |block| unsafe {
        send!(center, "getNotificationSettingsWithCompletionHandler:",
            block => *const Block<usize>; ());
    })
    .map(status_of)
    .ok_or_else(|| NotifyError::Failed("the notification center does not answer".into()))
}

/// Whether this process has put the question. The lock is held while the person decides, so a
/// second notification waits for the same answer instead of asking again.
static ASKED: Mutex<bool> = Mutex::new(false);

/// Asks for permission and returns the status afterwards. `again` repeats a question that was
/// left unanswered earlier in this process.
fn question(center: Id, options: usize, again: bool) -> Result<Status, NotifyError> {
    // Never hold up the interface for an answer, and let no helper put the question.
    // SAFETY: plain libc query.
    if unsafe { pthread_main_np() } != 0 || !is_the_app() {
        return authorization(center);
    }
    let mut asked = lock(&ASKED);
    let status = authorization(center)?;
    if status != Status::NotDetermined || *asked && !again {
        return Ok(status);
    }
    *asked = true;
    let error = ask_and_wait(
        on_permission as *const c_void,
        PROMPT_WAIT,
        |block| unsafe {
            send!(center, "requestAuthorizationWithOptions:completionHandler:",
            options => usize, block => *const Block<Option<String>>; ());
        },
    );
    match authorization(center)? {
        // The system refused to ask, as it does for an application without a signature.
        Status::NotDetermined => match error.flatten() {
            Some(why) => Err(NotifyError::Failed(why)),
            None => Ok(Status::NotDetermined),
        },
        status => Ok(status),
    }
}

fn status_or_none(read: impl FnOnce(Id) -> Result<Status, NotifyError>) -> Status {
    let _pool = Pool::new();
    match center() {
        Ok(center) => read(center).unwrap_or(Status::NotDetermined),
        Err(_) => Status::NotApplicable,
    }
}

pub(in crate::platform) fn status() -> Status {
    status_or_none(authorization)
}

pub(in crate::platform) fn request() -> Status {
    status_or_none(|center| question(center, ASK_ALERT | ASK_SOUND, true))
}

pub(in crate::platform::notify) fn allow_quietly() -> Status {
    status_or_none(|center| question(center, ASK_ALERT | ASK_SOUND | ASK_PROVISIONAL, true))
}

fn settings_link(bundle: Option<&str>) -> String {
    let page = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
    let plain = |id: &&str| {
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    };
    match bundle.filter(plain) {
        Some(id) => format!("{page}?id={id}"),
        None => page.into(),
    }
}

/// The application's own page in the notification settings; the overview for a bare binary.
pub(in crate::platform) fn settings_url() -> &'static str {
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| settings_link(bundle_id()))
}

// ------------------------------------------------------------------------------------ delegate

/// The sinks of the living notifiers, oldest first, by [`Center::sender`].
static SINKS: Mutex<Vec<(String, EventSink<NotificationEvent>)>> = Mutex::new(Vec::new());

/// Delivers to the notifier that sent the notification. One left over from an earlier run of
/// the application goes to the oldest notifier.
fn deliver(sender: Option<&str>, event: NotificationEvent) {
    let sink = {
        let sinks = lock(&SINKS);
        let own = sinks.iter().find(|(id, _)| Some(id.as_str()) == sender);
        own.or(sinks.first()).map(|(_, sink)| sink.clone())
    };
    if let Some(sink) = sink {
        sink(event);
    }
}

/// What the person did, from the response's action identifier.
fn event_of(action: &str, token: String, open: &str, dismiss: &str) -> Option<NotificationEvent> {
    if action == dismiss {
        return Some(NotificationEvent::Closed {
            token,
            reason: CloseReason::Dismissed,
        });
    }
    let action = if action == open {
        DEFAULT_ACTION
    } else {
        action.strip_prefix(ACTION)?
    };
    Some(NotificationEvent::Activated {
        token,
        action: action.into(),
    })
}

/// How a notification appears while the application is in front.
fn presentation(front: bool) -> usize {
    if front {
        SHOW_LIST | SHOW_BANNER | SHOW_SOUND
    } else {
        SHOW_LIST
    }
}

/// One `userInfo` string of a `UNNotification`.
unsafe fn info(notification: Id, key: &str) -> Option<String> {
    unsafe {
        let content = msg_id(msg_id(notification, sel("request")), sel("content"));
        let all = msg_id(content, sel("userInfo"));
        string(send!(all, "objectForKey:", text(key) => Id; Id))
    }
}

/// The start of any block, enough to call one the framework passed in.
#[repr(C)]
struct Handler {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: *const c_void,
}

/// Delivers a `UNNotificationResponse`. Whether the application should come forward: for a click
/// on the notification itself, not for an action button or a dismissal.
unsafe fn respond(response: Id) -> bool {
    unsafe {
        let notification = msg_id(response, sel("notification"));
        let action = string(msg_id(response, sel("actionIdentifier"))).unwrap_or_default();
        let open = string(UNNotificationDefaultActionIdentifier).unwrap_or_default();
        let dismiss = string(UNNotificationDismissActionIdentifier).unwrap_or_default();
        let token = info(notification, TOKEN).unwrap_or_default();
        if let Some(event) = event_of(&action, token, &open, &dismiss) {
            deliver(info(notification, SENDER).as_deref(), event);
        }
        action == open
    }
}

/// `userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`
unsafe extern "C" fn did_receive(
    _: Id,
    _: Sel,
    _center: Id,
    response: Id,
    done: *const Handler, // void (^)(void)
) {
    let _pool = Pool::new();
    // SAFETY: the framework passes a live response and a block of the documented type, and
    // keeps both until this returns. The handler is called here, once, so it needs no copy.
    unsafe {
        if respond(response) {
            bring_forward();
        }
        let call: unsafe extern "C" fn(*const Handler) = std::mem::transmute((*done).invoke);
        call(done);
    }
}

/// `userNotificationCenter:willPresentNotification:withCompletionHandler:`, asked only while the
/// application is in front.
unsafe extern "C" fn will_present(
    _: Id,
    _: Sel,
    _center: Id,
    notification: Id,
    done: *const Handler, // void (^)(UNNotificationPresentationOptions)
) {
    let _pool = Pool::new();
    // SAFETY: as in `did_receive`.
    unsafe {
        let front = info(notification, FRONT).is_some();
        let call: unsafe extern "C" fn(*const Handler, usize) = std::mem::transmute((*done).invoke);
        call(done, presentation(front));
    }
}

/// The one delegate object. The center holds it weakly, so it is made once and never freed.
fn delegate() -> Id {
    static DELEGATE: OnceLock<usize> = OnceLock::new();
    *DELEGATE.get_or_init(|| {
        // The address keeps the name unique when two copies of this library share a process.
        let name = format!("RustyGuiNotificationDelegate{:p}", &DELEGATE);
        let Ok(name) = CString::new(name) else {
            return 0;
        };
        // SAFETY: a new class under a name of its own, given its methods before it is
        // registered. The type strings match the functions: object, selector, three objects
        // of which the last is a block.
        unsafe {
            let class = objc_allocateClassPair(cls("NSObject"), name.as_ptr(), 0);
            if class.is_null() {
                return 0;
            }
            for (method, imp) in [
                (
                    "userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:",
                    did_receive as *const c_void,
                ),
                (
                    "userNotificationCenter:willPresentNotification:withCompletionHandler:",
                    will_present as *const c_void,
                ),
            ] {
                class_addMethod(class, sel(method), imp, c"v@:@@@?".as_ptr());
            }
            objc_registerClassPair(class);
            msg_id(class, sel("new")) as usize
        }
    }) as Id
}

/// The center with this process's delegate in place.
fn own_center() -> Result<Id, NotifyError> {
    static INSTALLED: Mutex<bool> = Mutex::new(false);
    let center = center()?;
    if !is_the_app() {
        return Err(NotifyError::Unavailable(
            "only the running application shows notifications, not its helpers".into(),
        ));
    }
    let mut installed = lock(&INSTALLED);
    if !*installed {
        // SAFETY: a live center and an object that is never freed.
        unsafe { msg_void_id(center, sel("setDelegate:"), delegate()) };
        *installed = true;
    }
    Ok(center)
}

// ------------------------------------------------------------------------------------- sending

/// The category that carries `n`'s buttons. Its name says what is in it, so the same buttons
/// share one category, also with a notification that an earlier run left behind.
fn category_name(n: &Notification) -> String {
    let mut name = n.category.clone().unwrap_or_default();
    for action in &n.actions {
        name.push_str(&format!("\u{1f}{}\u{1e}{}", action.id, action.label));
    }
    name
}

type Category = (String, Vec<NotificationAction>);

/// Adds the category if it is new, dropping the oldest at the limit. Whether it was new.
fn remember(categories: &mut Vec<Category>, n: &Notification) -> bool {
    let name = category_name(n);
    if categories.iter().any(|(known, _)| *known == name) {
        return false;
    }
    if categories.len() == MAX_CATEGORIES {
        categories.remove(0);
    }
    categories.push((name, n.actions.clone()));
    true
}

unsafe fn category((name, actions): &Category) -> Id {
    unsafe {
        let actions: Vec<Id> = actions
            .iter()
            .map(|action| {
                // No options: a button works in the background and leaves the app where it is.
                send!(cls("UNNotificationAction"), "actionWithIdentifier:title:options:",
                    text(&format!("{ACTION}{}", action.id)) => Id,
                    text(&argument(&action.label, MAX_LABEL)) => Id,
                    0 => usize; Id)
            })
            .collect();
        send!(cls("UNNotificationCategory"),
            "categoryWithIdentifier:actions:intentIdentifiers:options:",
            text(name) => Id, array(&actions) => Id, array(&[]) => Id, REPORT_DISMISS => usize; Id)
    }
}

fn register_category(center: Id, n: &Notification) {
    static CATEGORIES: Mutex<Vec<Category>> = Mutex::new(Vec::new());
    let mut categories = lock(&CATEGORIES);
    if remember(&mut categories, n) {
        // SAFETY: autoreleased objects of the documented types; the center copies the set,
        // which replaces every category registered before.
        unsafe {
            let all: Vec<Id> = categories.iter().map(|c| category(c)).collect();
            let set = send!(cls("NSSet"), "setWithArray:", array(&all) => Id; Id);
            msg_void_id(center, sel("setNotificationCategories:"), set);
        }
    }
}

/// The request's identifier: the system replaces a notification by a newer one with the same.
fn identifier(n: &Notification) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    match &n.tag {
        Some(tag) => format!("tag:{tag}"),
        None => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            format!("one:{now}:{}", NEXT.fetch_add(1, Ordering::Relaxed))
        }
    }
}

/// An autoreleased `UNNotificationRequest` that is shown at once.
unsafe fn build(n: &Notification, sender: &str) -> Id {
    unsafe {
        let content = msg_id(cls("UNMutableNotificationContent"), sel("new"));
        let content = msg_id(content, sel("autorelease"));
        let set = |name, value: &str| msg_void_id(content, sel(name), text(value));
        set("setTitle:", &argument(&n.title, MAX_TITLE));
        set("setBody:", &argument(&n.body, MAX_BODY));
        set("setCategoryIdentifier:", &category_name(n));
        if let Some(thread) = &n.thread {
            set("setThreadIdentifier:", thread);
        }
        if n.sound {
            let sound = msg_id(cls("UNNotificationSound"), sel("defaultSound"));
            msg_void_id(content, sel("setSound:"), sound);
        }
        let mut pairs = vec![(TOKEN, n.token.as_str()), (SENDER, sender)];
        if n.banner_in_front {
            pairs.push((FRONT, "1"));
        }
        let keys: Vec<Id> = pairs.iter().map(|(k, _)| text(k)).collect();
        let values: Vec<Id> = pairs.iter().map(|(_, v)| text(v)).collect();
        let info = send!(cls("NSDictionary"), "dictionaryWithObjects:forKeys:",
            array(&values) => Id, array(&keys) => Id; Id);
        msg_void_id(content, sel("setUserInfo:"), info);
        send!(cls("UNNotificationRequest"), "requestWithIdentifier:content:trigger:",
            text(&identifier(n)) => Id, content => Id, ptr::null_mut() => Id; Id)
    }
}

/// One notifier. All of them share the process's delegate.
pub(super) struct Center {
    sender: String,
}

impl Center {
    pub(super) fn new(sink: EventSink<NotificationEvent>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let count = NEXT.fetch_add(1, Ordering::Relaxed);
        let sender = format!("{}:{count}", std::process::id());
        lock(&SINKS).push((sender.clone(), sink));
        // Clicks on what an earlier run left behind can arrive from now on. Before the
        // application exists this fails, and the first notification installs the delegate.
        let _pool = Pool::new();
        let _ = own_center();
        Self { sender }
    }
}

impl Drop for Center {
    fn drop(&mut self) {
        lock(&SINKS).retain(|(sender, _)| *sender != self.sender);
    }
}

impl Backend for Center {
    fn show(&self, n: &Notification, _slot: Option<Slot>) -> Result<(), NotifyError> {
        let _pool = Pool::new();
        let center = own_center()?;
        match question(center, ASK_ALERT | ASK_SOUND, false)? {
            Status::NotDetermined => return Err(NotifyError::Unanswered),
            Status::Denied => return Err(NotifyError::Denied),
            _ => {}
        }
        register_category(center, n);
        let error = ask_and_wait(on_added as *const c_void, ANSWER_WAIT, |block| unsafe {
            send!(center, "addNotificationRequest:withCompletionHandler:",
                build(n, &self.sender) => Id, block => *const Block<Option<String>>; ());
        });
        match error {
            Some(None) => Ok(()),
            Some(Some(why)) => Err(NotifyError::Failed(why)),
            None => Err(NotifyError::Failed(
                "the notification center does not answer".into(),
            )),
        }
    }

    fn withdraw(&self, token: &str) -> Result<bool, NotifyError> {
        let _pool = Pool::new();
        let center = own_center()?;
        let shown = ask_and_wait(on_delivered as *const c_void, ANSWER_WAIT, |block| unsafe {
            send!(center, "getDeliveredNotificationsWithCompletionHandler:",
                block => *const Block<Vec<(String, String)>>; ());
        })
        .ok_or_else(|| NotifyError::Failed("the notification center does not answer".into()))?;
        let ids: Vec<&str> = shown
            .iter()
            .filter(|(_, shown)| shown == token)
            .map(|(id, _)| id.as_str())
            .collect();
        if ids.is_empty() {
            return Ok(false);
        }
        // SAFETY: an array of strings, which the center copies.
        unsafe {
            let all: Vec<Id> = ids.iter().map(|id| text(id)).collect();
            msg_void_id(
                center,
                sel("removeDeliveredNotificationsWithIdentifiers:"),
                array(&all),
            );
        }
        for _ in &ids {
            // The system does not report what the application itself removes.
            deliver(
                Some(&self.sender),
                NotificationEvent::Closed {
                    token: token.into(),
                    reason: CloseReason::Programmatic,
                },
            );
        }
        Ok(true)
    }

    fn name(&self) -> &'static str {
        "user-notifications"
    }

    fn tracking(&self) -> Tracking {
        Tracking::System
    }
}

#[cfg(test)]
mod tests;
