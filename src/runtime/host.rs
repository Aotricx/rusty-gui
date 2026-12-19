//! Window-local application bridge. Only persistent state and owned geometry
//! cross a pass boundary, never references into the application model.
use super::{Application, MailboxSender, RuntimeDriver, Task};
use crate::{
    core::{Invalidation, RedrawRequest, WindowId},
    error::{Error, RenderError},
    event::{Event, EventResponse, Key},
    geometry::{Constraints, Point, Rect, Size},
    input::{
        ActionId, DispatchOutcome, FocusManager, FocusNode, FocusPath, FocusableEntry, KeyBindings,
        KeyContext, KeyDispatcher, Keystroke,
    },
    layout::{LayoutNode, WidgetRole},
    paint::{Canvas, Pixmap},
    renderer::{CpuRenderer, CpuSurface, PhysicalSize, Renderer},
    scene::{Damage, Scene, SceneBuilder},
    theme::Theme,
    tree::{
        Tree, WidgetOperation,
        reuse::{self, ModeGuard, ReuseMode, ReuseStats},
    },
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
    keys: Option<KeyDispatcher>,
    reuse_enabled: bool,
    bypass_reuse: Cell<bool>,
    reuse_total: Cell<ReuseStats>,
    reuse_frame_mark: Cell<ReuseStats>,
    reuse_frame: Cell<ReuseStats>,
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
            keys: None,
            reuse_enabled: true,
            bypass_reuse: Cell::new(false),
            reuse_total: Cell::new(ReuseStats::default()),
            reuse_frame_mark: Cell::new(ReuseStats::default()),
            reuse_frame: Cell::new(ReuseStats::default()),
        }
    }
    /// Enables or disables reuse of unchanged [`Lazy`](crate::widgets::Lazy) subtrees
    /// (enabled by default). Disabled hosts reconcile, lay out and paint everything every
    /// frame; this is the reference behaviour the randomized differential tests compare to.
    pub fn set_frame_reuse(&mut self, enabled: bool) {
        self.reuse_enabled = enabled;
    }
    /// Whether unchanged subtrees are reused.
    #[must_use]
    pub fn frame_reuse(&self) -> bool {
        self.reuse_enabled
    }
    /// Forces a full redraw: the next reconcile/layout/paint ignores every subtree cache
    /// (and refreshes it). Use after external changes the framework cannot observe.
    pub fn refresh(&mut self) {
        self.bypass_reuse.set(true);
        self.tree.mark_dirty(Invalidation::ALL);
    }
    /// Cumulative reuse counters of this window.
    #[must_use]
    pub fn reuse_stats(&self) -> ReuseStats {
        self.reuse_total.get()
    }
    /// Reuse counters accumulated between the two most recent [`Self::scene`] calls
    /// (reconcile and layout work done by events in between is included).
    #[must_use]
    pub fn last_frame_reuse_stats(&self) -> ReuseStats {
        self.reuse_frame.get()
    }
    fn reuse_begin(&self) -> (ModeGuard, ReuseStats) {
        let guard = ModeGuard::enter(ReuseMode {
            enabled: self.reuse_enabled,
            bypass: self.bypass_reuse.get(),
        });
        (guard, reuse::stats())
    }
    fn reuse_end(&self, (guard, before): (ModeGuard, ReuseStats)) {
        drop(guard);
        let delta = reuse::stats().since(before);
        self.reuse_total.set(self.reuse_total.get().plus(delta));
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
    /// Widget currently holding keyboard focus.
    #[must_use]
    pub fn focused(&self) -> Option<WidgetId> {
        self.focus.focused()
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
            let timers = self
                .driver
                .next_deadline()
                .map_or(RedrawRequest::None, RedrawRequest::At);
            match self.keys.as_ref().and_then(KeyDispatcher::deadline) {
                Some(at) => timers.merge(RedrawRequest::At(at)),
                None => timers,
            }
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
        self.flush_expired_keys();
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
        let scope = self.reuse_begin();
        let result = self.prepare_pass(bounds, scale, compact);
        self.reuse_end(scope);
        result
    }
    fn prepare_pass(&mut self, bounds: Rect, scale: f32, compact: bool) -> Result<(), Error> {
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
    /// Installs key bindings. Key presses are then resolved against the context stack of the
    /// [`KeyScope`](crate::widgets::KeyScope)s above the focused widget before the focused
    /// widget sees them, using the runtime clock for sequence timeouts. Without bindings the
    /// host behaves exactly as before.
    pub fn set_keybindings(&mut self, bindings: KeyBindings) {
        self.keys = Some(KeyDispatcher::with_clock(
            bindings,
            self.driver.shared_clock(),
        ));
    }
    /// Removes installed key bindings, abandoning any pending sequence.
    pub fn clear_keybindings(&mut self) {
        self.keys = None;
    }
    /// Installed key bindings.
    pub fn keybindings(&self) -> Option<&KeyBindings> {
        self.keys.as_ref().map(KeyDispatcher::bindings)
    }
    /// Key scopes from the root to the focused widget (or the root when nothing is focused),
    /// with the actions each declares.
    pub fn focus_path(&mut self) -> FocusPath {
        self.refresh_layout();
        let Some(layout) = self.layout.as_ref() else {
            return FocusPath::new();
        };
        let mut chain = Vec::new();
        let found = self
            .focus
            .focused()
            .is_some_and(|id| ancestors(layout, id, &mut chain));
        if !found {
            chain = vec![layout.id];
        }
        let mut collect = ScopeCollector::default();
        self.driver
            .app()
            .view(self.window)
            .operate(&mut self.tree, layout, &mut collect);
        let mut path = FocusPath::new();
        for id in chain {
            if let Some(node) = collect.scopes.iter().find(|n| n.id == Some(id)) {
                path.push(node.clone());
            }
        }
        path
    }
    /// Whether the focused widget's scope chain handles `action` (for enabling menu items).
    pub fn is_action_available(&mut self, action: ActionId) -> bool {
        self.focus_path().is_action_available(action)
    }
    /// All actions handled along the focus path, leaf-first (for menus and command palettes).
    pub fn available_actions(&mut self) -> Vec<ActionId> {
        self.focus_path().available_actions()
    }
    /// Display label (`⌘K ⌘S` / `Ctrl+K Ctrl+S`) of the best binding for `action` at the
    /// current focus.
    pub fn shortcut_label(&mut self, action: ActionId) -> Option<String> {
        let stack = self.focus_path().contexts();
        self.keys
            .as_ref()?
            .bindings()
            .shortcut_label(action, &stack)
    }
    fn flush_expired_keys(&mut self) {
        let Some(keys) = self.keys.as_mut() else {
            return;
        };
        for k in keys.poll() {
            self.dispatch_inner(&Event::KeyDown {
                key: k.key,
                modifiers: k.modifiers,
            });
        }
    }
    /// Resolves a key press through the keymap. `None` means keys are not installed or the
    /// event is not a key press.
    fn dispatch_key(&mut self, event: &Event) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers } = event else {
            if matches!(event, Event::PointerDown { .. } | Event::FocusLost) {
                if let Some(keys) = self.keys.as_mut() {
                    keys.cancel();
                }
            }
            return None;
        };
        self.keys.as_ref()?;
        let keystroke = Keystroke::from_event(*key, *modifiers)?;
        let path = self.focus_path();
        let stack = path.contexts();
        let result = self.keys.as_mut()?.dispatch(keystroke, &stack);
        let mut response = EventResponse::IGNORED;
        for k in &result.replay {
            // The current key of an unhandled result is the final replay entry.
            let replayed = Event::KeyDown {
                key: k.key,
                modifiers: k.modifiers,
            };
            response = response.merge(self.dispatch_inner(&replayed));
        }
        match result.outcome {
            DispatchOutcome::Unhandled => Some(response),
            DispatchOutcome::Pending => Some(EventResponse {
                handled: true,
                ..response
            }),
            DispatchOutcome::Matched(action) => {
                let mut messages = Vec::new();
                let delivered = {
                    let view = self.driver.app().view(self.window);
                    path.handlers_for(action).into_iter().any(|target| {
                        view.invoke_action(&mut self.tree, target, action, &mut messages)
                    })
                };
                if !delivered {
                    return Some(response.merge(self.dispatch_inner(event)));
                }
                for msg in messages {
                    self.driver.send(msg);
                }
                self.step();
                self.refresh_layout();
                self.tree.mark_dirty(Invalidation::PAINT);
                Some(response.merge(EventResponse {
                    handled: true,
                    needs_repaint: true,
                    request_tick: self.tree.needs_tick() || self.driver.has_pending_work(),
                    ..EventResponse::IGNORED
                }))
            }
        }
    }
    /// Routes input through key bindings (when installed), subscriptions and the reconciled
    /// root, then processes one turn.
    pub fn dispatch(&mut self, event: &Event) -> EventResponse {
        match self.dispatch_key(event) {
            Some(response) => response,
            None => self.dispatch_inner(event),
        }
    }
    fn dispatch_inner(&mut self, event: &Event) -> EventResponse {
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
        let scope = self.reuse_begin();
        self.draw_pass(canvas);
        self.reuse_end(scope);
    }
    fn draw_pass(&self, canvas: &mut Canvas) {
        if let Some(layout) = &self.layout {
            let theme = self.theme();
            self.app()
                .view(self.window)
                .draw(&self.tree, layout, canvas, &self.context(&theme));
        }
    }
    /// Records the canvas-based declarative view as an owned scene of real primitives
    /// (quads, shadows, text runs, lines, circles and images).
    pub fn scene(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        compact: bool,
    ) -> Result<Scene, Error> {
        self.step();
        let bounds = Rect::new(0., 0., width as f32, height as f32);
        // Fail early on unusable surface sizes exactly as the CPU render target would.
        let size = PhysicalSize::new(
            (bounds.width * scale).round() as u32,
            (bounds.height * scale).round() as u32,
        );
        if size.is_empty() {
            return Err(RenderError::InvalidSurfaceSize.into());
        }
        self.prepare(bounds, scale, compact)?;
        let bg = self.theme().palette.bg;
        let mut scene = SceneBuilder::with_background(bg);
        {
            let mut canvas = Canvas::record(&mut scene, width as f32, height as f32);
            self.draw(&mut canvas);
        }
        self.paint_pending.set(false);
        self.bypass_reuse.set(false);
        let total = self.reuse_total.get();
        self.reuse_frame
            .set(total.since(self.reuse_frame_mark.replace(total)));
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
/// Collects layout ids from the root down to `target`; false (and unchanged) when absent.
fn ancestors(node: &LayoutNode, target: WidgetId, chain: &mut Vec<WidgetId>) -> bool {
    chain.push(node.id);
    if node.id == target || node.children.iter().any(|c| ancestors(c, target, chain)) {
        return true;
    }
    chain.pop();
    false
}
#[derive(Default)]
struct ScopeCollector {
    scopes: Vec<FocusNode>,
}
impl WidgetOperation for ScopeCollector {
    fn key_scope(&mut self, id: WidgetId, context: &KeyContext, actions: &[ActionId]) {
        self.scopes.push(FocusNode {
            id: Some(id),
            context: context.clone(),
            actions: actions.to_vec(),
        });
    }
    fn is_read_only(&self) -> bool {
        true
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
        self.bypass_reuse.set(false);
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
