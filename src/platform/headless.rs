//! Headless widget host for deterministic tests, automated geometry/contrast probing,
//! and zero-dependency PNG snapshot generation on any platform (including Linux build servers).

use std::io;
use std::path::Path;

use crate::event::{Event, EventResponse};
use crate::geometry::{Insets, Rect};
use crate::layout::LayoutNode;
use crate::paint::{Canvas, Pixmap};
use crate::png;
use crate::probe::{self, ProbeFinding};
use crate::renderer::CpuRenderer;
use crate::scene::{Scene, SceneBuilder};
use crate::theme::Theme;
use crate::widget::{UiContext, Widget, WidgetId};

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
    input: super::HostInput,
    closed: bool,
    last_layout: Option<LayoutNode>,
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
            closed: false,
            last_layout: None,
        }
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
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };
        self.widget.layout(content_bounds, &ctx)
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
        crate::AccessibilityTree::from_layout(&root, self.focused)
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
        let Some(center) = self.last_layout.as_ref().and_then(|l| {
            crate::AccessibilityTree::from_layout(l, self.focused)
                .find(target)
                .map(|n| n.bounds.center())
        }) else {
            return EventResponse::IGNORED;
        };
        let ctx = UiContext {
            theme: &self.theme,
            focused: self.focused,
            scale_factor: self.scale_factor,
            compact: self.compact,
            focus_visible: self.input.focus_visible,
        };
        let (resp, focused) =
            self.input
                .perform_action(&mut self.widget, target, action, center, ctx);
        self.focused = focused;
        self.layout();
        resp
    }

    /// Whether a frame has been requested since the last dispatched event.
    pub fn is_tick_armed(&self) -> bool {
        self.input.armed
    }
    /// Deliver one elapsed interval only when requested. No frames accrue during idle time.
    pub fn step_tick(&mut self, dt_ms: f32) -> Option<EventResponse> {
        self.is_tick_armed()
            .then(|| self.dispatch(&Event::Tick { dt_ms }))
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
    }

    /// Lays out the widget and audits its tree with `probe::audit_tree`.
    pub fn audit(&mut self) -> Vec<ProbeFinding> {
        let root = self.layout();
        probe::audit_tree(&root, self.viewport(), self.compact)
    }

    /// Lays out and renders the widget onto a fresh `Pixmap`.
    pub fn render(&mut self) -> Pixmap {
        self.layout();
        let mut pixmap = Pixmap::new(self.width, self.height, self.scale_factor);
        {
            let ctx = self.context();
            let mut canvas = pixmap.canvas();
            canvas.clear(self.theme.palette.bg);
            self.widget.paint(&mut canvas, &ctx);
        }
        pixmap
    }

    /// Lays out the widget and records its paint pass as a primitive [`Scene`]
    /// (no CPU rasterization), exactly as the native GPU path consumes it.
    pub fn record_scene(&mut self) -> Scene {
        self.record_with_changes().0
    }

    pub(super) fn record_with_changes(&mut self) -> (Scene, bool) {
        let node = self.compute_layout();
        let changed = self.last_layout.as_ref() != Some(&node);
        self.last_layout = Some(node);
        let mut builder = SceneBuilder::with_background(self.theme.palette.bg);
        {
            let ctx = self.context();
            let mut canvas = Canvas::record(&mut builder, self.width as f32, self.height as f32);
            self.widget.paint(&mut canvas, &ctx);
        }
        (builder.finish(), changed)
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
