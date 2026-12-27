//! Headless widget host for deterministic tests, automated geometry/contrast probing,
//! and zero-dependency PNG snapshot generation on any platform (including Linux build servers).

use std::io;
use std::path::Path;

use crate::event::{Event, EventResponse};
use crate::geometry::{Insets, Rect};
use crate::input::PointerInfo;
use crate::layout::LayoutNode;
use crate::paint::{Canvas, Pixmap};
use crate::png;
use crate::probe::{self, ProbeFinding};
use crate::renderer::CpuRenderer;
use crate::scene::{Scene, SceneBuilder};
use crate::theme::Theme;
use crate::widget::{UiContext, Widget, WidgetId};

use super::WindowHandle;

/// Headless host that mounts a widget inside a virtual viewport, routes events, runs probes,
/// and renders crisp RGBA8 pixmaps and PNGs.
pub struct HeadlessHost<W: Widget> {
    /// Mounted root widget.
    pub widget: W,
    /// Active theme.
    pub theme: Theme,
    /// Logical viewport width.
    pub width: u32,
    /// Logical viewport height.
    pub height: u32,
    /// HiDPI scale factor (`1.0` or `2.0`).
    pub scale_factor: f32,
    /// Whether compact/touch sizing rules apply.
    pub compact: bool,
    /// Optional padding around the root widget inside the canvas.
    pub padding: Insets,
    /// Currently focused widget ID.
    pub focused: Option<WidgetId>,
    pub(super) input: super::HostInput,
    /// What popups stay out of at the sides of the window.
    pub(super) covered: Insets,
    closed: bool,
    handle: WindowHandle,
    last_layout: Option<LayoutNode>,
    last_frame: Option<Pixmap>,
    title: Option<String>,
    chrome: super::WindowChrome,
    controls: Vec<super::WindowControl>,
}

/// Whether `pos` in the widget `id` is not cut away by what scrolls around it.
fn in_sight(node: &LayoutNode, id: crate::WidgetId, pos: crate::Point) -> bool {
    fn cut(node: &LayoutNode, id: crate::WidgetId, pos: crate::Point) -> Option<bool> {
        if node.id == id {
            return Some(false);
        }
        let below = node.children.iter().find_map(|child| cut(child, id, pos))?;
        let hides = node.clip_policy == crate::ClipPolicy::ScrollViewport;
        Some(below || hides && !node.bounds.contains(pos))
    }
    !cut(node, id, pos).unwrap_or(false)
}

impl<W: Widget> HeadlessHost<W> {
    /// Creates a new headless host at the given logical size and scale factor.
    #[must_use]
    pub fn new(
        widget: W,
        theme: Theme,
        width: u32,
        height: u32,
        scale_factor: f32,
        compact: bool,
    ) -> Self {
        Self {
            widget,
            theme,
            width,
            height,
            scale_factor: scale_factor.clamp(1.0, 4.0),
            compact,
            padding: Insets::all(24.0),
            focused: None,
            input: super::HostInput::headless(),
            covered: Insets::ZERO,
            closed: false,
            handle: {
                let handle = WindowHandle::new();
                // Headless hosts have no native loop: tests pump wakes explicitly.
                handle.bind(std::sync::Arc::new(|| {}));
                handle
            },
            last_layout: None,
            last_frame: None,
            title: None,
            chrome: super::WindowChrome::default(),
            controls: Vec::new(),
        }
    }

    /// The title most recently applied through [`WindowHandle::set_title`] (after
    /// [`Self::pump_wakes`]).
    #[must_use]
    pub fn title(&self) -> Option<String> {
        self.title.clone()
    }

    /// The chrome in effect: the default until [`WindowHandle::set_chrome`] is pumped.
    #[must_use]
    pub fn chrome(&self) -> super::WindowChrome {
        self.chrome
    }

    /// Takes the window-control requests (close, minimize, maximize) pumped so far. A real
    /// backend would perform them; the headless host just records them.
    pub fn take_control_requests(&mut self) -> Vec<super::WindowControl> {
        std::mem::take(&mut self.controls)
    }

