//! Desktop notifications with click-to-activate events.
//!
//! [`Notifier::notify`] shows a notification; when the person clicks it (or one of its
//! action buttons) or it closes, a [`NotificationEvent`] carrying the notification's
//! caller-chosen *token* arrives on the [`EventSink`], ready to be
//! turned into [`Event::User`](crate::Event::User) with
//! [`window_sink`](super::events::window_sink).
//!
//! | Platform | Backend | Click events |
//! |---|---|---|
//! | Linux, BSD | `org.freedesktop.Notifications` `Notify` + `ActionInvoked` / `NotificationClosed` over one shared D-Bus connection | yes, including action buttons |
//! | macOS app bundle | `UNUserNotificationCenter`, under the app's own name and icon | yes, including action buttons and dismissal |
//! | macOS bare binary | `osascript` `display notification` (no sound, icon or action buttons) | no |
//! | Windows | `Windows.UI.Notifications`, under the app's name and the icon of [`set_app_identity`](super::set_app_identity) | yes, including action buttons and dismissal, while the app runs |
//! | Windows without that service | `Shell_NotifyIcon` balloon | body click |
//!
//! # Bounded tracking, no thread per notification
//!
//! Waiting for a click on every notification would park a thread (or grow a table) per
//! notification. Instead, at most [`DEFAULT_MAX_IN_FLIGHT`] notifications are *tracked* at a
//! time (see [`Notifier::with_max_in_flight`]); one reader thread per notifier serves all of
//! them, and any beyond the cap are still shown but deliver no events
//! ([`Delivery::Untracked`]). A slot frees when a notification is activated, closed, or
//! after a safety expiry of ten minutes. In a macOS app bundle and on Windows the system keeps the
//! token with the notification, so nothing is tracked here, the cap does not apply and every
//! notification reports back however long it waits in the notification center.
//!
//! [`Notifier::notify`] blocks briefly (a D-Bus round trip or spawning a process): call it
//! off the UI thread.
//!
//! # Permission in a macOS app bundle
//!
//! The first [`Notifier::notify`] asks the person once and waits up to a minute for the
//! answer. Creating a notifier asks nothing. To ask at a better moment, or to show the state in
//! settings, use [`Permission::Notifications`](super::permissions::Permission::Notifications)
//! with [`permissions::request`](super::permissions::request),
//! [`status`](super::permissions::status) and
//! [`open_settings`](super::permissions::open_settings). A refusal is final here:
//! [`NotifyError::Denied`], and nothing is shown another way. The system asks only for a signed
//! app, and only the running app can show notifications: a daemon or another helper started
//! from the same bundle gets [`NotifyError::Unavailable`].
//!
//! While the app is in front, macOS leaves a notification to Notification Center unless it was
//! built [`with_banner_in_front`](Notification::with_banner_in_front). A click on the body
//! brings the app forward; an action button does not.

use super::events::{EventSink, ServiceEvent, json_parse, json_string};
use super::tray::TrayIcon;
use crate::ipc::json::JsonValue;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(unix)]
mod fdo;
#[cfg(target_os = "macos")]
pub(super) mod macos;
#[cfg(windows)]
mod toast;
#[cfg(windows)]
mod windows;

/// A momentary observation for optional incoming sounds. Independent of permission to notify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuietState {
    /// The desktop is suppressing interruptions.
    Active,
    /// The supported desktop reports normal delivery.
    Inactive,
    /// No supported observer, or an inconclusive reply.
    Unknown,
}

/// Sample the desktop's quiet state on a worker thread. Blocks briefly, without asking for
/// permission, changing settings or starting a polling loop. Apply user mute separately.
#[must_use]
pub fn quiet_state() -> QuietState {
    #[cfg(target_os = "linux")]
    if let Ok(conn) = super::dbus::Connection::session() {
        return quiet_state_on_bus(&conn);
    }
    #[cfg(windows)]
    {
        toast::quiet_state()
    }
    #[cfg(not(windows))]
    {
        QuietState::Unknown
    }
}

#[cfg(any(windows, test))]
fn windows_observation(mode: Option<i32>, focus: Option<bool>) -> QuietState {
    match (mode, focus) {
        (Some(1 | 2), _) | (_, Some(true)) => QuietState::Active,
        (Some(0), Some(false)) => QuietState::Inactive,
        _ => QuietState::Unknown,
    }
}

/// Query a connected notification service's optional inhibition property on a worker.
/// Reuse a connection for repeated observations. A missing service is never started.
#[cfg(unix)]
#[must_use]
pub fn quiet_state_on_bus(conn: &super::dbus::Connection) -> QuietState {
    fdo::quiet_state(conn)
}

