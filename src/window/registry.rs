//! Window-local UI resources and scheduling, independent of the native host.
use super::WindowSettings;
use crate::{
    Invalidation, LayerStack, LayoutNode, Rect, RedrawRequest, Size, Theme, WidgetId, WindowId,
    scene::Scene, tree::Tree,
};
use std::collections::BTreeMap;

/// Resources retained for the lifetime of a single window.
pub struct WindowState {
    /// Stable window identity.
    pub id: WindowId,
    /// Appearance used by layout and rendering.
    pub theme: Theme,
    /// Physical pixels per logical pixel.
    pub scale_factor: f32,
    /// Logical content rectangle.
    pub viewport: Rect,
    /// Use touch-sized controls.
    pub compact: bool,
    /// Persistent widget state.
    pub tree: Tree,
    /// Last computed geometry.
    pub layout: Option<LayoutNode>,
    /// Last recorded display list.
    pub scene: Option<Scene>,
    /// Active overlays in stacking order.
    pub layers: LayerStack,
    /// Work pending before presentation.
    pub invalidation: Invalidation,
    /// Earliest pending frame.
    pub redraw: RedrawRequest,
    /// Keyboard focus within this window.
    pub focused: Option<WidgetId>,
    /// Whether the window is minimized.
    pub minimized: bool,
    /// Whether the window has been zoomed.
    pub maximized: bool,
    /// Requested fullscreen state.
    pub fullscreen: bool,
    /// Current title bar text.
    pub title: String,
    /// Current window chrome.
    pub chrome: crate::platform::WindowChrome,
    /// Normal window or overlay panel.
    pub kind: super::WindowKind,
    /// Screen position of the content's top-left corner, when set.
    pub position: Option<crate::Point>,
}

impl WindowState {
    /// Allocate an independent window with all passes pending.
    pub fn new(settings: WindowSettings) -> Self {
        let min = settings.min_size.unwrap_or(Size::ZERO);
        Self {
            id: settings.id.unwrap_or_else(WindowId::next),
            theme: settings.theme,
            scale_factor: 1.,
            viewport: Rect::new(
                0.,
                0.,
                (settings.width as f32).max(min.width),
                (settings.height as f32).max(min.height),
            ),
            compact: settings.compact,
            tree: Tree::empty(),
            layout: None,
            scene: None,
            layers: LayerStack::new(),
            invalidation: Invalidation::ALL,
            redraw: RedrawRequest::NextFrame,
            focused: None,
            minimized: false,
            maximized: false,
            fullscreen: false,
            title: settings.title,
            chrome: settings.chrome,
            kind: settings.kind,
            position: settings.position,
        }
    }

    /// Accumulate work without losing earlier requests.
    pub fn invalidate(&mut self, flags: Invalidation) {
        self.invalidation = self.invalidation.merge(flags);
        if flags.any() {
            self.redraw = RedrawRequest::NextFrame;
        }
    }
    /// Update logical bounds and backing scale after a native resize or display change.
    pub fn resize(&mut self, size: Size, scale_factor: f32) {
        if !scale_factor.is_finite()
            || scale_factor <= 0.
            || !size.width.is_finite()
            || !size.height.is_finite()
        {
            return;
        }
        let viewport = Rect::new(0., 0., size.width, size.height);
        if self.viewport != viewport || self.scale_factor != scale_factor {
            self.viewport = viewport;
            self.scale_factor = scale_factor;
            self.invalidate(Invalidation {
                view: false,
                ..Invalidation::ALL
            });
        }
    }
    /// Move focus without changing the layout or another window's focus.
    pub fn focus(&mut self, id: Option<WidgetId>) {
        if self.focused != id {
            self.focused = id;
            self.invalidate(Invalidation {
                accessibility: true,
                ..Invalidation::PAINT
            });
        }
    }
    /// Replace the theme and remeasure controls using the new metrics.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.invalidate(Invalidation::ALL);
    }
}

