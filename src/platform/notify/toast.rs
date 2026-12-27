//! Notifications of Windows 10 and later (`Windows.UI.Notifications`), under the application's
//! own name and icon, with buttons, kept in the notification centre until they are answered.
//!
//! One thread owns the notifier and what is shown. The system calls back on threads of its own.

use super::{
    Backend, CloseReason, DEFAULT_ACTION, Notification, NotificationEvent, NotifyError, Slot,
    Tracking,
};
use crate::platform::events::EventSink;
use crate::platform::identity::app_identity;
use crate::platform::pictures::com::{Com, Guid, Hresult};
use crate::platform::win32::wide;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering, fence};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

type Hstring = *mut c_void;

const HKCU: isize = 0x8000_0001_u32 as i32 as isize;
const REG_SZ: u32 = 1;
/// The most notifications whose clicks are still told apart. The system keeps fewer.
const KEPT: usize = 64;
const PATIENCE: Duration = Duration::from_secs(10);

const UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
/// `IAgileObject`: may be called from every thread.
const AGILE: Guid = Guid(
    0x94ea_2b94,
    0xe9cc,
    0x49e0,
    [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90],
);
const MANAGER: Guid = Guid(
    0x50ac_103f,
    0xd235,
    0x4598,
    [0xbb, 0xef, 0x98, 0xfe, 0x4d, 0x1a, 0x3a, 0xd4],
);
const MANAGER_2: Guid = Guid(
    0x7ab9_3c52,
    0x0e48,
    0x4750,
    [0xba, 0x9d, 0x1a, 0x41, 0x13, 0x98, 0x18, 0x47],
);
const FACTORY: Guid = Guid(
    0x0412_4b20,
    0x82c6,
    0x4229,
    [0xb1, 0x09, 0xfd, 0x9e, 0xd4, 0x66, 0x2b, 0x53],
);
const XML: Guid = Guid(
    0xf7f3_a506,
    0x1e87,
    0x42d6,
    [0xbc, 0xfb, 0xb8, 0xc8, 0x09, 0xfa, 0x54, 0x94],
);
const XML_IO: Guid = Guid(
    0x6cd0_e74e,
    0xee65,
    0x4489,
    [0x9e, 0xbf, 0xca, 0x43, 0xe8, 0x7b, 0xa6, 0x37],
);
const ON_ACTIVATED: Guid = Guid(
    0xab54_de2d,
    0x97d9,
    0x5528,
    [0xb6, 0xad, 0x10, 0x5a, 0xfe, 0x15, 0x65, 0x30],
);
const ON_DISMISSED: Guid = Guid(
    0x61c2_402f,
    0x0ed0,
    0x5a18,
    [0xab, 0x69, 0x59, 0xf4, 0xaa, 0x99, 0xa3, 0x68],
);
const ACTIVATED: Guid = Guid(
    0xe3bf_92f3,
    0xc197,
    0x436f,
    [0x82, 0x65, 0x06, 0x25, 0x82, 0x4f, 0x8d, 0xac],
);
const DISMISSED: Guid = Guid(
    0x3f89_d935,
    0xd9cb,
    0x4538,
    [0xa0, 0xf0, 0xff, 0xe7, 0x65, 0x99, 0x38, 0xf8],
);

#[link(name = "runtimeobject")]
unsafe extern "system" {
    fn RoInitialize(kind: u32) -> Hresult;
    fn RoUninitialize();
    fn RoActivateInstance(class: Hstring, out: *mut *mut c_void) -> Hresult;
    fn RoGetActivationFactory(class: Hstring, iid: *const Guid, out: *mut *mut c_void) -> Hresult;
    fn WindowsCreateString(text: *const u16, len: u32, out: *mut Hstring) -> Hresult;
    fn WindowsDeleteString(text: Hstring) -> Hresult;
    fn WindowsGetStringRawBuffer(text: Hstring, len: *mut u32) -> *const u16;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegSetKeyValueW(
        key: isize,
        sub_key: *const u16,
        value: *const u16,
        kind: u32,
        data: *const c_void,
        len: u32,
    ) -> i32;
}

