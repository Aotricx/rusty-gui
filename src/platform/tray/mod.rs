//! Tray / menu-bar icon with an unread badge.
//!
//! [`Tray::spawn`] puts an icon in the system tray: an `NSStatusItem` on macOS, a
//! StatusNotifierItem over D-Bus on Linux (any SNI host: KDE, GNOME's AppIndicator
//! extension, waybar, noctalia; panels such as i3bar that know only the older tray of X11 show
//! the icon without its menu, when it may wait for a host) and a `Shell_NotifyIcon` notification-area icon on
//! Windows. All three share one behaviour: a left click and each menu choice arrive as a
//! [`TrayEvent`] on an [`EventSink`], and
//! [`Tray::set_unread`] composites a badge dot, with a transparent ring so it stays legible
//! on the logo, into the RGBA icon.
//!
//! # Threads
//!
//! * macOS: create the tray **on the main thread** (AppKit requirement) after the
//!   application is running or about to run; later calls from any thread are forwarded to
//!   the main queue. Only one tray per process.
//! * Linux and Windows: any thread; a background thread owns the D-Bus connection or the
//!   hidden message window.
//!
//! Dropping the [`Tray`] removes the icon. Use [`Tray::fake`] in tests: no OS involved.

use super::dialogs::NativeMenuItem;
use super::events::{EventSink, ServiceEvent, json_parse, json_string};
use crate::ipc::json::JsonValue;
use std::fmt;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(unix)]
mod sni;
#[cfg(windows)]
pub(crate) mod windows;

/// A tooltip builder: `(title, unread) -> text`.
type TooltipFn = Arc<dyn Fn(&str, usize) -> String + Send + Sync>;

/// Why a tray could not be created.
#[derive(Debug)]
pub enum TrayError {
    /// The platform has no tray, or no host is listening (no StatusNotifierWatcher).
    Unavailable(String),
    /// Called from the wrong thread (macOS requires the main thread).
    WrongThread(&'static str),
    /// A tray already exists (macOS allows one per process).
    AlreadyExists,
    /// The icon pixels were invalid.
    InvalidIcon(&'static str),
    /// The OS reported an error.
    Os(String),
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "no system tray: {why}"),
            Self::WrongThread(why) => write!(f, "wrong thread for the tray: {why}"),
            Self::AlreadyExists => f.write_str("a tray icon already exists in this process"),
            Self::InvalidIcon(why) => write!(f, "invalid tray icon: {why}"),
            Self::Os(why) => write!(f, "tray error: {why}"),
        }
    }
}

impl std::error::Error for TrayError {}

/// An RGBA (straight alpha, row-major, top-left origin) tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayIcon {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes of RGBA.
    pub rgba: Vec<u8>,
}

impl TrayIcon {
    /// Wraps raw RGBA pixels.
    ///
    /// # Errors
    /// [`TrayError::InvalidIcon`] for a zero size or a buffer of the wrong length.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, TrayError> {
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return Err(TrayError::InvalidIcon("size must be 1..=1024 pixels"));
        }
        if rgba.len() != width as usize * height as usize * 4 {
            return Err(TrayError::InvalidIcon(
                "buffer is not width * height * 4 bytes",
            ));
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Decodes a PNG (see [`crate::decode_png`]).
    ///
    /// # Errors
    /// [`TrayError::InvalidIcon`] when it does not decode.
    pub fn from_png(bytes: &[u8]) -> Result<Self, TrayError> {
        let image =
            crate::decode_png(bytes).map_err(|_| TrayError::InvalidIcon("not a decodable PNG"))?;
        Self::from_rgba(image.width(), image.height(), image.rgba().to_vec())
    }

    /// A copy with the unread badge composited in the top-right corner: an anti-aliased
    /// dot of [`BadgeStyle::color`] surrounded by a ring that is cleared to transparent so
    /// the dot reads against any logo colour.
    #[must_use]
    pub fn with_badge(&self, style: &BadgeStyle) -> TrayIcon {
        let mut out = self.clone();
        let s = self.width.min(self.height) as f32;
        let radius = style.radius * s;
        let ring = style.ring * s;
        let cx = self.width as f32 - style.radius * s;
        let cy = style.radius * s;
        let [dr, dg, db, da] = style.color.map(|c| f32::from(c) / 255.0);
        for y in 0..self.height {
            for x in 0..self.width {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let ring_cover = (radius + ring + 0.5 - d).clamp(0.0, 1.0);
                if ring_cover <= 0.0 {
                    continue;
                }
                let dot_cover = (radius + 0.5 - d).clamp(0.0, 1.0) * da;
                let i = ((y * self.width + x) * 4) as usize;
                let px = &mut out.rgba[i..i + 4];
                // Cut the ring out of the logo, then lay the dot over what is left.
                let a = f32::from(px[3]) / 255.0 * (1.0 - ring_cover);
                let out_a = dot_cover + a * (1.0 - dot_cover);
                if out_a <= 0.0 {
                    px.copy_from_slice(&[px[0], px[1], px[2], 0]);
                    continue;
                }
                let mix = |dot: f32, base: u8| {
                    let v =
                        (dot * dot_cover + f32::from(base) / 255.0 * a * (1.0 - dot_cover)) / out_a;
                    (v * 255.0).round().clamp(0.0, 255.0) as u8
                };
                let (r, g, b) = (mix(dr, px[0]), mix(dg, px[1]), mix(db, px[2]));
                px.copy_from_slice(&[r, g, b, (out_a * 255.0).round().clamp(0.0, 255.0) as u8]);
            }
        }
        out
    }
}