/// Live windows indexed by unique, monotonically allocated identifiers.
#[derive(Default)]
pub struct WindowRegistry {
    active: Option<WindowId>,
    windows: BTreeMap<WindowId, WindowState>,
}
impl WindowRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self::default()
    }
    /// Allocate a window and return its stable identity.
    pub fn open(&mut self, settings: WindowSettings) -> WindowId {
        let state = WindowState::new(settings);
        let id = state.id;
        self.windows.insert(id, state);
        id
    }
    /// Look up a live window.
    pub fn get(&self, id: WindowId) -> Option<&WindowState> {
        self.windows.get(&id)
    }
    /// Borrow one window for updates.
    pub fn get_mut(&mut self, id: WindowId) -> Option<&mut WindowState> {
        self.windows.get_mut(&id)
    }
    /// Drop all state for this window, returning false for stale IDs.
    pub fn close(&mut self, id: WindowId) -> bool {
        if self.active == Some(id) {
            self.active = None;
        }
        self.windows.remove(&id).is_some()
    }
    /// The key window, separate from each window's own widget focus.
    pub fn active(&self) -> Option<WindowId> {
        self.active
    }
    /// Iterate live IDs in opening order.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = WindowId> + '_ {
        self.windows.keys().copied()
    }
    /// Number of live windows.
    pub fn len(&self) -> usize {
        self.windows.len()
    }
    /// Whether all windows have closed.
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }
}

use super::{WindowAction, WindowCommandExecutor};
use crate::{
    Pixmap, WindowError,
    renderer::{CpuRenderer, CpuSurface, PhysicalSize},
};

impl WindowState {
    /// Capture the recorded scene, or the window background before the first scene.
    pub fn capture_scene(&self) -> Result<Pixmap, WindowError> {
        let size = PhysicalSize::new(
            (self.viewport.width * self.scale_factor).round() as u32,
            (self.viewport.height * self.scale_factor).round() as u32,
        );
        let mut surface = CpuSurface::from_physical(size, self.scale_factor)
            .map_err(|e| WindowError::CreationFailed(e.to_string()))?;
        let mut canvas = surface.pixmap.canvas();
        canvas.clear(self.theme.palette.bg);
        if let Some(scene) = &self.scene {
            CpuRenderer::replay_to_canvas(scene, &mut canvas);
        }
        Ok(surface.pixmap)
    }
}

impl WindowCommandExecutor for WindowRegistry {
    fn create(&mut self, settings: WindowSettings) -> Result<WindowId, WindowError> {
        Ok(self.open(settings))
    }
    fn screenshot(&mut self, id: WindowId) -> Result<Pixmap, WindowError> {
        self.get(id)
            .ok_or(WindowError::UnknownWindow(id.0))?
            .capture_scene()
    }
    fn apply(&mut self, id: WindowId, action: WindowAction) -> Result<(), WindowError> {
        use WindowAction::*;
        let state = self.get_mut(id).ok_or(WindowError::UnknownWindow(id.0))?;
        match action {
            Close => {
                self.close(id);
            }
            Resize(size) => state.resize(size, state.scale_factor),
            SetTitle(title) => state.title = title,
            RequestRedraw => state.invalidate(Invalidation::PAINT),
            Focus => {
                state.minimized = false;
                self.active = Some(id);
            }
            SetFullscreen(value) => state.fullscreen = value,
            SetChrome(chrome) => {
                state.chrome = chrome;
                state.invalidate(Invalidation::ALL);
            }
            MoveTo(point) => state.position = Some(point),
            SetClickThrough(value) => {
                if let super::WindowKind::Panel(style) = &mut state.kind {
                    style.click_through = value;
                } else {
                    return Err(WindowError::CreationFailed(
                        "Only panel windows can be click-through".into(),
                    ));
                }
            }
            Maximize => {
                state.minimized = false;
                state.maximized = true;
            }
            Minimize => {
                state.minimized = true;
                if self.active == Some(id) {
                    self.active = None;
                }
            }
        }
        Ok(())
    }
}
