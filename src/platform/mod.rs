//! Platform backends: cross-platform headless renderer/test harness and native OS windows
//! built directly on system libraries with zero third-party crate dependencies.

mod address;
#[cfg(target_os = "linux")]
pub mod appearance;
pub mod badge;
pub mod capture;
pub mod chrome;
mod contrast;
pub use contrast::{more_contrast, reduced_transparency};
#[doc(hidden)]
pub use contrast::{page_asks_for_contrast, page_asks_for_reduced_transparency};
#[cfg(any(unix, windows))]
pub mod daemon;
pub mod dbus;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) mod decoders;
pub mod dialogs;
pub mod events;
mod frame_stats;
#[cfg(any(target_os = "linux", windows))]
pub(crate) mod gl_scene;
mod haptic;
pub mod headless;
pub mod helper;
pub use address::open_address;
pub use haptic::{Haptic, haptic};
pub mod idle;
#[cfg(target_os = "linux")]
mod input_method;
pub mod keystore;
pub(crate) mod locale;
pub mod metrics;
pub mod mic;
mod motion;
pub mod notify;
pub mod opened;
#[cfg(any(target_os = "macos", test))]
mod pace;
pub mod permissions;
pub mod pictures;
pub(crate) mod player;
pub mod portable;
pub mod power;
pub mod process;
pub mod proctable;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) mod recode;
#[cfg(any(unix, windows))]
pub mod safe_open;
pub mod saved;
pub mod signals;
pub mod single_instance;
pub mod site;
pub mod speech;
pub(crate) mod spelling;
pub mod synth;
pub(crate) mod touch;
pub mod tray;
pub mod wake;
mod window_touch;
mod word_menu;
mod zoom;
pub use zoom::{ZOOM_RANGE, set_zoom, zoom};
pub mod watch;
#[cfg(not(target_arch = "wasm32"))]
pub mod web;
#[cfg(windows)]
pub(crate) mod win32;

pub use chrome::{ControlsSide, ControlsStyle, WindowChrome, WindowControl, WindowUpdates};
pub use wake::{Waker, WindowHandle};

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub(crate) mod uri_list;
#[cfg(all(unix, not(target_os = "macos")))]
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub(crate) mod x11_scale;

mod identity;
pub use identity::{AppIdentity, set_app_identity};

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
mod windows_accessibility;
#[cfg(target_os = "windows")]
pub(crate) mod windows_scale;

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

/// Starts preparing the graphics device and programs of the first window on another thread.
///
/// Optional. Call it first thing in `main`, before the application loads its own state: macOS
/// compiles the Metal programs meanwhile, which takes over 100 ms after an install or update,
/// and the window opens without waiting for them. It does nothing on other platforms.
pub fn prepare_window() {
    #[cfg(target_os = "macos")]
    macos_metal::prepare();
}

