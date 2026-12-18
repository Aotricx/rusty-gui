//! Desktop notifications with click-to-activate events.
//!
//! [`Notifier::notify`] shows a notification; when the person clicks it (or one of its
//! action buttons) or it closes, a [`NotificationEvent`] carrying the notification's
//! caller-chosen *token* arrives on the [`EventSink`](super::events::EventSink), ready to be
//! turned into [`Event::User`](crate::Event::User) with
//! [`window_sink`](super::events::window_sink).
//!
//! | Platform | Backend | Click events |
//! |---|---|---|
//! | Linux, BSD | `org.freedesktop.Notifications` `Notify` + `ActionInvoked` / `NotificationClosed` over one shared D-Bus connection | yes, including action buttons |
//! | macOS, app bundle | `UNUserNotificationCenter` | body click (no custom action buttons yet) |
//! | macOS, bare binary | `osascript` `display notification` (the OS refuses `UNUserNotificationCenter` without a bundle identifier) | no |
//! | Windows | `Shell_NotifyIcon` balloon (shown as a toast on Windows 10/11) | body click |
//!
//! # Bounded tracking, no thread per notification
//!
//! Waiting for a click on every notification would park a thread (or grow a table) per
//! notification. Instead, at most [`DEFAULT_MAX_IN_FLIGHT`] notifications are *tracked* at a
//! time (see [`Notifier::with_max_in_flight`]); one reader thread per notifier serves all of
//! them, and any beyond the cap are still shown but deliver no events
//! ([`Delivery::Untracked`]). A slot frees when a notification is activated, closed, or
//! after a safety expiry of ten minutes.
//!
//! [`Notifier::notify`] blocks briefly (a D-Bus round trip or spawning a process): call it
//! off the UI thread.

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
mod macos;
#[cfg(windows)]
mod windows;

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
    /// The service refused or failed.
    Failed(String),
}

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("notification has no title or body"),
            Self::Unavailable(why) => write!(f, "no notification service: {why}"),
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

pub(crate) trait Backend: Send + Sync {
    /// Shows `n`; keeps `slot` (when given) until the notification is activated or closed.
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError>;
    /// Short name for diagnostics.
    fn name(&self) -> &'static str;
    /// Whether this backend can ever deliver events.
    fn can_track(&self) -> bool {
        true
    }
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
            windows::create(app_name, sink).map(Self::with_backend)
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

    /// Which backend is in use (`"freedesktop"`, `"user-notifications"`, `"osascript"`,
    /// `"windows-balloon"`, `"fake"`).
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }

    /// Shows `n`. Blocks briefly; call off the UI thread.
    ///
    /// # Errors
    /// [`NotifyError`] when it is empty or the service fails; a failed notification does
    /// not keep its tracking slot.
    pub fn notify(&self, n: &Notification) -> Result<Delivery, NotifyError> {
        if n.title.is_empty() && n.body.is_empty() {
            return Err(NotifyError::Empty);
        }
        let slot = if self.backend.can_track() {
            self.limiter.try_acquire()
        } else {
            None
        };
        let delivery = if slot.is_some() {
            Delivery::Tracked
        } else {
            Delivery::Untracked
        };
        self.backend.show(n, slot)?;
        Ok(delivery)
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
    live: Mutex<HashMap<String, Slot>>,
    sink: EventSink<NotificationEvent>,
}

struct FakeBackend(Arc<FakeInner>);

impl Backend for FakeBackend {
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError> {
        let tracked = slot.is_some();
        if let Some(slot) = slot {
            self.0
                .live
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(n.token.clone(), slot);
        }
        self.0
            .shown
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Shown {
                notification: n.clone(),
                tracked,
            });
        Ok(())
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