/// How the unread badge looks. Sizes are fractions of the icon's smaller side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeStyle {
    /// Dot colour as straight RGBA.
    pub color: [u8; 4],
    /// Dot radius (default 0.2).
    pub radius: f32,
    /// Width of the transparent ring around the dot (default 0.06).
    pub ring: f32,
}

impl Default for BadgeStyle {
    fn default() -> Self {
        Self {
            color: [0xef, 0x44, 0x44, 0xff],
            radius: 0.2,
            ring: 0.06,
        }
    }
}

/// What the tray reports to the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    /// The icon was clicked with the primary button.
    Click,
    /// A menu action with this id was chosen.
    MenuItem(String),
}

impl ServiceEvent for TrayEvent {
    const TAG: u64 = 0x5247_0001;

    fn encode(&self) -> String {
        match self {
            Self::Click => json_string(&JsonValue::Object(vec![(
                "kind".into(),
                JsonValue::String("click".into()),
            )])),
            Self::MenuItem(id) => json_string(&JsonValue::Object(vec![
                ("kind".into(), JsonValue::String("menu".into())),
                ("id".into(), JsonValue::String(id.clone())),
            ])),
        }
    }

    fn decode(data: &str) -> Option<Self> {
        let v = json_parse(data)?;
        match v.get("kind")?.as_str()? {
            "click" => Some(Self::Click),
            "menu" => Some(Self::MenuItem(v.get("id")?.as_str()?.to_string())),
            _ => None,
        }
    }
}

/// Everything needed to create a tray.
#[derive(Clone)]
pub struct TrayConfig {
    /// Stable identifier (reverse-DNS style); also the SNI `Id` property.
    pub id: String,
    /// Title, used as the tooltip and accessible name.
    pub title: String,
    /// The logo.
    pub icon: TrayIcon,
    /// Badge appearance.
    pub badge: BadgeStyle,
    /// macOS only: render the logo as a template (monochrome, adapts to the menu bar)
    /// while there is nothing unread. A badged icon is never a template.
    pub template: bool,
    /// The right-click menu.
    pub menu: Vec<NativeMenuItem>,
    /// Linux only: without a tray host the icon waits for one instead of failing. A program that
    /// starts with the session is often there before the panel.
    pub wait_for_host: bool,
    unread_text: TooltipFn,
}

impl TrayConfig {
    /// A config with an empty menu.
    pub fn new(id: &str, title: &str, icon: TrayIcon) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon,
            badge: BadgeStyle::default(),
            template: false,
            menu: Vec::new(),
            wait_for_host: false,
            unread_text: Arc::new(|title, n| {
                if n == 0 {
                    title.to_string()
                } else {
                    format!("{title} — {n} unread")
                }
            }),
        }
    }

    /// Sets the menu.
    #[must_use]
    pub fn with_menu(mut self, menu: Vec<NativeMenuItem>) -> Self {
        self.menu = menu;
        self
    }

    /// Sets the macOS template flag.
    #[must_use]
    pub fn with_template(mut self, template: bool) -> Self {
        self.template = template;
        self
    }

    /// Lets the icon wait for a tray host ([`TrayConfig::wait_for_host`]).
    #[must_use]
    pub fn waiting_for_host(mut self) -> Self {
        self.wait_for_host = true;
        self
    }

    /// Sets the badge style.
    #[must_use]
    pub fn with_badge(mut self, badge: BadgeStyle) -> Self {
        self.badge = badge;
        self
    }

    /// Replaces how the tooltip is phrased: `(title, unread) -> text`.
    #[must_use]
    pub fn with_tooltip_fn(
        mut self,
        f: impl Fn(&str, usize) -> String + Send + Sync + 'static,
    ) -> Self {
        self.unread_text = Arc::new(f);
        self
    }
}