fn failed(what: &str) -> impl FnOnce(crate::image::ImageError) -> NotifyError + '_ {
    move |_| NotifyError::Failed(format!("Windows refused {what}"))
}

/// A string of the Windows Runtime.
struct Text(Hstring);
impl Text {
    fn new(text: &str) -> Self {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut out = null_mut();
        // SAFETY: the characters and their number. A failure leaves the empty string, null.
        unsafe { WindowsCreateString(text.as_ptr(), text.len() as u32, &raw mut out) };
        Self(out)
    }
}
impl Drop for Text {
    fn drop(&mut self) {
        // SAFETY: the one string this value owns, or null.
        unsafe { WindowsDeleteString(self.0) };
    }
}

/// `object` as the interface `iid`.
fn cast(object: *mut c_void, iid: &Guid) -> Option<Com> {
    type Query = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult;
    if object.is_null() {
        return None;
    }
    // SAFETY: a live interface of the caller, which keeps its own reference: every interface
    // begins with `QueryInterface`.
    unsafe {
        let query = **object.cast::<*const Query>();
        Com::new(|out| query(object, iid, out)).ok()
    }
}
fn factory(class: &str, iid: &Guid) -> Result<Com, NotifyError> {
    let name = Text::new(class);
    // SAFETY: this thread is inside the Windows Runtime; the interface is the class's own.
    unsafe { Com::new(|out| RoGetActivationFactory(name.0, iid, out)) }.map_err(failed(class))
}

/// Optional Windows Runtime observers. Resolve each interface separately so an older
/// system can still report the other observation. No toast, registration or setting writes.
pub(super) fn quiet_state() -> super::QuietState {
    struct Runtime;
    impl Drop for Runtime {
        fn drop(&mut self) {
            // SAFETY: one successful RoInitialize on this thread, including S_FALSE.
            unsafe { RoUninitialize() };
        }
    }
    // SAFETY: initialize the worker in the multithreaded apartment for this query.
    if unsafe { RoInitialize(1) } < 0 {
        return super::QuietState::Unknown;
    }
    let _runtime = Runtime;
    super::windows_observation(notification_mode(), focus_active())
}

type GetDefault = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
type GetBoolean = unsafe extern "system" fn(*mut c_void, *mut u8) -> Hresult;

fn notification_mode() -> Option<i32> {
    // IToastNotificationManagerStatics5 and IToastNotificationManagerForUser3.
    const STATICS: Guid = Guid(
        0xd6f5_f569,
        0xd40d,
        0x407c,
        [0x89, 0x89, 0x88, 0xca, 0xb4, 0x2c, 0xfd, 0x14],
    );
    const USER: Guid = Guid(
        0x3efc_b176,
        0x6cc1,
        0x56dc,
        [0x97, 0x3b, 0x25, 0x1f, 0x7a, 0xac, 0xb1, 0xc5],
    );
    type GetMode = unsafe extern "system" fn(*mut c_void, *mut i32) -> Hresult;
    let statics = factory(
        "Windows.UI.Notifications.ToastNotificationManager",
        &STATICS,
    )
    .ok()?;
    // SAFETY: GetDefault and get_NotificationMode are each first after IInspectable
    // on the queried interfaces. ToastNotificationMode is a signed 32-bit enum.
    unsafe {
        let user = Com::new(|out| statics.method::<GetDefault>(6)(statics.0, out)).ok()?;
        let observer = cast(user.0, &USER)?;
        let mut mode = 0;
        (observer.method::<GetMode>(6)(observer.0, &raw mut mode) >= 0).then_some(mode)
    }
}