/// How many notifications are tracked for click events at once, by default.
pub const DEFAULT_MAX_IN_FLIGHT: usize = 8;

/// The action key reported when the notification body itself is clicked.
pub const DEFAULT_ACTION: &str = "default";

/// Why a notification could not be shown.
#[derive(Debug)]
pub enum NotifyError {
    /// Nothing to show: title and body are both empty.
    Empty,
    /// No notification service is available (no D-Bus server, unsupported platform).
    Unavailable(String),
    /// The person turned this app's notifications off. Only the system settings change that.
    Denied,
    /// The person has not answered the question whether this app may notify.
    Unanswered,
    /// The service refused or failed.
    Failed(String),
}

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("notification has no title or body"),
            Self::Unavailable(why) => write!(f, "no notification service: {why}"),
            Self::Denied => f.write_str("notifications are turned off for this app"),
            Self::Unanswered => f.write_str("notifications are not allowed yet"),
            Self::Failed(why) => write!(f, "notification failed: {why}"),
        }
    }
}

impl std::error::Error for NotifyError {}

/// Importance hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Urgency {
    /// Can be ignored.
    Low,
    /// The default.
    #[default]
    Normal,
    /// Stays until dismissed on most servers.
    Critical,
}

/// An action button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    /// Identifier reported in [`NotificationEvent::Activated`].
    pub id: String,
    /// Button label.
    pub label: String,
}

/// A notification to show.
#[derive(Debug, Clone)]
pub struct Notification {
    /// Heading.
    pub title: String,
    /// Plain text body; markup characters are escaped for servers that render markup.
    pub body: String,
    /// Caller identifier echoed in events (for example a chat id).
    pub token: String,
    /// Extra action buttons (the body click is always the `"default"` action).
    pub actions: Vec<NotificationAction>,
    /// Icon-theme name or file path (freedesktop).
    pub icon: Option<String>,
    /// Icon pixels (Windows balloon).
    pub image: Option<TrayIcon>,
    /// freedesktop category such as `im.received`.
    pub category: Option<String>,
    /// freedesktop `desktop-entry` hint: the application's `.desktop` file name.
    pub desktop_entry: Option<String>,
    /// Importance.
    pub urgency: Urgency,
    /// How long to stay; `None` is the server default.
    pub timeout: Option<Duration>,
    /// Play the default sound.
    pub sound: bool,
    /// Conversation or topic. macOS stacks the notifications of one thread.
    pub thread: Option<String>,
    /// A newer notification with the same tag takes the place of this one (freedesktop, macOS
    /// app bundle, Windows). A Windows balloon always replaces the last.
    pub tag: Option<String>,
    /// Show a banner also while the application is in front (macOS app bundle). Other desktops
    /// always show one.
    pub banner_in_front: bool,
}

impl Notification {
    /// A notification with a title and body, the default sound and no token.
    pub fn new(title: &str, body: &str) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            token: String::new(),
            actions: Vec::new(),
            icon: None,
            image: None,
            category: None,
            desktop_entry: None,
            urgency: Urgency::Normal,
            timeout: None,
            sound: true,
            thread: None,
            tag: None,
            banner_in_front: false,
        }
    }
    /// Sets the token echoed in events.
    #[must_use]
    pub fn with_token(mut self, token: &str) -> Self {
        self.token = token.into();
        self
    }
    /// Adds an action button.
    #[must_use]
    pub fn with_action(mut self, id: &str, label: &str) -> Self {
        self.actions.push(NotificationAction {
            id: id.into(),
            label: label.into(),
        });
        self
    }
    /// Sets the icon name or path.
    #[must_use]
    pub fn with_icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.into());
        self
    }
    /// Sets the icon pixels.
    #[must_use]
    pub fn with_image(mut self, image: TrayIcon) -> Self {
        self.image = Some(image);
        self
    }
    /// Sets the freedesktop category.
    #[must_use]
    pub fn with_category(mut self, category: &str) -> Self {
        self.category = Some(category.into());
        self
    }
    /// Sets the freedesktop desktop-entry hint.
    #[must_use]
    pub fn with_desktop_entry(mut self, entry: &str) -> Self {
        self.desktop_entry = Some(entry.into());
        self
    }
    /// Sets the urgency.
    #[must_use]
    pub fn with_urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }
    /// Sets the display time.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    /// Turns the sound on or off.
    #[must_use]
    pub fn with_sound(mut self, sound: bool) -> Self {
        self.sound = sound;
        self
    }
    /// Sets the conversation or topic to group by.
    #[must_use]
    pub fn with_thread(mut self, thread: &str) -> Self {
        self.thread = Some(thread.into());
        self
    }
    /// Sets the tag by which a newer notification replaces this one.
    #[must_use]
    pub fn with_tag(mut self, tag: &str) -> Self {
        self.tag = Some(tag.into());
        self
    }
    /// Asks for a banner also while the application is in front.
    #[must_use]
    pub fn with_banner_in_front(mut self, banner: bool) -> Self {
        self.banner_in_front = banner;
        self
    }
}