/// The tray's current visible state, handed to the backend.
#[derive(Debug, Clone, PartialEq)]
pub struct TraySnapshot {
    /// Title / accessible name.
    pub title: String,
    /// Tooltip text.
    pub tooltip: String,
    /// Unread count.
    pub unread: usize,
    /// The icon as it should be shown now (badge included).
    pub icon: TrayIcon,
    /// The base logo is a macOS template while nothing is unread.
    pub template: bool,
    /// The menu.
    pub menu: Vec<NativeMenuItem>,
}

pub(crate) trait Backend: Send + Sync {
    /// Makes the OS show `state`.
    fn apply(&self, state: &TraySnapshot);
    /// Short name for diagnostics.
    fn name(&self) -> &'static str;
}

/// Another way into a panel, for while nobody shows StatusNotifierItems.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) trait OlderPanel: Send + Sync {
    /// Whether the icon is needed there now.
    fn needed(&self, needed: bool);
    /// Shows this icon from now on.
    fn show(&self, icon: &TrayIcon);
}

/// A system tray icon. Dropping it removes the icon.
pub struct Tray {
    config: TrayConfig,
    state: Mutex<TraySnapshot>,
    custom_tooltip: Mutex<Option<String>>,
    backend: Box<dyn Backend>,
}

/// Finds an *enabled* action called `id` anywhere in `items` (submenus included).
pub(crate) fn action_is_enabled(items: &[NativeMenuItem], id: &str) -> bool {
    items.iter().any(|item| match item {
        NativeMenuItem::Action { id: i, enabled, .. } => i == id && *enabled,
        NativeMenuItem::Submenu { items, .. } => action_is_enabled(items, id),
        NativeMenuItem::Separator => false,
    })
}

impl Tray {
    fn snapshot_for(config: &TrayConfig, unread: usize, tooltip: Option<&str>) -> TraySnapshot {
        TraySnapshot {
            title: config.title.clone(),
            tooltip: tooltip
                .map(str::to_string)
                .unwrap_or_else(|| (config.unread_text)(&config.title, unread)),
            unread,
            icon: if unread > 0 {
                config.icon.with_badge(&config.badge)
            } else {
                config.icon.clone()
            },
            template: config.template && unread == 0,
            menu: config.menu.clone(),
        }
    }

    fn from_backend(
        config: TrayConfig,
        make: impl FnOnce(&TraySnapshot) -> Result<Box<dyn Backend>, TrayError>,
    ) -> Result<Self, TrayError> {
        let state = Self::snapshot_for(&config, 0, None);
        let backend = make(&state)?;
        Ok(Self {
            config,
            state: Mutex::new(state),
            custom_tooltip: Mutex::new(None),
            backend,
        })
    }

    /// Creates the tray icon on the real desktop.
    ///
    /// # Errors
    /// [`TrayError`] when the platform has no tray or it is on the wrong thread.
    pub fn spawn(config: TrayConfig, sink: EventSink<TrayEvent>) -> Result<Self, TrayError> {
        Self::from_backend(config.clone(), |state| spawn_backend(&config, state, sink))
    }

    /// Creates a StatusNotifierItem tray on an explicit D-Bus connection (a private bus in
    /// tests, or a custom session). Unix only.
    ///
    /// # Errors
    /// [`TrayError::Unavailable`] when no StatusNotifierWatcher answers and the icon is not to
    /// wait for one.
    #[cfg(unix)]
    pub fn spawn_on_bus(
        config: TrayConfig,
        sink: EventSink<TrayEvent>,
        conn: crate::platform::dbus::Connection,
    ) -> Result<Self, TrayError> {
        Self::from_backend(config.clone(), |state| {
            sni::spawn(conn, &config, state, sink, None)
        })
    }