    /// The most recently rendered frame (see [`Self::render`]).
    #[must_use]
    pub fn last_frame(&self) -> Option<&Pixmap> {
        self.last_frame.as_ref()
    }

    /// Reads a colour from the last rendered frame at logical window coordinate `pos`.
    /// `None` before the first render or outside the frame.
    #[must_use]
    pub fn read_pixel(&self, pos: crate::Point) -> Option<crate::Color> {
        self.last_frame.as_ref()?.read_logical(pos)
    }

    /// The cross-thread handle for this host. Wake requests are recorded
    /// ([`WindowHandle::wake_count`]) and delivered by [`Self::pump_wakes`].
    #[must_use]
    pub fn handle(&self) -> WindowHandle {
        self.handle.clone()
    }

    /// Delivers pending wakes, posted events and redraw requests as a native loop would.
    /// Returns `None` when nothing was pending.
    pub fn pump_wakes(&mut self) -> Option<EventResponse> {
        let handle = self.handle.clone();
        let mut merged = EventResponse::IGNORED;
        let redraw = handle.drain(|event| {
            merged = merged.merge(self.dispatch(event));
        })?;
        let updates = handle.take_updates();
        if let Some(title) = updates.title {
            self.title = Some(title);
        }
        if let Some(chrome) = updates.chrome {
            self.chrome = chrome;
            merged.needs_repaint = true;
        }
        self.controls.extend(updates.controls);
        merged.needs_repaint |= redraw;
        Some(merged)
    }