/// Why a notification closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// It timed out.
    Expired,
    /// The person dismissed it.
    Dismissed,
    /// The application (or the system) closed it.
    Programmatic,
    /// The server did not say.
    Unknown,
}

impl CloseReason {
    fn name(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::Dismissed => "dismissed",
            Self::Programmatic => "programmatic",
            Self::Unknown => "unknown",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "expired" => Self::Expired,
            "dismissed" => Self::Dismissed,
            "programmatic" => Self::Programmatic,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }
    #[cfg(unix)]
    pub(crate) fn from_fdo(code: u32) -> Self {
        match code {
            1 => Self::Expired,
            2 => Self::Dismissed,
            3 => Self::Programmatic,
            _ => Self::Unknown,
        }
    }
}

/// What happened to a tracked notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationEvent {
    /// The body (`action == "default"`) or an action button was clicked.
    Activated {
        /// The notification's token.
        token: String,
        /// `"default"` or the action id.
        action: String,
    },
    /// It went away without being activated.
    Closed {
        /// The notification's token.
        token: String,
        /// Why.
        reason: CloseReason,
    },
}

impl ServiceEvent for NotificationEvent {
    const TAG: u64 = 0x5247_0002;

    fn encode(&self) -> String {
        let s = |v: &str| JsonValue::String(v.to_string());
        json_string(&JsonValue::Object(match self {
            Self::Activated { token, action } => vec![
                ("kind".into(), s("activated")),
                ("token".into(), s(token)),
                ("action".into(), s(action)),
            ],
            Self::Closed { token, reason } => vec![
                ("kind".into(), s("closed")),
                ("token".into(), s(token)),
                ("reason".into(), s(reason.name())),
            ],
        }))
    }

    fn decode(data: &str) -> Option<Self> {
        let v = json_parse(data)?;
        let token = v.get("token")?.as_str()?.to_string();
        match v.get("kind")?.as_str()? {
            "activated" => Some(Self::Activated {
                token,
                action: v.get("action")?.as_str()?.to_string(),
            }),
            "closed" => Some(Self::Closed {
                token,
                reason: CloseReason::parse(v.get("reason")?.as_str()?)?,
            }),
            _ => None,
        }
    }
}

/// Escapes `&`, `<` and `>` so a body reads as text on servers that render markup.
pub fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Whether a notification is being tracked for events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Events will be delivered.
    Tracked,
    /// Shown, but over the in-flight cap (or the backend cannot track): no events.
    Untracked,
}

/// Counts tracked notifications against a cap.
#[derive(Clone)]
pub(crate) struct Limiter {
    used: Arc<AtomicUsize>,
    max: usize,
}

/// A reserved tracking slot, released on drop.
pub(crate) struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Limiter {
    fn new(max: usize) -> Self {
        Self {
            used: Arc::new(AtomicUsize::new(0)),
            max,
        }
    }

    pub(crate) fn try_acquire(&self) -> Option<Slot> {
        let mut cur = self.used.load(Ordering::SeqCst);
        loop {
            if cur >= self.max {
                return None;
            }
            match self
                .used
                .compare_exchange(cur, cur + 1, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return Some(Slot(self.used.clone())),
                Err(now) => cur = now,
            }
        }
    }
}

/// A short-lived desktop activation token supplied along with a notification action.
/// Pass it directly to a compatible window backend. Do not log or persist it.
pub struct ActivationContext(String);

impl ActivationContext {
    /// Opaque startup or activation token.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.0
    }
}

pub(crate) trait Backend: Send + Sync {
    fn take_activation_context(&self, _route: &str) -> Option<ActivationContext> {
        None
    }
    /// Shows `n`; keeps `slot` (when given) until the notification is activated or closed.
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError>;
    /// Forgets tracked notifications that are too old to be reported on.
    fn expire(&self) {}
    /// Short name for diagnostics.
    fn name(&self) -> &'static str;
    /// Takes away what is still shown with `token`; whether there was anything.
    fn withdraw(&self, _token: &str) -> Result<bool, NotifyError> {
        Ok(false)
    }
    /// How this backend knows which notification an event belongs to.
    fn tracking(&self) -> Tracking {
        Tracking::Slots
    }
}