    /// A tray that exists only in memory, with a handle to inspect and drive it (tests).
    pub fn fake(config: TrayConfig, sink: EventSink<TrayEvent>) -> (Self, FakeTray) {
        let inner = Arc::new(FakeInner {
            state: Mutex::new(Self::snapshot_for(&config, 0, None)),
            applies: std::sync::atomic::AtomicUsize::new(0),
            removed: std::sync::atomic::AtomicBool::new(false),
            sink,
        });
        let backend = FakeBackend(inner.clone());
        let state = Self::snapshot_for(&config, 0, None);
        let tray = Self {
            config,
            state: Mutex::new(state),
            custom_tooltip: Mutex::new(None),
            backend: Box::new(backend),
        };
        (tray, FakeTray(inner))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TraySnapshot> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Sets the unread count: composites (or removes) the badge and updates the tooltip.
    /// Does nothing when the count is unchanged.
    pub fn set_unread(&self, unread: usize) {
        let mut state = self.lock();
        if state.unread == unread {
            return;
        }
        let tip = self
            .custom_tooltip
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let menu = state.menu.clone();
        *state = Self::snapshot_for(&self.config, unread, tip.as_deref());
        state.menu = menu;
        self.backend.apply(&state);
    }

    /// The current unread count.
    pub fn unread(&self) -> usize {
        self.lock().unread
    }

    /// Replaces the menu.
    pub fn set_menu(&self, menu: Vec<NativeMenuItem>) {
        let mut state = self.lock();
        state.menu = menu;
        self.backend.apply(&state);
    }

    /// Overrides the tooltip text until the next call (replacing the unread phrasing).
    pub fn set_tooltip(&self, text: &str) {
        *self
            .custom_tooltip
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(text.to_string());
        let mut state = self.lock();
        state.tooltip = text.to_string();
        self.backend.apply(&state);
    }

    /// Which backend is showing the icon (`"macos"`, `"sni"`, `"windows"`, `"fake"`).
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
}

fn spawn_backend(
    config: &TrayConfig,
    state: &TraySnapshot,
    sink: EventSink<TrayEvent>,
) -> Result<Box<dyn Backend>, TrayError> {
    #[cfg(target_os = "macos")]
    {
        macos::spawn(config, state, sink)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let conn = crate::platform::dbus::Connection::session()
            .map_err(|e| TrayError::Unavailable(e.to_string()))?;
        #[cfg(target_os = "linux")]
        let older = older_panel(config, state, &sink);
        #[cfg(not(target_os = "linux"))]
        let older = None;
        sni::spawn(conn, config, state, sink, older)
    }
    #[cfg(windows)]
    {
        windows::spawn(config, state, sink)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (config, state, sink);
        Err(TrayError::Unavailable(
            "no tray backend for this platform".into(),
        ))
    }
}

/// Panels such as i3bar and polybar know only the older tray of X11.
#[cfg(target_os = "linux")]
fn older_panel(
    config: &TrayConfig,
    state: &TraySnapshot,
    sink: &EventSink<TrayEvent>,
) -> Option<Arc<dyn OlderPanel>> {
    if !config.wait_for_host {
        return None;
    }
    let sink = sink.clone();
    let pressed = move || sink(TrayEvent::Click);
    Some(Arc::new(super::linux::Older::start(&state.icon, pressed)?))
}

// ----------------------------------------------------------------------------- fake

struct FakeInner {
    state: Mutex<TraySnapshot>,
    applies: std::sync::atomic::AtomicUsize,
    removed: std::sync::atomic::AtomicBool,
    sink: EventSink<TrayEvent>,
}

struct FakeBackend(Arc<FakeInner>);

impl Backend for FakeBackend {
    fn apply(&self, state: &TraySnapshot) {
        *self.0.state.lock().unwrap_or_else(|p| p.into_inner()) = state.clone();
        self.0
            .applies
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn name(&self) -> &'static str {
        "fake"
    }
}

impl Drop for FakeBackend {
    fn drop(&mut self) {
        self.0
            .removed
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Inspects and drives a [`Tray::fake`].
#[derive(Clone)]
pub struct FakeTray(Arc<FakeInner>);

impl FakeTray {
    /// What the fake desktop is currently showing.
    pub fn snapshot(&self) -> TraySnapshot {
        self.0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// How many times the tray pushed a state to the backend.
    pub fn apply_count(&self) -> usize {
        self.0.applies.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the tray was dropped (icon removed).
    pub fn is_removed(&self) -> bool {
        self.0.removed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Simulates a primary-button click.
    pub fn click(&self) {
        (self.0.sink)(TrayEvent::Click);
    }

    /// Simulates choosing the menu action `id`. Returns `false` (and sends nothing) when
    /// there is no such enabled action.
    pub fn choose(&self, id: &str) -> bool {
        let menu = self.snapshot().menu;
        if !action_is_enabled(&menu, id) {
            return false;
        }
        (self.0.sink)(TrayEvent::MenuItem(id.to_string()));
        true
    }
}