    /// Sets outer canvas padding around the root widget.
    #[must_use]
    pub fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Returns the viewport rectangle in logical pixels.
    #[must_use]
    pub fn viewport(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width as f32, self.height as f32)
    }

    /// Builds a `UiContext` snapshot for the current host state.
    #[must_use]
    pub fn context(&self) -> UiContext<'_> {
        UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        }
    }

    /// Runs a layout pass and records the resulting `LayoutNode`.
    pub fn layout(&mut self) -> LayoutNode {
        let node = self.compute_layout();
        self.last_layout = Some(node.clone());
        node
    }

    fn compute_layout(&mut self) -> LayoutNode {
        let content_bounds = self.viewport().inset(self.padding);
        let window = self.viewport().inset(self.covered);
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };
        let node = self
            .input
            .layout(&mut self.widget, window, content_bounds, &ctx);
        self.input.poll_wants_tick(&self.widget);
        node
    }

    /// Dispatches an event into the widget, updating focus if requested.
    pub fn dispatch(&mut self, event: &Event) -> EventResponse {
        if self.closed {
            return EventResponse::IGNORED;
        }
        if self.last_layout.is_none() {
            self.layout();
        }
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };

        let (resp, focused) = self.input.dispatch(&mut self.widget, event, ctx);
        self.focused = focused;
        resp
    }

    pub(super) fn current_layout(&self) -> Option<&LayoutNode> {
        self.last_layout.as_ref()
    }

    /// Snapshot of the current layout as an accessibility tree.
    pub fn accessibility_tree(&mut self) -> crate::AccessibilityTree {
        let root = self.layout();
        let focused = super::HostInput::reading_focus(&self.widget, &root, &self.context());
        crate::AccessibilityTree::from_layout(&root, focused)
    }

    /// Performs an assistive-technology action on the node `target`, exactly as the equivalent
    /// keyboard or pointer input would. Returns [`EventResponse::IGNORED`] for unknown ids.
    pub fn perform_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
    ) -> EventResponse {
        if self.closed {
            return EventResponse::IGNORED;
        }
        if self.last_layout.is_none() {
            self.layout();
        }
        let known = self.last_layout.as_ref().is_some_and(|l| {
            crate::AccessibilityTree::from_layout(l, self.focused)
                .find(target)
                .is_some()
        });
        if !known {
            return EventResponse::IGNORED;
        }
        let bounds = self.viewport().inset(self.padding);
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };
        let (resp, focused) =
            self.input
                .perform_action(&mut self.widget, target, action, bounds, ctx);
        self.focused = focused;
        self.layout();
        resp
    }

    /// Clicks the control that a screen reader calls `name`, as a person with a mouse does. One that
    /// is scrolled out of sight is brought into view first. Without one the error lists the names
    /// there are.
    ///
    /// ```
    /// use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
    ///
    /// let save = Button::new("Save");
    /// let mut host = HeadlessHost::new(save, Theme::default_dark(), 320, 120, 1.0, false);
    /// host.click_on("Save").unwrap();
    /// assert!(host.widget.was_clicked());
    /// ```
    pub fn click_on(&mut self, name: &str) -> Result<EventResponse, String> {
        let mut tree = self.accessibility_tree();
        let named = |n: &&crate::AccessibilityNode| n.label == name && !n.bounds.is_empty();
        let Some(node) = tree
            .iter()
            .find(|n| named(n) && n.interactive)
            .or_else(|| tree.iter().find(named))
        else {
            let mut names: Vec<_> = tree.iter().map(|n| n.label.as_str()).collect();
            names.retain(|name| !name.is_empty());
            return Err(format!("There is no {name:?} here, only {names:?}"));
        };
        let (id, mut pos) = (node.id, node.bounds.center());
        if !in_sight(&self.layout(), id, pos) {
            self.perform_accessibility_action(id, &crate::AccessAction::ScrollIntoView);
            tree = self.accessibility_tree();
            if let Some(node) = tree.iter().find(|n| n.id == id) {
                pos = node.bounds.center();
            }
        }
        let (button, modifiers) = (crate::MouseButton::Left, crate::Modifiers::default());
        let mut response = self.dispatch(&Event::PointerMove(pos));
        for event in [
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
        ] {
            response = response.merge(self.dispatch(&event));
        }
        self.layout();
        Ok(response)
    }
    /// Presses the keys of a shortcut, such as `"secondary-f"` or `"shift-tab"`, named as in
    /// [`Event::is_key`]. An error names what is no key.
    ///
    /// ```
    /// use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
    ///
    /// let mut host = HeadlessHost::new(TextBox::new(), Theme::default_dark(), 320, 120, 1.0, false);
    /// host.press_keys("tab").unwrap();
    /// host.type_text("Ada");
    /// host.press_keys("secondary-a").unwrap();
    /// host.type_text("Grace");
    /// assert_eq!(host.widget.value(), "Grace");
    /// ```
    pub fn press_keys(&mut self, keys: &str) -> Result<EventResponse, String> {
        let keys = crate::input::Keystroke::parse(keys).map_err(|error| error.to_string())?;
        let response = self.dispatch(&Event::KeyDown {
            key: keys.key,
            modifiers: keys.modifiers,
            keypad: false,
        });
        self.layout();
        Ok(response)
    }
    /// Presses a key without modifiers.
    pub fn press_key(&mut self, key: crate::Key) -> EventResponse {
        let modifiers = crate::Modifiers::default();
        let response = self.dispatch(&Event::KeyDown {
            key,
            modifiers,
            keypad: false,
        });
        self.layout();
        response
    }
    /// Types into the field that has the keyboard, letter by letter.
    pub fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.dispatch(&Event::TextInput(letter.into()));
        }
        self.layout();
    }

    /// Whether a frame has been requested since the last dispatched event.
    pub fn is_tick_armed(&self) -> bool {
        self.input.armed
    }
    /// The tick period the widget asked for last, in milliseconds: `None` is every
    /// frame, `Some` a slower cadence (see [`Widget::tick_interval_ms`]).
    pub fn tick_interval_ms(&self) -> Option<f32> {
        self.input.tick_ms
    }
    /// Whether nothing moves, so that the next tick may come later than the next picture.
    pub(super) fn rests(&self) -> bool {
        self.input.rests()
    }
    /// Something happened, so that the next tick must not wait.
    pub(super) fn stir(&mut self) {
        self.input.still_ms = 0.;
    }
    /// Deliver one elapsed interval only when requested. No frames accrue during idle time.
    pub fn step_tick(&mut self, dt_ms: f32) -> Option<EventResponse> {
        self.is_tick_armed()
            .then(|| self.dispatch(&Event::Tick { dt_ms }))
    }
    /// Dispatches a pointer event with explicit native metadata (timestamp and device kind),
    /// as a touch screen, pen or mouse backend would.
    pub fn dispatch_pointer(&mut self, event: &Event, info: PointerInfo) -> EventResponse {
        self.input.pointer = Some(info);
        let response = self.dispatch(event);
        self.input.pointer = None;
        response
    }
    /// Current pointer capture owner.
    pub fn captured(&self) -> Option<WidgetId> {
        self.input.capture.captured()
    }
    /// Cursor currently selected for this window.
    pub fn cursor(&self) -> crate::input::CursorIcon {
        self.input.cursor
    }
    /// Cancel outstanding interactions and stop accepting events.
    pub fn close(&mut self) {
        if !self.closed && !self.input.blurred {
            self.dispatch(&Event::FocusLost);
        }
        self.closed = true;
        self.handle.close();
    }

    /// Lays out the widget and audits its tree with `probe::audit_tree`.
    pub fn audit(&mut self) -> Vec<ProbeFinding> {
        let root = self.layout();
        probe::audit_tree(&root, self.viewport(), self.compact)
    }

    /// Lays out and renders the widget onto a fresh `Pixmap`.
    pub fn render(&mut self) -> Pixmap {
        let _glyphs = crate::font_fallback::wait_scope();
        self.layout();
        let mut pixmap = Pixmap::new(self.width, self.height, self.scale_factor);
        {
            let mut canvas = pixmap.canvas();
            canvas.clear(self.theme.palette.bg);
            self.draw(&mut canvas);
        }
        self.handle.publish_frame(&pixmap);
        self.last_frame = Some(pixmap.clone());
        pixmap
    }

    /// Lays out the widget and records its paint pass as a primitive [`Scene`]
    /// (no CPU rasterization), exactly as the native GPU path consumes it.
    pub fn record_scene(&mut self) -> Scene {
        let _glyphs = crate::font_fallback::wait_scope();
        self.record_with_changes().0
    }

    /// Paints the widget, and the handles of what a finger selected.
    fn draw(&mut self, canvas: &mut Canvas<'_>) {
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };
        let size = self.viewport().size();
        match self.input.handles(&self.widget, size) {
            Some(handles) => {
                handles.paint(canvas, &ctx);
                self.input.touch = Some(handles.done());
            }
            None => self.input.with_menu(&self.widget).paint(canvas, &ctx),
        }
    }

    pub(super) fn record_with_changes(&mut self) -> (Scene, bool) {
        let node = self.compute_layout();
        let changed = self.last_layout.as_ref() != Some(&node);
        self.last_layout = Some(node);
        let mut builder = SceneBuilder::with_background(self.theme.palette.bg);
        {
            let mut canvas = Canvas::record_scaled(
                &mut builder,
                self.width as f32,
                self.height as f32,
                self.scale_factor,
            );
            self.draw(&mut canvas);
        }
        (builder.finish(), changed)
    }

    /// The first drawing call of the widget that needs pixels. While there is one, a window paints
    /// all of itself on the CPU; without one (`None`) its frames are recorded and drawn on the GPU.
    /// This is the answer for macOS; other platforms also paint backdrop blurs on the CPU.
    pub fn pixel_reading_call(&mut self) -> Option<&'static std::panic::Location<'static>> {
        self.compute_layout();
        let ctx = self.context();
        let size = (self.width as f32, self.height as f32, ctx.scale_factor);
        crate::paint::record_layers(size, self.theme.palette.bg, true, |canvas| {
            self.widget.paint(canvas, &ctx);
        })
        .err()
    }

    /// Records the widget into a scene and rasterizes that scene with the CPU renderer.
    /// Pixel-identical to [`HeadlessHost::render`].
    pub fn render_via_scene(&mut self) -> Pixmap {
        let scene = self.record_scene();
        let mut pixmap = Pixmap::new(self.width, self.height, self.scale_factor);
        CpuRenderer::replay_to_canvas(&scene, &mut pixmap.canvas());
        pixmap
    }

    /// Renders the widget and saves the output as a PNG file.
    pub fn render_to_png(&mut self, path: impl AsRef<Path>) -> io::Result<Pixmap> {
        let pixmap = self.render();
        png::write_png(path, &pixmap)?;
        Ok(pixmap)
    }
}