/// How events find their way back to a notification.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tracking {
    /// Never.
    #[cfg(target_os = "macos")]
    None,
    /// Through a table here, bounded by slots.
    Slots,
    /// The system hands the token back.
    #[cfg(any(target_os = "macos", windows))]
    System,
}

/// Shows notifications and reports clicks.
pub struct Notifier {
    backend: Box<dyn Backend>,
    limiter: Limiter,
}

impl Notifier {
    fn with_backend(backend: Box<dyn Backend>) -> Self {
        Self {
            backend,
            limiter: Limiter::new(DEFAULT_MAX_IN_FLIGHT),
        }
    }

    /// Connects to the platform's notification service.
    ///
    /// # Errors
    /// [`NotifyError::Unavailable`] when there is none.
    pub fn new(app_name: &str, sink: EventSink<NotificationEvent>) -> Result<Self, NotifyError> {
        #[cfg(target_os = "macos")]
        {
            macos::create(app_name, sink).map(Self::with_backend)
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let conn = super::dbus::Connection::session()
                .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
            fdo::create(app_name, sink, conn).map(Self::with_backend)
        }
        #[cfg(windows)]
        {
            toast::create(app_name, sink.clone())
                .or_else(|_| windows::create(app_name, sink))
                .map(Self::with_backend)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (app_name, sink);
            Err(NotifyError::Unavailable("unsupported platform".into()))
        }
    }

    /// A freedesktop notifier on an explicit D-Bus connection (tests, custom buses).
    ///
    /// # Errors
    /// [`NotifyError::Unavailable`] when match rules cannot be installed.
    #[cfg(unix)]
    pub fn on_bus(
        app_name: &str,
        sink: EventSink<NotificationEvent>,
        conn: super::dbus::Connection,
    ) -> Result<Self, NotifyError> {
        fdo::create(app_name, sink, conn).map(Self::with_backend)
    }

    /// A notifier whose "desktop" is in memory, with a handle to inspect and drive it.
    pub fn fake(_app_name: &str, sink: EventSink<NotificationEvent>) -> (Self, FakeNotifications) {
        let inner = Arc::new(FakeInner {
            shown: Mutex::new(Vec::new()),
            withdrawn: Mutex::new(Vec::new()),
            live: Mutex::new(HashMap::new()),
            sink,
        });
        (
            Self::with_backend(Box::new(FakeBackend(inner.clone()))),
            FakeNotifications(inner),
        )
    }

    /// Sets how many notifications may be tracked at once (default
    /// [`DEFAULT_MAX_IN_FLIGHT`]). Call before notifying.
    #[must_use]
    pub fn with_max_in_flight(mut self, max: usize) -> Self {
        self.limiter = Limiter::new(max);
        self
    }

    /// How many notifications are currently tracked.
    pub fn in_flight(&self) -> usize {
        self.limiter.used.load(Ordering::SeqCst)
    }

    /// Which backend is in use (`"freedesktop"`, `"user-notifications"` in a macOS app bundle,
    /// `"osascript"`, `"windows-toast"`, `"windows-balloon"`, `"fake"`).
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }

    /// Shows `n`. Blocks briefly, and up to a minute while the person is asked for permission
    /// ([module docs](self)); call off the UI thread.
    ///
    /// # Errors
    /// [`NotifyError`] when it is empty or the service fails; a failed notification does
    /// not keep its tracking slot.
    pub fn notify(&self, n: &Notification) -> Result<Delivery, NotifyError> {
        if n.title.is_empty() && n.body.is_empty() {
            return Err(NotifyError::Empty);
        }
        let tracking = self.backend.tracking();
        let slot = if tracking == Tracking::Slots {
            self.backend.expire();
            self.limiter.try_acquire()
        } else {
            None
        };
        let delivery = match tracking {
            #[cfg(any(target_os = "macos", windows))]
            Tracking::System => Delivery::Tracked,
            _ if slot.is_some() => Delivery::Tracked,
            _ => Delivery::Untracked,
        };
        self.backend.show(n, slot)?;
        Ok(delivery)
    }

    /// Consume the activation context immediately after receiving an activated event.
    /// Supply its route token, unique per pending notification. Returns None for unsupported
    /// desktops, expired context or repeated calls. Does not raise a window by itself.
    #[must_use]
    pub fn take_activation_context(&self, route: &str) -> Option<ActivationContext> {
        self.backend.take_activation_context(route)
    }

    /// Takes the notifications with `token` off the screen and out of the notification list, for
    /// example once the person has read the message in the app. Each reports
    /// [`CloseReason::Programmatic`]. Returns whether any was still there; always `false` for
    /// a Windows balloon and a bare macOS binary, which cannot take one back. Blocks briefly;
    /// call off the UI thread.
    ///
    /// # Errors
    /// [`NotifyError`] when the service fails.
    pub fn withdraw(&self, token: &str) -> Result<bool, NotifyError> {
        if token.is_empty() {
            return Ok(false);
        }
        self.backend.withdraw(token)
    }
}