/// Runs a live native window on supported desktop platforms (macOS AppKit/Metal,
/// Linux X11, and Windows Win32 via zero-dependency system FFI).
///
/// On unsupported targets or headless environments without a display server, returns
/// a descriptive error explaining to use `headless::HeadlessHost`.
pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        crate::spelling::start_with_window();
        macos::run_window(config, widget)
    }
    #[cfg(target_os = "linux")]
    {
        crate::spelling::start_with_window();
        linux::run_window(config, widget)
    }
    #[cfg(target_os = "windows")]
    {
        crate::spelling::start_with_window();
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
        crate::spelling::start_with_window();
        macos::run_windows(windows)
    }
    #[cfg(target_os = "linux")]
    {
        crate::spelling::start_with_window();
        linux::run_windows(windows)
    }
    #[cfg(target_os = "windows")]
    {
        crate::spelling::start_with_window();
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
pub(crate) use macos_metal::metal3d;
#[cfg(target_os = "macos")]
pub(crate) use macos_metal::render_scene_rgba as render_gpu_scene;
#[cfg(target_os = "macos")]
mod macos_panel;

use crate::{
    Event, EventResponse, UiContext, WidgetId,
    input::{CaptureManager, CursorIcon, PointerInfo, with_pointer_info},
    overlay::with_window_viewport,
};

/// Where every host says the pointer is once it has left the content of a window. Highlights,
/// tooltips and whatever else waits for the pointer end with a move to here.
const OUTSIDE: crate::Point = crate::Point { x: -1., y: -1. };

/// Per-window interaction state. Neither backend schedules frames independently of this state.
#[derive(Default)]
pub(crate) struct HostInput {
    blurred: bool,
    restore: Option<WidgetId>,
    capture: CaptureManager,
    cursor: CursorIcon,
    armed: bool,
    /// The tick period the widget asked for after the last layout; `None` is every frame.
    tick_ms: Option<f32>,
    /// For how many milliseconds ticks have changed nothing on the screen.
    still_ms: f32,
    /// The next tick comes late because nothing moved, see [`Self::since_last_tick`].
    rested: bool,
    /// The marked text of an input method, empty before its first letter.
    composing: Option<String>,
    /// The marked text was accepted here, and the system may still end its composition.
    settled: bool,
    /// The composition of the system is out of date, so a phone has to begin a new one.
    outdated: bool,
    pointer_seen: bool,
    focus_visible: bool,
    /// Metadata for the next pointer event, supplied by the backend from the native event.
    pointer: Option<PointerInfo>,
    /// The whole window at the last layout, which popups stay inside.
    window: Option<crate::Rect>,
    /// Where the widget was laid out in it.
    bounds: Option<crate::Rect>,
    /// Whether a menu or a list of choices was open at the last layout.
    listed: bool,
    /// The misspelled words of the last layout, and the menu for one of them.
    marked: Vec<word_menu::Marked>,
    word_menu: Option<word_menu::Shared>,
    /// The fingers on the window, once there was one.
    touch: Option<touch::Touch>,
}

/// One picture of an ordinary display.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
const FRAME_MS: f32 = 1000.0 / 60.0;
/// Once ticks have changed nothing for this long, the next ones may come [`REST_MS`] apart. That is
/// so while something only waits, as a caret does between two blinks. A moving picture with ten
/// frames a second never gets there.
const STILL_MS: f32 = 120.;
/// The time between ticks while nothing moves. The phone hosts and the web page know it as well.
const REST_MS: f32 = 80.;

impl HostInput {
    /// Headless hosts default `focus_visible` to `true` so direct snapshot tests that assign
    /// `host.focused = Some(id)` exercise keyboard focus rings; any pointer press clears it.
    fn headless() -> Self {
        Self {
            focus_visible: true,
            ..Self::default()
        }
    }

    /// Lays `widget` out at `bounds` in a window covering `window`.
    fn layout(
        &mut self,
        widget: &mut dyn Widget,
        window: crate::Rect,
        bounds: crate::Rect,
        ctx: &UiContext<'_>,
    ) -> crate::LayoutNode {
        (self.window, self.bounds) = (Some(window), Some(bounds));
        crate::spelling::forget_marked();
        let mut layout = with_window_viewport(window, || widget.layout(bounds, ctx));
        self.in_window(|input| input.note_words(&mut layout, ctx));
        self.listed = touch::has_list(&layout);
        layout
    }

    /// Runs `body` with the window of the last layout known to popups.
    fn in_window<R>(&mut self, body: impl FnOnce(&mut Self) -> R) -> R {
        match self.window {
            Some(window) => with_window_viewport(window, || body(self)),
            None => body(self),
        }
    }

    /// Arms frames when the widget reports an animation after layout.
    fn poll_wants_tick(&mut self, widget: &dyn Widget) {
        if !self.blurred && widget.wants_tick() {
            self.armed = true;
        }
        self.tick_ms = widget.tick_interval_ms().filter(|ms| *ms > 0.0);
    }

    /// Whether the next tick may come later than the next frame, as nothing moves. A widget that
    /// asked for a faster pace keeps it.
    fn rests(&self) -> bool {
        !self.is_touched()
            && self.still_ms >= STILL_MS
            && self.tick_ms.is_none_or(|ms| ms >= REST_MS)
    }

    /// The period between ticks while armed.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn tick_period(&self) -> std::time::Duration {
        let own = if self.rests() { REST_MS } else { FRAME_MS };
        if self.is_touched() {
            return std::time::Duration::from_secs_f32(FRAME_MS / 1000.0);
        }
        std::time::Duration::from_secs_f32(self.tick_ms.unwrap_or(own).max(FRAME_MS) / 1000.0)
    }

    /// The time a tick reports when `elapsed_ms` went by since the last one. An animation that
    /// began during a rest starts with one frame and does not jump over what it missed.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn since_last_tick(&self, elapsed_ms: f32) -> f32 {
        if self.rested && !self.rests() {
            elapsed_ms.min(FRAME_MS)
        } else {
            elapsed_ms
        }
    }

    /// Notes what `event` did, for the pace of the ticks that follow.
    fn pace(&mut self, widget: &dyn Widget, event: &Event, response: &EventResponse) {
        self.tick_ms = widget.tick_interval_ms().filter(|ms| *ms > 0.0);
        match event {
            Event::Tick { dt_ms } if !response.needs_repaint => self.still_ms += dt_ms.max(0.),
            _ => self.still_ms = 0.,
        }
        if matches!(event, Event::Tick { .. }) {
            self.rested = self.rests();
        }
    }
    /// Routes an assistive-technology action into `widget`, mirroring [`Self::dispatch`] focus
    /// bookkeeping. `bounds` is where the host lays `widget` out, for the click used when no
    /// widget on the path implements [`Widget::handle_accessibility_action`] for a `Press`.
    fn perform_action(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &crate::AccessAction,
        bounds: crate::Rect,
        ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        // Assistive technology may act on inactive windows (native AppKit controls allow it),
        // so lift the blur gate for this action only and restore it afterwards.
        let blurred = std::mem::replace(&mut self.blurred, false);
        let edit = crate::accessibility::text_edit::TextEdit::of(action);
        let result = self.in_window(|input| match edit {
            Some(edit) => input.edit_text(widget, target, action, edit, bounds, ctx),
            None => input.perform_action_unblurred(widget, target, action, bounds, ctx),
        });
        self.blurred = blurred;
        if blurred && result.0.request_focus {
            // What was acted on has the keyboard when the window comes back.
            self.restore = result.1.or(self.restore);
        }
        result
    }

    /// The accessibility node with the keyboard: the text editor that would receive typing, else
    /// the control that shows it, else what the window focused. A screen that hands the keyboard on
    /// to its controls draws a ring around the one that has it, so `widget` is asked to paint once
    /// more, also after a click, when no ring shows.
    pub(crate) fn reading_focus(
        widget: &dyn Widget,
        layout: &crate::LayoutNode,
        ctx: &UiContext<'_>,
    ) -> Option<WidgetId> {
        Self::shown_focus(widget, layout, ctx).or_else(|| {
            let at = ctx.focused?;
            Some(crate::AccessibilityTree::from_layout(layout, None).current(at))
        })
    }

    /// The same, or `None` when neither a text editor nor a ring shows where the keyboard is.
    pub(crate) fn shown_focus(
        widget: &dyn Widget,
        layout: &crate::LayoutNode,
        ctx: &UiContext<'_>,
    ) -> Option<WidgetId> {
        fn shows(node: &crate::LayoutNode, id: WidgetId) -> bool {
            node.id == id || node.children.iter().any(|child| shows(child, id))
        }
        if let Some(row) = word_menu::current_row(layout) {
            return Some(row);
        }
        let editor = ctx.focused.and_then(|_| {
            crate::input::focused_editor(|| {
                widget.ime_cursor_rect(ctx);
            })
        });
        let editor = editor.filter(|&id| shows(layout, id));
        if editor.is_some() || ctx.focused.is_none() {
            return editor;
        }
        let ctx = UiContext {
            focus_visible: true,
            ..*ctx
        };
        let ring = crate::input::ring::ask(|| {
            let mut scene = crate::scene::SceneBuilder::new();
            let size = layout.bounds;
            let mut canvas = crate::Canvas::record_scaled(
                &mut scene,
                size.right(),
                size.bottom(),
                ctx.scale_factor,
            );
            widget.paint(&mut canvas, &ctx);
        });
        let at = Self::ringed(layout, ring)?;
        // A list with one ring around all of it has the keyboard in the row that is chosen.
        Some(crate::AccessibilityTree::from_layout(layout, None).current(at))
    }

    /// The control in `layout` that `ring` is around.
    pub(crate) fn ringed(
        layout: &crate::LayoutNode,
        ring: Option<crate::Rect>,
    ) -> Option<WidgetId> {
        crate::AccessibilityTree::from_layout(layout, None).ringed(ring?)
    }

    /// Routes a text edit to the editor `target` as typing. An editor that does not have the
    /// keyboard is focused first, with a click if nothing on the way to it implements
    /// [`Widget::handle_accessibility_action`].
    fn edit_text(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &crate::AccessAction,
        edit: crate::accessibility::text_edit::TextEdit,
        bounds: crate::Rect,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        use crate::accessibility::text_edit::{TextEdit, deliver};
        let find = |widget: &mut dyn Widget, ctx: &UiContext<'_>| {
            let layout = widget.layout(bounds, ctx);
            crate::AccessibilityTree::from_layout(&layout, None)
                .find(target)
                .cloned()
        };
        let mut resp = EventResponse::IGNORED;
        let before = ctx.focused;
        // Widgets have always been able to take a new value in their own way.
        let own = matches!(edit, TextEdit::Replace(_));
        if own {
            resp = widget.handle_accessibility_action(target, action, &ctx);
            if resp.handled || resp.needs_repaint || resp.request_focus {
                let focus = resp.request_focus.then(|| widget.id()).or(before);
                return (resp, focus);
            }
        }
        let offered = find(widget, &ctx).filter(|n| n.supports(action.kind()));
        let Some(node) = offered.filter(|n| !n.states.disabled) else {
            return (EventResponse::IGNORED, before);
        };
        let done = |resp: EventResponse, id| {
            let resp = EventResponse {
                request_focus: true,
                ..resp.merge(EventResponse::HANDLED_REPAINT)
            };
            (resp, Some(id))
        };
        let id = widget.id();
        // An inactive window keeps its focus for later, and the edit goes where it was.
        ctx.focused = ctx.focused.or(self.restore);
        for focus_first in [false, true] {
            if focus_first {
                let focus =
                    widget.handle_accessibility_action(target, &crate::AccessAction::Focus, &ctx);
                resp = resp.merge(focus);
                if !focus.request_focus {
                    break;
                }
                ctx.focused = Some(id);
            }
            if ctx.focused.is_some() {
                let ((typed, _), accepted) = deliver(target, vec![edit.clone()], |event| {
                    self.dispatch(widget, event, ctx)
                });
                resp = resp.merge(typed);
                if accepted == Some(true) {
                    return done(resp, id);
                }
                if accepted == Some(false) {
                    resp.handled = false;
                    return (resp, before);
                }
            }
        }
        if !own {
            let direct = widget.handle_accessibility_action(target, action, &ctx);
            resp = resp.merge(direct);
            if direct.handled {
                return done(resp, id);
            }
        }
        // The click moves the caret, so put it back before typing.
        let mut steps = Vec::new();
        if let (TextEdit::Insert(_), Some(range)) = (&edit, node.text_selection) {
            steps.push(TextEdit::Select(range));
        }
        steps.push(edit);
        let (clicked, focus) = self.click(widget, target, true, bounds, ctx);
        resp = resp.merge(clicked);
        ctx.focused = focus;
        let ((typed, _), accepted) =
            deliver(target, steps, |event| self.dispatch(widget, event, ctx));
        resp = resp.merge(typed);
        if accepted == Some(true) {
            return done(resp, id);
        }
        resp.handled = false;
        (resp, focus)
    }

    /// Clicks `target`, scrolling it into view first. With `clear_of_children` the click keeps
    /// off the controls inside it.
    fn click(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        clear_of_children: bool,
        bounds: crate::Rect,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        let mut resp = EventResponse::IGNORED;
        let mut at = crate::accessibility::reach::press_point(target, |scroll| {
            if let Some(event) = scroll {
                let (r, focus) = self.dispatch(widget, event, ctx);
                ctx.focused = focus;
                resp = resp.merge(r);
            }
            Some(widget.layout(bounds, &ctx))
        });
        if clear_of_children {
            let layout = widget.layout(bounds, &ctx);
            let tree = crate::AccessibilityTree::from_layout(&layout, None);
            at = at.and_then(|at| tree.find(target)?.spot_clear_of_children(at));
        }
        let modifiers = crate::Modifiers::default();
        let button = crate::MouseButton::Left;
        for event in at.into_iter().flat_map(|pos| {
            [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ]
        }) {
            let (r, focus) = self.dispatch(widget, &event, ctx);
            ctx.focused = focus;
            resp = resp.merge(r);
        }
        (resp, ctx.focused)
    }

    /// Gives the keyboard to the text field `target` when nothing on the way to it implements
    /// [`Widget::handle_accessibility_action`]. A click does that for a field, and the caret stays
    /// where it was. Other controls are left alone, because a click would press them.
    fn focus_field(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        bounds: crate::Rect,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        use crate::AccessRole::{MultilineTextBox, SearchBox, TextBox};
        use crate::accessibility::text_edit::{TextEdit, deliver};
        let layout = widget.layout(bounds, &ctx);
        let tree = crate::AccessibilityTree::from_layout(&layout, None);
        let field = tree.find(target).filter(|n| {
            !n.states.disabled
                && matches!(n.access_role, TextBox | MultilineTextBox | SearchBox)
                && Self::reading_focus(widget, &layout, &ctx) != Some(target)
        });
        let Some(field) = field else {
            return (EventResponse::IGNORED, ctx.focused);
        };
        let (mut resp, focus) = self.click(widget, target, true, bounds, ctx);
        ctx.focused = focus;
        if let Some(range) = field.text_selection.clone() {
            let ((moved, _), _) = deliver(target, vec![TextEdit::Select(range)], |event| {
                self.dispatch(widget, event, ctx)
            });
            resp = resp.merge(moved);
        }
        // The click hid the focus, which the person has to see now.
        self.focus_visible = true;
        resp.needs_repaint = true;
        (resp, focus)
    }

    fn perform_action_unblurred(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &crate::AccessAction,
        bounds: crate::Rect,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        if matches!(action, crate::AccessAction::Focus) {
            self.focus_visible = true;
        }
        ctx.focus_visible = self.focus_visible;
        if let Some(answer) = self.act_on_menu(widget, target, action, ctx) {
            return answer;
        }
        if matches!(action, crate::AccessAction::ShowMenu) {
            if let Some(answer) = self.open_at_caret(widget, target, ctx) {
                return answer;
            }
        }
        let mut resp = widget.handle_accessibility_action(target, action, &ctx);
        if resp.request_focus {
            ctx.focused = Some(widget.id());
        }
        if !resp.handled && !resp.needs_repaint && matches!(action, crate::AccessAction::Press) {
            let (clicked, focus) = self.click(widget, target, false, bounds, ctx);
            resp = resp.merge(clicked);
            ctx.focused = focus;
        }
        let ignored = !resp.handled && !resp.needs_repaint && !resp.request_focus;
        if ignored && matches!(action, crate::AccessAction::ScrollIntoView) {
            let there = crate::accessibility::reach::reveal(target, |scroll| {
                if let Some(event) = scroll {
                    let (r, focus) = self.dispatch(widget, event, ctx);
                    ctx.focused = focus;
                    resp = resp.merge(r);
                }
                Some(widget.layout(bounds, &ctx))
            });
            resp.handled |= there;
        }
        if ignored && matches!(action, crate::AccessAction::Focus) {
            let (focused, focus) = self.focus_field(widget, target, bounds, ctx);
            resp = resp.merge(focused);
            ctx.focused = focus;
        }
        if matches!(action, crate::AccessAction::Press) {
            // Assistive technology has no pointer. A press may be realized as a synthesized
            // click (here or inside the widget); move the virtual pointer away so no hover
            // highlight is left behind. The next real pointer move restores true hover.
            ctx.focus_visible = self.focus_visible;
            let exit = widget.handle_event(&Event::PointerMove(OUTSIDE), &ctx);
            resp.needs_repaint |= exit.needs_repaint;
            resp.request_tick |= exit.request_tick;
            self.armed |= exit.request_tick;
        }
        self.still_ms = 0.;
        (resp, ctx.focused)
    }

    fn dispatch(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        if let Some(answer) = self.in_window(|input| input.for_word_menu(widget, event, ctx)) {
            return answer;
        }
        let before = self.by_finger(widget, event, ctx);
        if let Some((response, focused)) = &before {
            ctx.focused = *focused;
            ctx.focus_visible = self.focus_visible;
            if matches!(event, Event::Touch { .. }) {
                return (*response, *focused);
            }
        }
        // Publish the native timestamp / device kind for the duration of this dispatch.
        let info = self.pointer.take().unwrap_or_default();
        let (response, focused) = with_pointer_info(info, || {
            self.in_window(|input| input.dispatch_inner(widget, event, ctx))
        });
        self.pace(widget, event, &response);
        let mut response = response;
        // Whoever took the end of a finger did not take this event.
        response.needs_repaint |= before.is_some_and(|(r, _)| r.needs_repaint);
        self.keep_time(&mut response);
        (response, focused)
    }

    /// Settle marked text in its original field before focus moves. Escape cancels it.
    /// Returns whether the composition consumed the event.
    fn compose(&mut self, widget: &mut dyn Widget, event: &Event, ctx: &UiContext<'_>) -> bool {
        use crate::ImeEvent::{Cancel, Commit, End, Preedit, Start};
        match event {
            Event::Ime(Start) => {
                self.composing = Some(String::new());
                self.settled = false;
            }
            Event::Ime(Preedit {
                replacement: None, ..
            }) if self.settled => return true,
            Event::Ime(Preedit { text, .. }) => {
                // A fresh explicit replacement can start without a separate Start.
                self.settled = false;
                self.composing = Some(text.clone());
            }
            Event::Ime(
                Cancel
                | End
                | Commit {
                    replacement: None, ..
                },
            ) if self.settled => {
                self.settled = false;
                return true;
            }
            Event::Ime(_) | Event::TextInput(_) => self.composing = None,
            Event::FocusLost
            | Event::PointerDown { .. }
            | Event::MultiClick { .. }
            | Event::KeyDown {
                key: crate::Key::Tab | crate::Key::Escape,
                ..
            } => {
                // What a terminal or a secret field composes stays there after a press.
                let shares = || {
                    let query = || {
                        widget.ime_cursor_rect(ctx);
                    };
                    crate::input::query_editor(0, query).0.is_some()
                };
                if self.composing.is_none() || !matches!(event, Event::FocusLost) && !shares() {
                    return false;
                }
                let text = self.composing.take().unwrap_or_default();
                let cancel = matches!(
                    event,
                    Event::KeyDown {
                        key: crate::Key::Escape,
                        ..
                    }
                );
                if cancel || text.is_empty() {
                    widget.handle_event(&Event::Ime(Cancel), ctx);
                } else {
                    let replacement = None;
                    widget.handle_event(&Event::Ime(Commit { text, replacement }), ctx);
                    widget.handle_event(&Event::Ime(End), ctx);
                }
                // What an input method shows after Escape is the person's next word, not this one.
                self.settled = !cancel;
                self.outdated = true;
                return cancel;
            }
            _ => {}
        }
        false
    }

    fn dispatch_inner(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        mut ctx: UiContext<'_>,
    ) -> (EventResponse, Option<WidgetId>) {
        // A tray action, a file drag or the answer of a file dialog arrives while another program
        // is in front, which is where it began. Deliver it without taking the focus or losing the
        // pending restore.
        if self.blurred
            && matches!(
                event,
                Event::FileDrop { .. } | Event::MenuAction(_) | Event::FileDialog(_)
            )
        {
            return (widget.handle_event(event, &ctx), ctx.focused);
        }
        // Inactive windows ignore input but keep animating: running transitions (including
        // ones an assistive-technology action started) finish, as in native background windows.
        // Wakes and posted events carry background work, which must not stall unfocused.
        // The wheel goes to the window under the pointer on every system, so a person can read
        // here while typing in the program beside it.
        if self.blurred
            && !matches!(
                event,
                Event::FocusGained
                    | Event::Scroll { .. }
                    | Event::Resize(_)
                    | Event::Tick { .. }
                    | Event::ScreensChanged
                    | Event::Wake
                    | Event::User(_)
            )
        {
            return (EventResponse::IGNORED, None);
        }
        if matches!(event, Event::FocusGained) && self.blurred {
            ctx.focused = self.restore.take();
            self.blurred = false;
        }
        let mut focus_vis_changed = false;
        use crate::Key;
        match event {
            Event::PointerMove(_) | Event::PointerUp { .. } => self.pointer_seen = true,
            Event::PointerDown { .. } | Event::MultiClick { .. } => {
                self.pointer_seen = true;
                if self.focus_visible {
                    self.focus_visible = false;
                    focus_vis_changed = true;
                }
            }
            Event::KeyDown { key: Key::Tab, .. } if !self.focus_visible => {
                self.focus_visible = true;
                focus_vis_changed = true;
            }
            _ => {}
        }
        ctx.focus_visible = self.focus_visible;
        if self.compose(widget, event, &ctx) {
            return (EventResponse::HANDLED_REPAINT, ctx.focused);
        }
        let mut resp = widget.handle_event(event, &ctx);
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers: m,
            ..
        } = event
        {
            // The first Tab in a window: a root that is a plain container waits for the keyboard,
            // and nobody else could give it to it.
            let idle = !resp.handled && !resp.request_focus && !resp.release_focus;
            if idle && ctx.focused.is_none() && !m.ctrl && !m.alt && !m.meta {
                let anywhere = crate::Rect::new(0., 0., 1e5, 1e5);
                if crate::input::ring::enter(widget, anywhere, m.shift, &ctx) {
                    resp = resp.merge(EventResponse::HANDLED_REPAINT);
                    resp.request_focus = true;
                }
            }
        }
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
                widget.handle_event(&Event::PointerMove(OUTSIDE), &ctx);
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
        } else if matches!(event, Event::Tick { .. }) {
            false
        } else if resp.handled || matches!(event, Event::PointerUp { .. }) {
            // The input may have ended what it had started, but not what moves on its own.
            self.armed && widget.wants_tick()
        } else {
            self.armed
        };
        // The button is let go or the pointer moves on before the suggestions for a word are there.
        self.armed |= self.awaits_suggestions();
        (resp, ctx.focused)
    }
}

