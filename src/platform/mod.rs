//! Platform backends: cross-platform headless renderer/test harness and native OS windows
//! built directly on system libraries with zero third-party crate dependencies.

pub mod capture;
pub mod chrome;
pub mod daemon;
pub mod dbus;
pub mod dialogs;
pub mod events;
mod frame_stats;
pub mod headless;
pub mod idle;
pub mod keystore;
pub mod metrics;
pub mod mic;
pub mod notify;
pub mod permissions;
pub mod power;
pub mod process;
pub mod proctable;
pub mod safe_open;
pub mod signals;
pub mod single_instance;
pub mod synth;
pub mod tray;
pub mod wake;
pub mod watch;
#[cfg(windows)]
pub(crate) mod win32;

pub use chrome::{ControlsSide, ControlsStyle, WindowChrome, WindowControl, WindowUpdates};
pub use wake::{Waker, WindowHandle};

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;

use crate::theme::Theme;
use crate::widget::Widget;

/// Configuration for opening a preview window or headless render target.
#[derive(Debug, Clone)]
pub struct WindowConfig {
    /// Window title.
    pub title: String,
    /// Logical window width in pixels.
    pub width: u32,
    /// Logical window height in pixels.
    pub height: u32,
    /// Theme applied to the viewport.
    pub theme: Theme,
    /// Whether compact / touch rules apply.
    pub compact: bool,
    /// Optional handle that other threads use to wake this window (see [`WindowHandle`]).
    pub handle: Option<WindowHandle>,
    /// Title bar, window controls and title visibility (see [`WindowChrome`]).
    pub chrome: WindowChrome,
}

impl WindowConfig {
    /// Creates a standard desktop window configuration.
    #[must_use]
    pub fn desktop(title: impl Into<String>, width: u32, height: u32, theme: Theme) -> Self {
        Self {
            title: title.into(),
            width,
            height,
            theme,
            compact: false,
            handle: None,
            chrome: WindowChrome::default(),
        }
    }

    /// Sets the window chrome (custom title bar height, controls side/style, colour).
    #[must_use]
    pub fn with_chrome(mut self, chrome: WindowChrome) -> Self {
        self.chrome = chrome;
        self
    }

    /// Attaches a [`WindowHandle`] that the backend binds when the window opens.
    #[must_use]
    pub fn with_handle(mut self, handle: WindowHandle) -> Self {
        self.handle = Some(handle);
        self
    }

    /// Creates (or reuses) the window's [`WindowHandle`] and passes its
    /// `Arc<dyn Fn() + Send + Sync>` waker to `install` so the app can store it.
    #[must_use]
    pub fn with_waker_installer(mut self, install: impl FnOnce(Waker)) -> Self {
        let handle = self.handle.get_or_insert_with(WindowHandle::new);
        install(handle.waker());
        self
    }
}

/// What a native window shows.
pub enum WindowContent {
    /// Interactive widget with a software canvas.
    Widget(Box<dyn Widget>),
    /// Immutable display list rendered at the window's backing scale.
    Scene(crate::scene::Scene),
}

/// Runs a live native window on supported desktop platforms (macOS AppKit/Metal,
/// Linux X11, and Windows Win32 via zero-dependency system FFI).
///
/// On unsupported targets or headless environments without a display server, returns
/// a descriptive error explaining to use `headless::HeadlessHost`.
pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos::run_window(config, widget)
    }
    #[cfg(target_os = "linux")]
    {
        linux::run_window(config, widget)
    }
    #[cfg(target_os = "windows")]
    {
        windows::run_window(config, widget)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (config, widget);
        Err(
            "Live native windowing is not yet implemented for this target OS; use `platform::headless::HeadlessHost` to render PNG snapshots and run probes."
                .to_string(),
        )
    }
}

/// Opens several native windows (normal windows and overlay panels, see
/// [`WindowKind`](crate::window::WindowKind)) in one event loop and returns when the last one
/// closes. Windows opened later go through the platform's executor
/// (`MacWindowExecutor`, `X11WindowExecutor` or `Win32WindowExecutor`).
pub fn run_windows(
    windows: impl IntoIterator<Item = (crate::window::WindowSettings, WindowContent)>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos::run_windows(windows)
    }
    #[cfg(target_os = "linux")]
    {
        linux::run_windows(windows)
    }
    #[cfg(target_os = "windows")]
    {
        windows::run_windows(windows)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = windows;
        Err("Live native windowing is not implemented for this target OS.".to_string())
    }
}

#[cfg(target_os = "macos")]
mod macos_metal;
#[cfg(target_os = "macos")]
pub(crate) use macos_metal::render_scene_rgba as render_gpu_scene;
#[cfg(target_os = "macos")]
mod macos_panel;

use crate::{
    Event, EventResponse, UiContext, WidgetId,
    input::{CaptureManager, CursorIcon, PointerInfo, with_pointer_info},
};