/// Allows this app to notify without asking the person, on macOS in an app bundle: its
/// notifications then arrive in Notification Center only, without banner or sound, and the
/// person keeps or refuses them there. Does nothing once they have decided. Returns the
/// resulting status, [`Status::NotApplicable`](super::permissions::Status::NotApplicable)
/// elsewhere. Blocks briefly; call off the UI thread.
pub fn allow_quietly() -> super::permissions::Status {
    #[cfg(target_os = "macos")]
    {
        macos::allow_quietly()
    }
    #[cfg(not(target_os = "macos"))]
    {
        super::permissions::Status::NotApplicable
    }
}

// ----------------------------------------------------------------------------- fake

/// A notification a fake desktop was asked to show.
#[derive(Debug, Clone)]
pub struct Shown {
    /// What was shown.
    pub notification: Notification,
    /// Whether it holds a tracking slot.
    pub tracked: bool,
}

struct FakeInner {
    shown: Mutex<Vec<Shown>>,
    withdrawn: Mutex<Vec<String>>,
    live: Mutex<HashMap<String, Slot>>,
    sink: EventSink<NotificationEvent>,
}

struct FakeBackend(Arc<FakeInner>);

impl Backend for FakeBackend {
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError> {
        let tracked = slot.is_some();
        let mut shown = self.0.shown.lock().unwrap_or_else(|p| p.into_inner());
        let mut live = self.0.live.lock().unwrap_or_else(|p| p.into_inner());
        if n.tag.is_some() {
            for old in shown.iter().filter(|old| old.notification.tag == n.tag) {
                live.remove(&old.notification.token);
            }
        }
        if let Some(slot) = slot {
            live.insert(n.token.clone(), slot);
        }
        shown.push(Shown {
            notification: n.clone(),
            tracked,
        });
        Ok(())
    }
    fn withdraw(&self, token: &str) -> Result<bool, NotifyError> {
        let there = FakeNotifications(self.0.clone()).close(token, CloseReason::Programmatic);
        if there {
            self.0
                .withdrawn
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(token.into());
        }
        Ok(there)
    }
    fn name(&self) -> &'static str {
        "fake"
    }
}

/// Inspects and drives a [`Notifier::fake`].
#[derive(Clone)]
pub struct FakeNotifications(Arc<FakeInner>);

impl FakeNotifications {
    /// Everything shown so far, oldest first.
    pub fn shown(&self) -> Vec<Shown> {
        self.0
            .shown
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Tokens of the tracked notifications the application took back, oldest first.
    pub fn withdrawn(&self) -> Vec<String> {
        self.0
            .withdrawn
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Simulates a click on the tracked notification with `token` (`action` is
    /// `"default"` for the body). `false` when it is not tracked (unknown, untracked, or
    /// already gone).
    pub fn activate(&self, token: &str, action: &str) -> bool {
        let slot = self
            .0
            .live
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(token);
        if slot.is_none() {
            return false;
        }
        (self.0.sink)(NotificationEvent::Activated {
            token: token.into(),
            action: action.into(),
        });
        true
    }

    /// Simulates the notification closing.
    pub fn close(&self, token: &str, reason: CloseReason) -> bool {
        let slot = self
            .0
            .live
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(token);
        if slot.is_none() {
            return false;
        }
        (self.0.sink)(NotificationEvent::Closed {
            token: token.into(),
            reason,
        });
        true
    }
}

#[cfg(test)]
mod quiet_tests {
    use super::{QuietState::*, windows_observation};

    #[test]
    fn either_suppression_signal_wins_but_failed_queries_do_not_mean_off() {
        for (mode, focus, want) in [
            (None, None, Unknown),
            (None, Some(false), Unknown),
            (Some(0), None, Unknown),
            (Some(0), Some(false), Inactive),
            (Some(0), Some(true), Active),
            (Some(1), Some(false), Active),
            (Some(2), None, Active),
            (None, Some(true), Active),
            (Some(42), Some(false), Unknown),
        ] {
            assert_eq!(windows_observation(mode, focus), want);
        }
    }
}