fn focus_active() -> Option<bool> {
    // IFocusSessionManagerStatics.
    const STATICS: Guid = Guid(
        0x834d_f764,
        0xcb9a,
        0x5d0a,
        [0xaa, 0x9f, 0x73, 0xdf, 0x4f, 0x24, 0x93, 0x95],
    );
    let statics = factory("Windows.UI.Shell.FocusSessionManager", &STATICS).ok()?;
    // SAFETY: GetDefault and get_IsSupported follow IInspectable. The default
    // IFocusSessionManager starts with get_IsFocusActive. WinRT boolean is one byte.
    unsafe {
        let mut supported = 0;
        if statics.method::<GetBoolean>(7)(statics.0, &raw mut supported) < 0 {
            return None;
        }
        if supported == 0 {
            return Some(false);
        }
        let manager = Com::new(|out| statics.method::<GetDefault>(6)(statics.0, out)).ok()?;
        let mut active = 0;
        (manager.method::<GetBoolean>(6)(manager.0, &raw mut active) >= 0).then_some(active != 0)
    }
}

/// What the system calls when something happens to a notification (`TypedEventHandler`).
#[repr(C)]
struct Handler {
    table: *const Table,
    refs: AtomicU32,
    iid: Guid,
    call: Box<dyn Fn(*mut c_void) + Send + Sync>,
}
#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(*mut Handler, *const Guid, *mut *mut c_void) -> Hresult,
    add_ref: unsafe extern "system" fn(*mut Handler) -> u32,
    release: unsafe extern "system" fn(*mut Handler) -> u32,
    invoke: unsafe extern "system" fn(*mut Handler, *mut c_void, *mut c_void) -> Hresult,
}
static TABLE: Table = Table {
    query,
    add_ref,
    release,
    invoke,
};
// SAFETY of the four: the system passes the object made in `listen`, which lives until its last
// reference is released, and valid places to write to.
unsafe extern "system" fn query(
    this: *mut Handler,
    iid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    const NO_INTERFACE: Hresult = 0x8000_4002_u32 as i32;
    // SAFETY: COM passes a live interface of this type, a valid id and an out pointer.
    unsafe {
        let known = [&UNKNOWN, &AGILE, &(*this).iid].contains(&&*iid);
        *out = if known { this.cast() } else { null_mut() };
        if known {
            add_ref(this);
            0
        } else {
            NO_INTERFACE
        }
    }
}
unsafe extern "system" fn add_ref(this: *mut Handler) -> u32 {
    // SAFETY: COM only calls a live object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn release(this: *mut Handler) -> u32 {
    // SAFETY: COM gives back a reference it held; the last one frees the box that `into_raw` made.
    unsafe {
        let left = (*this).refs.fetch_sub(1, Ordering::Release) - 1;
        if left == 0 {
            fence(Ordering::Acquire);
            drop(Box::from_raw(this));
        }
        left
    }
}
unsafe extern "system" fn invoke(
    this: *mut Handler,
    _sender: *mut c_void,
    args: *mut c_void,
) -> Hresult {
    // SAFETY: COM only calls a live object, with the arguments of the event it listens to.
    unsafe { ((*this).call)(args) };
    0
}