/// Per-window interaction state. Neither backend schedules frames independently of this state.
#[derive(Default)]
struct HostInput {
    blurred: bool,
    restore: Option<WidgetId>,
    capture: CaptureManager,
    cursor: CursorIcon,
    armed: bool,
    /// The tick period the widget asked for after the last layout; `None` is every frame.
    tick_ms: Option<f32>,
    composing: bool,
    pointer_seen: bool,
    focus_visible: bool,
    /// Metadata for the next pointer event, supplied by the backend from the native event.
    pointer: Option<PointerInfo>,
}

impl HostInput {
    /// Headless hosts default `focus_visible` to `true` so direct snapshot tests that assign
    /// `host.focused = Some(id)` exercise keyboard focus rings; any pointer press clears it.
    fn headless() -> Self {
        Self {
            focus_visible: true,
            ..Self::default()
        }
    }

    /// Arms frames when the widget reports an animation after layout.
    fn poll_wants_tick(&mut self, widget: &dyn Widget) {
        if !self.blurred && widget.wants_tick() {
            self.armed = true;
        }
        self.tick_ms = widget.tick_interval_ms().filter(|ms| *ms > 0.0);
    }

    /// The period between ticks while armed.
    fn tick_period(&self) -> std::time::Duration {
        const FRAME_MS: f32 = 1000.0 / 60.0;
        std::time::Duration::from_secs_f32(self.tick_ms.unwrap_or(FRAME_MS).max(FRAME_MS) / 1000.0)
    }

    fn dispatch(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        // Publish the native timestamp / device kind for the duration of this dispatch.
        let info = self.pointer.take().unwrap_or_default();
        with_pointer_info(info, || self.dispatch_inner(widget, event, ctx))
    }

    fn dispatch_inner(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        if self.blurred && !matches!(event, Event::FocusGained | Event::Resize(_)) {
            return (EventResponse::IGNORED, None);
        }
        if matches!(event, Event::FocusGained) && self.blurred {
            ctx.focused = self.restore.take();
            self.blurred = false;
        }
        let mut focus_vis_changed = false;
        use crate::{ImeEvent, Key};
        match event {
            Event::PointerMove(_) | Event::PointerUp { .. } => self.pointer_seen = true,
            Event::PointerDown { .. } | Event::MultiClick { .. } => {
                self.pointer_seen = true;
                if self.focus_visible {
                    self.focus_visible = false;
                    focus_vis_changed = true;
                }
            }
            Event::KeyDown { key: Key::Tab, .. } => {
                if !self.focus_visible {
                    self.focus_visible = true;
                    focus_vis_changed = true;
                }
            }
            Event::Ime(ImeEvent::Start | ImeEvent::Preedit { .. }) => self.composing = true,
            Event::Ime(ImeEvent::Commit { .. } | ImeEvent::Cancel | ImeEvent::End) => {
                self.composing = false
            }
            Event::FocusLost if self.composing => {
                self.composing = false;
                widget.handle_event(&Event::Ime(ImeEvent::Cancel), &ctx);
            }
            _ => {}
        }
        ctx.focus_visible = self.focus_visible;
        let mut resp = widget.handle_event(event, &ctx);
        if focus_vis_changed {
            resp.needs_repaint = true;
        }
        if matches!(event, Event::FocusLost) {
            self.restore = ctx.focused.filter(|_| !resp.release_focus);
            self.blurred = true;
            self.capture.on_window_blur();
            self.cursor = CursorIcon::Default;
            resp.needs_repaint = true;
            ctx.focused = None;
            // Legacy fields stop dragging on blur but update hover only on movement.
            // Send the exit after cancellation so it cannot extend a selection.
            if std::mem::take(&mut self.pointer_seen) {
                widget.handle_event(&Event::PointerMove(crate::Point::new(-1., -1.)), &ctx);
            }
        } else if !self.blurred {
            if resp.request_focus {
                ctx.focused = Some(widget.id());
            } else if resp.release_focus {
                ctx.focused = None;
            }
            match event {
                Event::PointerDown {
                    button: crate::MouseButton::Left,
                    ..
                } if resp.handled => self.capture.capture(widget.id()),
                Event::PointerUp {
                    button: crate::MouseButton::Left,
                    ..
                }
                | Event::KeyDown {
                    key: crate::Key::Escape,
                    ..
                } => self.capture.release_all(),
                _ => {}
            }
            if let Some(icon) = resp.cursor {
                self.cursor = icon;
            } else if matches!(event, Event::PointerMove(_) | Event::PointerUp { .. }) {
                self.cursor = CursorIcon::Default;
            }
        }
        self.armed = if self.blurred {
            false
        } else if resp.request_tick {
            true
        } else if resp.handled || matches!(event, Event::Tick { .. } | Event::PointerUp { .. }) {
            false
        } else {
            self.armed
        };
        (resp, ctx.focused)
    }
}

#[cfg(target_os = "macos")]
pub mod macos_accessibility;
#[cfg(target_os = "macos")]
mod macos_chrome;
#[cfg(target_os = "macos")]
mod macos_input;
#[cfg(target_os = "macos")]
pub mod macos_native;