#[cfg(unix)]
pub mod atspi;
#[cfg(unix)]
pub mod atspi_bus;
#[cfg(unix)]
pub mod atspi_map;
#[cfg(target_os = "macos")]
pub mod macos_accessibility;
#[cfg(target_os = "macos")]
mod macos_chrome;
#[cfg(target_os = "macos")]
mod macos_input;
#[cfg(target_os = "macos")]
pub mod macos_native;

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
mod pace_tests {
    use super::*;
    use crate::{Key, Modifiers, TextBox, Theme, platform::headless::HeadlessHost};

    /// Runs `host` as a window does for `time` milliseconds. Returns its ticks and repaints.
    fn run(host: &mut HeadlessHost<TextBox>, time: f32) -> (u32, u32) {
        let (mut now, mut ticks, mut painted) = (0., 0, 0);
        while now < time && host.input.armed {
            let period = host.input.tick_period().as_secs_f32() * 1000.;
            let dt_ms = host.input.since_last_tick(period);
            painted += u32::from(host.dispatch(&Event::Tick { dt_ms }).needs_repaint);
            host.layout();
            now += period;
            ticks += 1;
        }
        (ticks, painted)
    }

    #[test]
    fn a_window_with_only_a_blinking_caret_sleeps_between_two_blinks() {
        let field = TextBox::new();
        let id = field.id();
        let mut host = HeadlessHost::new(field, Theme::default_dark(), 240, 60, 2., false);
        host.focused = Some(id);
        host.dispatch(&Event::KeyDown {
            key: Key::End,
            keypad: false,
            modifiers: Modifiers::default(),
        });
        host.layout();
        let (ticks, painted) = run(&mut host, 5300.);
        assert!(ticks < 150, "{ticks} of 318 pictures");
        assert!((9..=11).contains(&painted), "it still blinks: {painted}");
        // What a key starts does not jump over the rest before it.
        run(&mut host, 300.);
        assert_eq!(host.input.since_last_tick(80.), 80.);
        host.dispatch(&Event::TextInput("a".into()));
        assert!(host.input.tick_period().as_millis() < 17);
        assert!(host.input.since_last_tick(80.) < 17.);
    }
}
