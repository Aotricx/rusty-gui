//! Platform backends: cross-platform headless renderer/test harness and native OS windows
//! built directly on system libraries with zero third-party crate dependencies.

pub mod dialogs;
pub mod headless;
mod motion;
pub mod portable;
pub mod site;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
mod windows_accessibility;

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
        }
    }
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

#[cfg(target_os = "macos")]
mod macos_metal;

use crate::{
    Event, EventResponse, UiContext, WidgetId,
    input::{CaptureManager, CursorIcon},
};

/// Per-window interaction state. Neither backend schedules frames independently of this state.
#[derive(Default)]
struct HostInput {
    blurred: bool,
    restore: Option<WidgetId>,
    capture: CaptureManager,
    cursor: CursorIcon,
    armed: bool,
    composing: bool,
    pointer_seen: bool,
    focus_visible: bool,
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

    /// Routes an assistive-technology action into `widget`, mirroring [`Self::dispatch`] focus
    /// bookkeeping. `center` is the target's center for the pointer fallback used when no
    /// widget on the path implements [`Widget::handle_accessibility_action`] for a `Press`.
    fn perform_action(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &crate::AccessAction,
        center: crate::Point,
        ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        // Assistive technology may act on inactive windows (native AppKit controls allow it),
        // so lift the blur gate for this action only and restore it afterwards.
        let blurred = std::mem::replace(&mut self.blurred, false);
        let result = self.perform_action_unblurred(widget, target, action, center, ctx);
        self.blurred = blurred;
        result
    }

    fn perform_action_unblurred(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &crate::AccessAction,
        center: crate::Point,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        if matches!(action, crate::AccessAction::Focus) {
            self.focus_visible = true;
        }
        ctx.focus_visible = self.focus_visible;
        let mut resp = widget.handle_accessibility_action(target, action, &ctx);
        if resp.request_focus {
            ctx.focused = Some(widget.id());
        }
        if !resp.handled && !resp.needs_repaint && matches!(action, crate::AccessAction::Press) {
            let modifiers = crate::Modifiers::default();
            let button = crate::MouseButton::Left;
            for event in [
                Event::PointerDown {
                    pos: center,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos: center,
                    button,
                    modifiers,
                },
            ] {
                let (r, focus) = self.dispatch(widget, &event, ctx);
                ctx.focused = focus;
                resp = resp.merge(r);
            }
        }
        if matches!(action, crate::AccessAction::Press) {
            // Assistive technology has no pointer. A press may be realized as a synthesized
            // click (here or inside the widget); move the virtual pointer away so no hover
            // highlight is left behind. The next real pointer move restores true hover.
            ctx.focus_visible = self.focus_visible;
            let exit = widget.handle_event(&Event::PointerMove(crate::Point::new(-1., -1.)), &ctx);
            resp.needs_repaint |= exit.needs_repaint;
            resp.request_tick |= exit.request_tick;
            self.armed |= exit.request_tick;
        }
        (resp, ctx.focused)
    }

    fn dispatch(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        // Inactive windows ignore input but keep animating: running transitions (including
        // ones an assistive-technology action started) finish, as in native background windows.
        if self.blurred
            && !matches!(
                event,
                Event::FocusGained | Event::Resize(_) | Event::Tick { .. }
            )
        {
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
        // Blurring cancels in-flight interaction animations; anything started afterwards (an
        // assistive-technology action on the inactive window) still ticks to completion.
        self.armed = if matches!(event, Event::FocusLost) {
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

#[cfg(unix)]
pub mod atspi;
#[cfg(unix)]
pub mod atspi_map;
#[cfg(unix)]
pub mod dbus;
#[cfg(target_os = "macos")]
pub mod macos_accessibility;
#[cfg(target_os = "macos")]
mod macos_input;
#[cfg(target_os = "macos")]
pub mod macos_native;