/// Calls `call` with the arguments of the event that the function at `slot` of `toast` adds a
/// listener to.
fn listen(
    toast: &Com,
    slot: usize,
    iid: Guid,
    call: impl Fn(*mut c_void) + Send + Sync + 'static,
) -> Result<(), NotifyError> {
    type Add = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> Hresult;
    let handler = Com(Box::into_raw(Box::new(Handler {
        table: &TABLE,
        refs: AtomicU32::new(1),
        iid,
        call: Box::new(call),
    }))
    .cast());
    let mut token = 0;
    // SAFETY: `slot` is one of the `add_…` functions of `IToastNotification`, which takes a
    // reference of its own; this one is released on return.
    let answer = unsafe { toast.method::<Add>(slot)(toast.0, handler.0, &raw mut token) };
    if answer < 0 {
        return Err(NotifyError::Failed("Windows reports no clicks".into()));
    }
    Ok(())
}
/// The argument of the button that was clicked, or the one of the body.
fn clicked(args: *mut c_void) -> String {
    type Get = unsafe extern "system" fn(*mut c_void, *mut Hstring) -> Hresult;
    let Some(args) = cast(args, &ACTIVATED) else {
        return DEFAULT_ACTION.into();
    };
    let mut text = Text(null_mut());
    let mut len = 0;
    // SAFETY: `get_Arguments` gives a string this side owns; its buffer lives as long.
    let action = unsafe {
        args.method::<Get>(6)(args.0, &raw mut text.0);
        let start = WindowsGetStringRawBuffer(text.0, &raw mut len);
        if start.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(start, len as usize))
        }
    };
    if action.is_empty() {
        DEFAULT_ACTION.into()
    } else {
        action
    }
}
/// Whether the person closed it. The other ways are the app's own doing and the end of the
/// banner, after which the notification waits in the notification centre.
fn by_hand(args: *mut c_void) -> bool {
    type Get = unsafe extern "system" fn(*mut c_void, *mut i32) -> Hresult;
    let mut reason = -1;
    if let Some(args) = cast(args, &DISMISSED) {
        // SAFETY: `get_Reason` writes one number.
        unsafe { args.method::<Get>(6)(args.0, &raw mut reason) };
    }
    reason == 0
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML has no way to write these, and one of them would lose the whole notification.
            c if c.is_control() && !matches!(c, '\n' | '\t') => out.push(' '),
            '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}
fn content(n: &Notification) -> String {
    let mut xml =
        format!("<toast launch=\"{DEFAULT_ACTION}\"><visual><binding template=\"ToastGeneric\">");
    for text in [&n.title, &n.body] {
        if !text.is_empty() {
            let _ = write!(xml, "<text>{}</text>", escape(text));
        }
    }
    xml.push_str("</binding></visual>");
    if !n.sound {
        xml.push_str("<audio silent=\"true\"/>");
    }
    if !n.actions.is_empty() {
        xml.push_str("<actions>");
        // The system takes five and refuses the whole notification for more.
        for action in n.actions.iter().take(5) {
            let _ = write!(
                xml,
                "<action content=\"{}\" arguments=\"{}\"/>",
                escape(&action.label),
                escape(&action.id)
            );
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    xml
}

/// Tells the system the name and picture for notifications of `id`. Without them it shows the id.
fn register(id: &str, name: &str, icon: Option<Vec<u8>>) {
    let key = wide(&format!(r"Software\Classes\AppUserModelId\{id}"));
    let set = |value: &str, data: &str| {
        let (value, data) = (wide(value), wide(data));
        // SAFETY: terminated strings; the length counts the bytes with the terminator. The key
        // is made when it is missing.
        unsafe {
            RegSetKeyValueW(
                HKCU,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            );
        }
    };
    set("DisplayName", name);
    let file = std::env::temp_dir().join(format!("{id}-notification.png"));
    if icon.is_some_and(|png| std::fs::write(&file, png).is_ok()) {
        set("IconUri", &file.to_string_lossy());
    }
}

/// Takes away what an earlier run left in the notification centre: nobody hears a click on it.
fn clear(statics: &Com, id: &Text) {
    type Get = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
    type Clear = unsafe extern "system" fn(*mut c_void, Hstring) -> Hresult;
    let Some(statics) = cast(statics.0, &MANAGER_2) else {
        return;
    };
    // SAFETY: `get_History`, then `ClearWithId` of what it gave.
    unsafe {
        if let Ok(history) = Com::new(|out| statics.method::<Get>(6)(statics.0, out)) {
            history.method::<Clear>(12)(history.0, id.0);
        }
    }
}

enum Job {
    Show(Box<Notification>, Sender<Result<(), NotifyError>>),
    Withdraw(String, Sender<bool>),
    /// Answered or closed by the person.
    Over(u64),
    Stop,
}
struct Shown {
    number: u64,
    token: String,
    tag: Option<String>,
    toast: Com,
}
struct Desk {
    manager: Com,
    toasts: Com,
    shown: VecDeque<Shown>,
    next: u64,
    sink: EventSink<NotificationEvent>,
    jobs: Sender<Job>,
}
impl Desk {
    fn open(
        id: &str,
        sink: EventSink<NotificationEvent>,
        jobs: Sender<Job>,
    ) -> Result<Self, NotifyError> {
        type WithId = unsafe extern "system" fn(*mut c_void, Hstring, *mut *mut c_void) -> Hresult;
        // SAFETY: once on this thread, which ends with the notifier.
        unsafe { RoInitialize(1) };
        let statics = factory(
            "Windows.UI.Notifications.ToastNotificationManager",
            &MANAGER,
        )?;
        let toasts = factory("Windows.UI.Notifications.ToastNotification", &FACTORY)?;
        let id = Text::new(id);
        // SAFETY: `CreateToastNotifierWithId`.
        let manager = unsafe { Com::new(|out| statics.method::<WithId>(7)(statics.0, id.0, out)) }
            .map_err(failed("notifications"))?;
        clear(&statics, &id);
        Ok(Self {
            manager,
            toasts,
            shown: VecDeque::new(),
            next: 0,
            sink,
            jobs,
        })
    }
    fn toast(&self, n: &Notification) -> Result<Com, NotifyError> {
        type Load = unsafe extern "system" fn(*mut c_void, Hstring) -> Hresult;
        type Create =
            unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> Hresult;
        let class = Text::new("Windows.Data.Xml.Dom.XmlDocument");
        // SAFETY: a new document of the class.
        let page = unsafe { Com::new(|out| RoActivateInstance(class.0, out)) }
            .map_err(failed("a document"))?;
        let refused = || NotifyError::Failed("Windows refused the notification".into());
        let io = cast(page.0, &XML_IO).ok_or_else(refused)?;
        let page = cast(page.0, &XML).ok_or_else(refused)?;
        let xml = Text::new(&content(n));
        // SAFETY: `LoadXml`, then `CreateToastNotification` with that document.
        unsafe {
            if io.method::<Load>(6)(io.0, xml.0) < 0 {
                return Err(refused());
            }
            Com::new(|out| self.toasts.method::<Create>(6)(self.toasts.0, page.0, out))
                .map_err(failed("the notification"))
        }
    }
    fn show(&mut self, n: &Notification) -> Result<(), NotifyError> {
        type Setting = unsafe extern "system" fn(*mut c_void, *mut i32) -> Hresult;
        type Show = unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult;
        let mut setting = 0;
        // SAFETY: `get_Setting` writes one number.
        let known = unsafe { self.manager.method::<Setting>(8)(self.manager.0, &raw mut setting) };
        if known >= 0 && setting != 0 {
            return Err(NotifyError::Denied);
        }
        let toast = self.toast(n)?;
        self.next += 1;
        let number = self.next;
        let (token, sink, jobs) = (n.token.clone(), self.sink.clone(), self.jobs.clone());
        listen(&toast, 11, ON_ACTIVATED, move |args| {
            sink(NotificationEvent::Activated {
                token: token.clone(),
                action: clicked(args),
            });
            let _ = jobs.send(Job::Over(number));
        })?;
        let (token, sink, jobs) = (n.token.clone(), self.sink.clone(), self.jobs.clone());
        listen(&toast, 9, ON_DISMISSED, move |args| {
            if by_hand(args) {
                sink(NotificationEvent::Closed {
                    token: token.clone(),
                    reason: CloseReason::Dismissed,
                });
                let _ = jobs.send(Job::Over(number));
            }
        })?;
        if n.tag.is_some() {
            self.take(|old| old.tag == n.tag);
        }
        // SAFETY: `Show` with a notification of this notifier's thread.
        if unsafe { self.manager.method::<Show>(6)(self.manager.0, toast.0) } < 0 {
            return Err(NotifyError::Failed(
                "Windows refused the notification".into(),
            ));
        }
        self.shown.push_back(Shown {
            number,
            token: n.token.clone(),
            tag: n.tag.clone(),
            toast,
        });
        if self.shown.len() > KEPT {
            self.shown.pop_front();
        }
        Ok(())
    }
    /// Takes away the notifications that `which` names; how many there were.
    fn take(&mut self, which: impl Fn(&Shown) -> bool) -> usize {
        type Hide = unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult;
        let before = self.shown.len();
        let manager = &self.manager;
        self.shown.retain(|old| {
            let out = which(old);
            if out {
                // SAFETY: `Hide` with a notification this notifier showed.
                unsafe { manager.method::<Hide>(7)(manager.0, old.toast.0) };
            }
            !out
        });
        before - self.shown.len()
    }
    fn withdraw(&mut self, token: &str) -> bool {
        let count = self.take(|old| old.token == token);
        for _ in 0..count {
            (self.sink)(NotificationEvent::Closed {
                token: token.into(),
                reason: CloseReason::Programmatic,
            });
        }
        count > 0
    }
}

struct Toasts {
    jobs: Sender<Job>,
}

pub(super) fn create(
    app_name: &str,
    sink: EventSink<NotificationEvent>,
) -> Result<Box<dyn Backend>, NotifyError> {
    let id: String = app_name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '.' })
        .take(100)
        .collect();
    let icons = &app_identity().icons;
    let icon = icons.iter().max_by_key(|icon| icon.width);
    let icon = icon.map(|icon| crate::png::encode_rgba(icon.width, icon.height, &icon.data));
    register(&id, app_name, icon);
    let (jobs, todo) = channel();
    let (opened, answer) = channel();
    let own = jobs.clone();
    std::thread::Builder::new()
        .name("rusty-gui-notify".into())
        .spawn(move || {
            let mut desk = match Desk::open(&id, sink, own) {
                Ok(desk) => {
                    let _ = opened.send(Ok(()));
                    desk
                }
                Err(why) => {
                    let _ = opened.send(Err(why));
                    return;
                }
            };
            for job in todo {
                match job {
                    Job::Show(n, reply) => drop(reply.send(desk.show(&n))),
                    Job::Withdraw(token, reply) => drop(reply.send(desk.withdraw(&token))),
                    // One that was closed on the screen stays in the list otherwise.
                    Job::Over(number) => {
                        desk.take(|old| old.number == number);
                    }
                    Job::Stop => break,
                }
            }
        })
        .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    let silent = || NotifyError::Unavailable("Windows does not answer".into());
    answer.recv_timeout(PATIENCE).map_err(|_| silent())??;
    Ok(Box::new(Toasts { jobs }))
}

impl Backend for Toasts {
    fn show(&self, n: &Notification, _slot: Option<Slot>) -> Result<(), NotifyError> {
        let (reply, answer) = channel();
        let _ = self.jobs.send(Job::Show(Box::new(n.clone()), reply));
        answer
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|_| Err(NotifyError::Failed("Windows does not answer".into())))
    }
    fn withdraw(&self, token: &str) -> Result<bool, NotifyError> {
        let (reply, answer) = channel();
        let _ = self.jobs.send(Job::Withdraw(token.into(), reply));
        answer
            .recv_timeout(PATIENCE)
            .map_err(|_| NotifyError::Failed("Windows does not answer".into()))
    }
    fn name(&self) -> &'static str {
        "windows-toast"
    }
    fn tracking(&self) -> Tracking {
        Tracking::System
    }
}
impl Drop for Toasts {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_text_makes_a_notification_the_system_takes() {
        let n = Notification::new("Approve <rm> & \"go\"\u{7}", "")
            .with_sound(false)
            .with_action("read", "Mark read");
        assert_eq!(
            content(&n),
            "<toast launch=\"default\"><visual><binding template=\"ToastGeneric\">\
             <text>Approve &lt;rm&gt; &amp; &quot;go&quot; </text></binding></visual>\
             <audio silent=\"true\"/><actions><action content=\"Mark read\" arguments=\"read\"/>\
             </actions></toast>"
        );
    }
}
