//! Window-local application bridge. Only persistent state and owned geometry
//! cross a pass boundary, never references into the application model.
use super::{Application, MailboxSender, RuntimeDriver, Task};
use crate::{
    core::{Invalidation, RedrawRequest, WindowId},
    error::{Error, RenderError},
    event::{Event, EventResponse, Key},
    geometry::{Constraints, CornerRadii, Point, Rect, Size},
    input::{FocusManager, FocusableEntry},
    layout::{LayoutNode, WidgetRole},
    paint::{Canvas, Pixmap},
    renderer::{CpuRenderer, CpuSurface, PhysicalSize, Renderer},
    scene::{Damage, ImageData, ImagePrim, Scene, SceneBuilder},
    theme::Theme,
    tree::Tree,
    widget::{UiContext, Widget, WidgetId},
};
use std::{cell::Cell, time::Duration};

/// One application driver and persistent tree for a native or headless window.
/// Connect [`Self::set_wake_hook`] to the platform event loop and honor
/// [`Self::redraw_request`] after each turn. Idle hosts require no polling.
pub struct ApplicationHost<A: Application> {
    id: WidgetId,
    window: WindowId,
    driver: RuntimeDriver<A>,
    tree: Tree,
    layout: Option<LayoutNode>,
    focus: FocusManager,
    focus_visible: bool,
    bounds: Rect,
    scale: f32,
    compact: bool,
    paint_pending: Cell<bool>,
    theme_override: Option<Theme>,
}
impl<A: Application> ApplicationHost<A> {
    /// Creates a window using the real-time executor and clock.
    #[must_use]
    pub fn new(window: WindowId) -> Self {
        Self::with_driver(window, RuntimeDriver::new())
    }
    /// Mounts an existing driver, including a deterministic test driver.
    #[must_use]
    pub fn with_driver(window: WindowId, driver: RuntimeDriver<A>) -> Self {
        Self {
            id: WidgetId::next(),
            window,
            driver,
            tree: Tree::empty(),
            layout: None,
            focus: FocusManager::new(),
            focus_visible: false,
            bounds: Rect::default(),
            scale: 1.,
            compact: false,
            paint_pending: Cell::new(true),
            theme_override: None,
        }
    }
    /// Forces a theme for previews and snapshot comparisons.
    #[must_use]
    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.theme_override = Some(theme);
        self.tree.mark_dirty(Invalidation::ALL);
        self
    }
    /// Active theme.
    pub fn theme(&self) -> Theme {
        self.theme_override
            .clone()
            .unwrap_or_else(|| self.driver.theme(self.window))
    }
    /// Current title.
    pub fn title(&self) -> String {
        self.app().title(self.window)
    }
    /// Current model.
    pub fn app(&self) -> &A {
        self.driver.app()
    }
    /// Reconciled interaction state.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }
    /// Latest successful layout.
    pub fn layout_node(&self) -> Option<&LayoutNode> {
        self.layout.as_ref()
    }
    /// Producer endpoint for external events.
    pub fn sender(&self) -> MailboxSender<A::Message> {
        self.driver.sender()
    }
    /// Registers a coalesced platform wake callback, callable from worker threads.
    pub fn set_wake_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        self.driver.mailbox().set_wake_hook(hook);
    }
    /// Schedules work using this application's executor and clock.
    pub fn submit_task(&mut self, task: Task<A::Message>) {
        self.driver.submit_task(task);
    }
    /// Earliest required frame, including deferred mailbox work and virtual timers.
    pub fn redraw_request(&self) -> RedrawRequest {
        if self.driver.has_pending_work()
            || self.paint_pending.get()
            || self.tree.invalidation().any()
            || self.tree.needs_tick()
        {
            RedrawRequest::NextFrame
        } else {
            self.driver
                .next_deadline()
                .map_or(RedrawRequest::None, RedrawRequest::At)
        }
    }
    fn updated(&mut self, count: usize) -> usize {
        if count > 0 {
            self.tree.mark_dirty(Invalidation::ALL);
        }
        count
    }
    /// Processes one bounded turn.
    pub fn step(&mut self) -> usize {
        let n = self.driver.step();
        self.updated(n)
    }
    /// Blocks until a mailbox wake or timeout and runs one bounded turn.
    pub fn wait_and_step(&mut self, timeout: Duration) -> usize {
        let n = self.driver.wait_and_step(timeout);
        self.updated(n)
    }
    /// Advances virtual timers and delivers one elapsed-time frame to active animations.
    pub fn advance_time(&mut self, delta: Duration) -> usize {
        let before = self.driver.now();
        let n = self.driver.advance_time(delta);
        self.updated(n);
        let elapsed = self.driver.now().saturating_duration_since(before);
        if self.tree.needs_tick() && !elapsed.is_zero() {
            self.dispatch(&Event::Tick {
                dt_ms: elapsed.as_secs_f32() * 1000.,
            });
        }
        n
    }
    fn context<'a>(&self, theme: &'a Theme) -> UiContext<'a> {
        UiContext {
            theme,
            focused: self.focus.focused(),
            scale_factor: self.scale,
            compact: self.compact,
            focus_visible: self.focus_visible,
        }
    }
    fn prepare(&mut self, bounds: Rect, scale: f32, compact: bool) -> Result<(), Error> {
        let dirty = self.tree.invalidation();
        if self.layout.is_some()
            && bounds == self.bounds
            && self.scale == scale
            && self.compact == compact
            && !dirty.view
            && !dirty.layout
        {
            self.tree.clear_subtree();
            self.paint_pending.set(true);
            return Ok(());
        }
        let theme = self.theme();
        let ctx = UiContext {
            theme: &theme,
            focused: self.focus.focused(),
            scale_factor: scale,
            compact,
            focus_visible: self.focus_visible,
        };
        let view = self.driver.app().view(self.window);
        self.tree.reconcile(&view)?;
        let mut layout = view.layout(&mut self.tree, Constraints::tight(bounds.size()), &ctx)?;
        let mut focus = FocusManager::new();
        register(&mut layout, bounds.x, bounds.y, &mut focus);
        if let Some(id) = ctx.focused {
            focus.focus(id);
        }
        self.focus = focus;
        self.bounds = bounds;
        self.scale = scale;
        self.compact = compact;
        self.layout = Some(layout);
        self.tree.clear_subtree();
        self.paint_pending.set(true);
        Ok(())
    }
    fn refresh_layout(&mut self) {
        let flags = self.tree.invalidation();
        if self.layout.is_some()
            && (flags.view || flags.layout)
            && self.prepare(self.bounds, self.scale, self.compact).is_err()
        {
            self.layout = None;
        }
    }
    /// Routes input through subscriptions and the reconciled root, then processes one turn.
    pub fn dispatch(&mut self, event: &Event) -> EventResponse {
        self.driver.dispatch_event(event);
        self.refresh_layout();
        let before = self.focus.focused();
        let mut tab = false;
        match event {
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
            } => {
                self.focus_visible = true;
                tab = if modifiers.shift {
                    self.focus.tab_prev()
                } else {
                    self.focus.tab_next()
                }
                .is_some();
            }
            Event::FocusLost => self.focus.blur(),
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                self.focus_visible = false;
                if let Some(id) = self.layout.as_ref().and_then(|l| hit(l, *pos)) {
                    self.focus.focus(id);
                } else {
                    self.focus.blur();
                }
            }
            _ => {}
        }
        let mut messages = Vec::new();
        let mut captured = tab;
        if !tab {
            if let Some(layout) = self.layout.as_ref() {
                let theme = self.theme();
                let ctx = self.context(&theme);
                captured = self
                    .driver
                    .app()
                    .view(self.window)
                    .event(&mut self.tree, layout, event, &ctx, &mut messages)
                    .is_captured();
            }
        }
        for msg in messages {
            self.driver.send(msg);
        }
        self.step();
        // A new view may start or retire animations. Report this on the same event.
        self.refresh_layout();
        let focused = self.focus.focused();
        if captured || before != focused {
            self.tree.mark_dirty(Invalidation::PAINT);
        }
        EventResponse {
            handled: captured,
            needs_repaint: self.tree.invalidation().any() || self.paint_pending.get(),
            request_focus: focused.is_some() && before != focused,
            release_focus: before.is_some() && focused.is_none(),
            request_tick: self.tree.needs_tick() || self.driver.has_pending_work(),
            ..EventResponse::IGNORED
        }
    }
    /// Snapshot of the latest layout as an accessibility tree.
    pub fn accessibility_tree(&self) -> Option<crate::AccessibilityTree> {
        let layout = self.layout.as_ref()?;
        Some(crate::AccessibilityTree::from_layout(
            layout,
            self.focus.focused(),
        ))
    }
    /// Performs an assistive-technology action on node `target` by replaying the equivalent
    /// pointer or keyboard input through [`Self::dispatch`]: `Press` clicks the node's center;
    /// `Increment`, `Decrement`, `Expand` and `Collapse` focus the node and send the matching
    /// arrow key; `Focus` moves keyboard focus. Unknown ids and other actions are ignored.
    pub fn perform_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
    ) -> EventResponse {
        use crate::{
            AccessAction,
            event::{Modifiers, MouseButton},
        };
        self.refresh_layout();
        let Some(center) = self
            .accessibility_tree()
            .and_then(|t| t.find(target).map(|n| n.bounds.center()))
        else {
            return EventResponse::IGNORED;
        };
        let modifiers = Modifiers::default();
        match action {
            AccessAction::Focus => {
                self.focus_visible = true;
                self.focus.focus(target);
                self.tree.mark_dirty(Invalidation::PAINT);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            AccessAction::Press => {
                let button = MouseButton::Left;
                let down = self.dispatch(&Event::PointerDown {
                    pos: center,
                    button,
                    modifiers,
                });
                let up = self.dispatch(&Event::PointerUp {
                    pos: center,
                    button,
                    modifiers,
                });
                down.merge(up)
            }
            other => match crate::keyboard_equivalent(other) {
                Some(key) => {
                    self.focus.focus(target);
                    self.dispatch(&Event::KeyDown { key, modifiers })
                }
                None => EventResponse::IGNORED,
            },
        }
    }
    fn draw(&self, canvas: &mut Canvas) {
        if let Some(layout) = &self.layout {
            let theme = self.theme();
            self.app()
                .view(self.window)
                .draw(&self.tree, layout, canvas, &self.context(&theme));
        }
    }
    /// Records the canvas-based declarative view as a full-resolution owned scene layer.
    pub fn scene(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        compact: bool,
    ) -> Result<Scene, Error> {
        self.step();
        let bounds = Rect::new(0., 0., width as f32, height as f32);
        let mut source = surface(bounds, scale)?;
        self.prepare(bounds, scale, compact)?;
        let bg = self.theme().palette.bg;
        let mut canvas = source.pixmap.canvas();
        canvas.clear(bg);
        self.draw(&mut canvas);
        let p = source.pixmap;
        let image =
            ImageData::new(p.width, p.height, p.data).ok_or(RenderError::InvalidSurfaceSize)?;
        let mut scene = SceneBuilder::with_background(bg);
        scene.image(ImagePrim::new(
            bounds,
            CornerRadii::all(0.),
            1.,
            image.into(),
        ));
        self.paint_pending.set(false);
        Ok(scene.finish())
    }
    /// Builds and presents an offscreen CPU frame at the requested logical dimensions.
    pub fn render(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        compact: bool,
    ) -> Result<Pixmap, Error> {
        let scene = self.scene(width, height, scale, compact)?;
        let mut target = surface(self.bounds, scale)?;
        let mut renderer = CpuRenderer::new();
        renderer.render(&mut target, &scene, &Damage::Full)?;
        renderer.present(&mut target)?;
        Ok(target.pixmap)
    }
}
fn surface(bounds: Rect, scale: f32) -> Result<CpuSurface, RenderError> {
    let size = PhysicalSize::new(
        (bounds.width * scale).round() as u32,
        (bounds.height * scale).round() as u32,
    );
    CpuSurface::from_physical(size, scale)
}
fn register(node: &mut LayoutNode, x: f32, y: f32, focus: &mut FocusManager) {
    node.bounds.x += x;
    node.bounds.y += y;
    if let Some(content) = &mut node.content_bounds {
        content.x += x;
        content.y += y;
    }
    if node.interactive {
        focus.register(FocusableEntry {
            id: node.id,
            enabled: true,
            scope: None,
        });
    }
    for child in &mut node.children {
        register(child, x, y, focus);
    }
}
fn hit(node: &LayoutNode, pos: Point) -> Option<WidgetId> {
    if !node.bounds.contains_half_open(pos) {
        return None;
    }
    node.children
        .iter()
        .rev()
        .find_map(|child| hit(child, pos))
        .or_else(|| node.interactive.then_some(node.id))
}
impl<A: Application> Widget for ApplicationHost<A> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext) -> Size {
        c.constrain(self.app().view(self.window).size())
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext) -> LayoutNode {
        self.step();
        if let Err(error) = self.prepare(bounds, ctx.scale_factor, ctx.compact) {
            self.layout = None;
            return LayoutNode::new(self.id, error.to_string(), WidgetRole::Container, bounds);
        }
        self.layout.clone().unwrap_or_else(|| {
            LayoutNode::new(self.id, "Application", WidgetRole::Container, bounds)
        })
    }
    fn paint(&self, c: &mut Canvas, _: &UiContext) {
        self.draw(c);
        self.paint_pending.set(false);
    }
    fn handle_event(&mut self, e: &Event, _: &UiContext) -> EventResponse {
        self.dispatch(e)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        _: &UiContext,
    ) -> EventResponse {
        self.perform_accessibility_action(target, action)
    }
}
