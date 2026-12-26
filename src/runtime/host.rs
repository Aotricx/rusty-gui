//! Window-local application bridge. Only persistent state and owned geometry
//! cross a pass boundary, never references into the application model.
use super::{Application, KeyHandling, MailboxSender, RuntimeDriver, Task};
use crate::devtools::{
    self, FrameTimes, Inspector, InspectorReport, OverlaySnapshot, inspector as inspect, overlay,
    panel::IdPool,
};
use crate::runtime::Instant;
use crate::{
    core::{Invalidation, RedrawRequest, WindowId},
    error::{Error, RenderError},
    event::{Event, EventResponse, Key},
    geometry::{Constraints, Point, Rect, Size},
    input::{
        ActionId, DispatchOutcome, FocusManager, FocusNode, FocusPath, FocusableEntry,
        GestureConfig, GestureRecognizer, KeyBindings, KeyContext, KeyDispatcher, Keystroke,
    },
    layout::{LayoutNode, WidgetRole},
    paint::{Canvas, Pixmap},
    renderer::{CpuRenderer, CpuSurface, PhysicalSize, Renderer},
    scene::{Damage, Scene, SceneBuilder},
    theme::Theme,
    tree::{
        Tree, WidgetOperation,
        reuse::{
            self, ModeGuard, ReuseMismatch, ReuseMode, ReuseStats, SubtreeTrace, Surroundings,
        },
    },
    widget::{UiContext, Widget, WidgetId},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::Duration,
};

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
    /// What the layout was made for, besides its size.
    around: Option<Surroundings>,
    paint_pending: Cell<bool>,
    theme_override: Option<Theme>,
    inherited_reduction: bool,
    keys: Option<KeyDispatcher>,
    swallow_text: Option<char>,
    /// Text swallowed for keys of an unfinished sequence, typed if the sequence is abandoned.
    held_text: Vec<(char, String)>,
    /// Focus to give back when the window is focused again.
    blurred_focus: Option<WidgetId>,
    gestures: GestureRecognizer,
    trap_return: Option<WidgetId>,
    reuse_enabled: bool,
    bypass_reuse: Cell<bool>,
    reuse_total: Cell<ReuseStats>,
    reuse_frame_mark: Cell<ReuseStats>,
    reuse_frame: Cell<ReuseStats>,
    reuse_verify: bool,
    mismatches: RefCell<Vec<ReuseMismatch>>,
    trace_map: RefCell<HashMap<WidgetId, SubtreeTrace>>,
    overlay_on: bool,
    overlay_ids: IdPool,
    frame_times: RefCell<FrameTimes>,
    scene_counts: Cell<(Option<usize>, Option<usize>)>,
    inspector: Inspector,
    inspector_panel_ids: IdPool,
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
            around: None,
            paint_pending: Cell::new(true),
            theme_override: None,
            inherited_reduction: false,
            keys: None,
            swallow_text: None,
            held_text: Vec::new(),
            blurred_focus: None,
            gestures: GestureRecognizer::default(),
            trap_return: None,
            reuse_enabled: true,
            bypass_reuse: Cell::new(false),
            reuse_total: Cell::new(ReuseStats::default()),
            reuse_frame_mark: Cell::new(ReuseStats::default()),
            reuse_frame: Cell::new(ReuseStats::default()),
            reuse_verify: false,
            mismatches: RefCell::new(Vec::new()),
            trace_map: RefCell::new(HashMap::new()),
            overlay_on: false,
            overlay_ids: IdPool::default(),
            frame_times: RefCell::new(FrameTimes::default()),
            scene_counts: Cell::new((None, None)),
            inspector: Inspector::default(),
            inspector_panel_ids: IdPool::default(),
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
            verify: self.reuse_verify,
            trace: self.inspector.active || self.reuse_verify,
        });
        (guard, reuse::stats())
    }
    fn reuse_end(&self, (guard, before): (ModeGuard, ReuseStats)) {
        drop(guard);
        let found = reuse::take_mismatches();
        if !found.is_empty() {
            self.mismatches.borrow_mut().extend(found);
        }
        let traces = reuse::take_trace();
        if !traces.is_empty() {
            let mut map = self.trace_map.borrow_mut();
            for t in traces {
                let entry = map.entry(t.id).or_insert(t);
                if t.layout_reused.is_some() {
                    entry.layout_reused = t.layout_reused;
                }
                if t.paint_reused.is_some() {
                    entry.paint_reused = t.paint_reused;
                    entry.moved = t.moved;
                }
            }
        }
        let delta = reuse::stats().since(before);
        self.reuse_total.set(self.reuse_total.get().plus(delta));
    }
    /// Turns on verification of reused subtrees (debug aid, off by default). While on, a
    /// `Lazy` subtree never skips work: layout, paint, tree operations and focus
    /// registrations are recomputed, compared with what reuse would have served and any
    /// difference is recorded (see [`Self::take_reuse_mismatches`]). A mismatch means a widget
    /// changed appearance without `mark_dirty`, a tick request or a captured event.
    pub fn set_reuse_verification(&mut self, enabled: bool) {
        self.reuse_verify = enabled;
        if enabled {
            self.bypass_reuse.set(false);
            self.tree.mark_dirty(Invalidation::ALL);
        }
    }
    /// Whether reuse verification is on.
    #[must_use]
    pub fn reuse_verification(&self) -> bool {
        self.reuse_verify
    }
    /// Drains the mismatches found by reuse verification.
    pub fn take_reuse_mismatches(&mut self) -> Vec<ReuseMismatch> {
        std::mem::take(&mut *self.mismatches.borrow_mut())
    }
    /// Shows or hides the debug overlay (frame time percentiles, scene size, reuse counters).
    /// Painted into the scene after the frame; it never invalidates layout or reuse.
    pub fn set_debug_overlay(&mut self, on: bool) {
        self.overlay_on = on;
        self.paint_pending.set(true);
    }
    /// Whether the debug overlay is shown.
    #[must_use]
    pub fn debug_overlay(&self) -> bool {
        self.overlay_on
    }
    /// Flips the debug overlay.
    pub fn toggle_debug_overlay(&mut self) {
        self.set_debug_overlay(!self.overlay_on);
    }
    /// Starts or stops the inspector. While active, pointer events pick elements instead of
    /// reaching the application, and the arrow keys / `Escape` walk and leave the inspector.
    pub fn set_inspector(&mut self, on: bool) {
        self.inspector.active = on;
        if !on {
            self.inspector.hovered = None;
            self.inspector.selected = None;
        }
        self.paint_pending.set(true);
    }
    /// Flips the inspector.
    pub fn toggle_inspector(&mut self) {
        self.set_inspector(!self.inspector.active);
    }
    /// Inspector picking state.
    #[must_use]
    pub fn inspector(&self) -> &Inspector {
        &self.inspector
    }
    /// Selects the inspected element programmatically.
    pub fn inspect(&mut self, id: Option<WidgetId>) {
        self.inspector.selected = id;
        self.paint_pending.set(true);
    }
    /// Everything the inspector shows about its target (selection, else hover).
    #[must_use]
    pub fn inspector_report(&self) -> Option<InspectorReport> {
        if !self.inspector.active {
            return None;
        }
        let target = self.inspector.selected.or(self.inspector.hovered)?;
        let layout = self.layout.as_ref()?;
        let trace = self.trace_map.borrow();
        let scope = inspect::Scope {
            viewport: self.bounds,
            compact: self.compact,
            focused: self.focus.focused(),
            tree: &self.tree,
            trace: &trace,
            reuse_enabled: self.reuse_enabled,
        };
        inspect::report(layout, target, &scope)
    }
    /// Rolling frame-time window feeding the overlay.
    #[must_use]
    pub fn frame_times(&self) -> FrameTimes {
        self.frame_times.borrow().clone()
    }
    /// Installs the [`devtools::default_bindings`] next to any existing key bindings.
    pub fn install_devtools_bindings(&mut self) {
        let extra = devtools::default_bindings();
        match self.keys.as_mut() {
            Some(keys) => keys.bindings_mut().extend(&extra),
            None => self.set_keybindings(extra),
        }
    }
    fn overlay_snapshot(&self) -> OverlaySnapshot {
        let (primitives, draw_calls) = self.scene_counts.get();
        OverlaySnapshot::new(
            &self.frame_times.borrow(),
            primitives,
            draw_calls,
            self.reuse_frame.get(),
        )
    }
    /// Layout nodes of the visible developer-tool panels (overlay, inspector), in window
    /// coordinates, so probes and the accessibility tree can see them.
    #[must_use]
    pub fn devtools_layout(&self) -> Vec<LayoutNode> {
        let mut out = Vec::new();
        if !self.overlay_on && !self.inspector.active {
            return out;
        }
        let theme = self.theme();
        let area = Rect::new(0., 0., self.bounds.width, self.bounds.height);
        let inspector = self.inspector.active.then(|| {
            inspect::layout(
                &theme,
                area,
                self.inspector_report().as_ref(),
                &self.inspector_panel_ids,
            )
        });
        if self.overlay_on {
            out.push(overlay::layout(
                &theme,
                area,
                &self.overlay_snapshot(),
                inspector.as_ref().map(|n| n.bounds),
                &self.overlay_ids,
            ));
        }
        out.extend(inspector);
        out
    }
    /// Paints the enabled developer tools on top of everything already on `canvas`.
    fn draw_devtools(&self, canvas: &mut Canvas) {
        if !self.overlay_on && !self.inspector.active {
            return;
        }
        let theme = self.theme();
        let nodes = self.devtools_layout();
        let mut nodes = nodes.iter();
        if self.overlay_on {
            if let Some(node) = nodes.next() {
                crate::devtools::panel::paint(canvas, &theme, node);
            }
        }
        if self.inspector.active {
            let report = self.inspector_report();
            let hovered = self.inspector.hovered.and_then(|id| {
                let rect = inspect::node_bounds(self.layout.as_ref()?, id)?;
                Some((rect, report.as_ref().is_none_or(|r| r.id != id)))
            });
            if let Some(node) = nodes.next() {
                inspect::paint(canvas, &theme, hovered, report.as_ref(), node);
            }
        }
    }
    /// Handles the inspector's pointer/keyboard capture. `None` lets the event through.
    fn dispatch_inspector(&mut self, event: &Event) -> Option<EventResponse> {
        if !self.inspector.active {
            return None;
        }
        self.refresh_layout();
        let root = self.layout.as_ref()?;
        let changed = match event {
            Event::PointerMove(p) => {
                let hit = inspect::pick(root, *p);
                (std::mem::replace(&mut self.inspector.hovered, hit) != hit).then_some(())
            }
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                self.inspector.selected = inspect::pick(root, *pos);
                Some(())
            }
            Event::PointerUp { .. } | Event::Scroll { .. } => return Some(HANDLED_ONLY),
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                if self.inspector.selected.is_some() {
                    self.inspector.selected = None;
                } else {
                    self.set_inspector(false);
                }
                Some(())
            }
            Event::KeyDown {
                key: key @ (Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight),
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.meta && !modifiers.alt => {
                let current = self.inspector.selected.or(self.inspector.hovered);
                self.inspector.selected = inspect::walk(root, current, *key);
                Some(())
            }
            _ => return None,
        };
        self.paint_pending.set(true);
        Some(if changed.is_some() {
            EventResponse::HANDLED_REPAINT
        } else {
            HANDLED_ONLY
        })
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
        let mut theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| self.driver.theme(self.window));
        theme.motion.reduced |= self.inherited_reduction;
        theme
    }
    fn inherit_motion(&mut self, ctx: &UiContext<'_>) {
        if self.inherited_reduction != ctx.theme.motion.reduced {
            self.inherited_reduction = ctx.theme.motion.reduced;
            self.gestures
                .set_reduced_motion(self.theme().motion.reduced);
            self.refresh();
        }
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
            || self.gestures.needs_tick()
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
        let n = self.updated(n);
        self.flush_expired_keys();
        n
    }
    /// Blocks until a mailbox wake or timeout and runs one bounded turn.
    pub fn wait_and_step(&mut self, timeout: Duration) -> usize {
        let n = self.driver.wait_and_step(timeout);
        let n = self.updated(n);
        self.flush_expired_keys();
        n
    }
    /// Advances virtual timers and delivers one elapsed-time frame to active animations.
    pub fn advance_time(&mut self, delta: Duration) -> usize {
        let before = self.driver.now();
        let n = self.driver.advance_time(delta);
        self.updated(n);
        self.flush_expired_keys();
        self.gesture_tick();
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
        let around = Surroundings::now(scale, compact);
        if self.layout.is_some()
            && bounds == self.bounds
            && self.around == Some(around)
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
        reuse::splice_clear();
        let mut layout = view.layout(&mut self.tree, Constraints::tight(bounds.size()), &ctx)?;
        let mut focus = FocusManager::new();
        let mut traps = Vec::new();
        register(
            &mut layout,
            bounds.x,
            bounds.y,
            &mut focus,
            RegisterScope::default(),
            &mut traps,
        );
        for trap in &traps {
            focus.enter_scope_quiet(*trap);
        }
        focus.inherit_group_stops(&self.focus);
        if let Some(id) = ctx.focused {
            focus.focus(id);
        }
        if traps.is_empty() {
            // A closed trap returns focus to the control that was focused before it opened.
            if let Some(id) = self.trap_return.take() {
                if focus.focused().is_none() {
                    focus.focus(id);
                }
            }
        } else if focus.focused().is_none() {
            // A newly opened trap takes focus.
            if let Some(previous) = ctx.focused {
                self.trap_return.get_or_insert(previous);
            }
            focus.tab_next();
        }
        self.focus = focus;
        self.bounds = bounds;
        self.scale = scale;
        self.compact = compact;
        self.around = Some(around);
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
        let scope = self.reuse_begin();
        self.driver
            .app()
            .view(self.window)
            .operate(&mut self.tree, layout, &mut collect);
        self.reuse_end(scope);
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
        let expired = keys.poll();
        if expired.is_empty() {
            return;
        }
        for k in expired {
            // Subscriptions already saw this press when it was first consumed as pending.
            self.dispatch_inner(
                &Event::KeyDown {
                    keypad: false,
                    key: k.key,
                    modifiers: k.modifiers,
                },
                false,
            );
            self.replay_text(&k);
        }
        self.held_text.clear();
    }
    fn keys_pending(&self) -> bool {
        self.keys
            .as_ref()
            .and_then(KeyDispatcher::deadline)
            .is_some()
    }
    /// Types what an abandoned printable key would have typed. A host that sends no text for a
    /// consumed key press gets the key's own character.
    fn replay_text(&mut self, k: &Keystroke) -> EventResponse {
        let Key::Character(c) = k.key else {
            return EventResponse::IGNORED;
        };
        if k.modifiers.ctrl || k.modifiers.alt || k.modifiers.meta {
            return EventResponse::IGNORED;
        }
        let held = self
            .held_text
            .iter()
            .position(|(h, _)| h.to_lowercase().eq(c.to_lowercase()))
            .map(|i| self.held_text.remove(i).1);
        let text = held.unwrap_or_else(|| {
            if k.modifiers.shift {
                c.to_uppercase().collect()
            } else {
                c.to_string()
            }
        });
        self.dispatch_inner(&Event::TextInput(text), true)
    }
    /// Resolves a key press through the keymap. `None` means keys are not installed or the
    /// event is not a key press.
    fn dispatch_key(&mut self, event: &Event) -> Option<EventResponse> {
        let Event::KeyDown {
            key,
            modifiers,
            keypad,
        } = event
        else {
            if matches!(event, Event::PointerDown { .. } | Event::FocusLost) {
                if let Some(keys) = self.keys.as_mut() {
                    keys.cancel();
                }
                self.held_text.clear();
            }
            return None;
        };
        self.keys.as_ref()?;
        let keystroke = Keystroke::from_event(*key, *modifiers)?;
        let path = self.focus_path();
        let stack = path.contexts();
        let result = self.keys.as_mut()?.dispatch(keystroke, &stack);
        let mut response = EventResponse::IGNORED;
        let unhandled = result.outcome == DispatchOutcome::Unhandled;
        for (i, k) in result.replay.iter().enumerate() {
            // The current key of an unhandled result is the final replay entry; earlier
            // entries were already shown to subscriptions as consumed pending keys.
            let current = unhandled && i + 1 == result.replay.len();
            let replayed = Event::KeyDown {
                keypad: current && *keypad,
                key: k.key,
                modifiers: k.modifiers,
            };
            response = response.merge(self.dispatch_inner(&replayed, current));
            // The platform still sends the current key's text itself.
            if !current {
                response = response.merge(self.replay_text(k));
            }
        }
        if result.outcome != DispatchOutcome::Pending {
            self.held_text.clear();
        }
        match result.outcome {
            DispatchOutcome::Unhandled => Some(response),
            DispatchOutcome::Pending => {
                self.driver
                    .dispatch_event_with(event, KeyHandling::ConsumedByBinding);
                self.step();
                self.suppress_text(*key);
                Some(EventResponse {
                    handled: true,
                    // Ticks run the sequence timeout.
                    request_tick: true,
                    ..response
                })
            }
            DispatchOutcome::Matched(action)
                if action == devtools::TOGGLE_DEBUG_OVERLAY
                    || action == devtools::TOGGLE_INSPECTOR =>
            {
                if action == devtools::TOGGLE_INSPECTOR {
                    self.toggle_inspector();
                } else {
                    self.toggle_debug_overlay();
                }
                Some(EventResponse::HANDLED_REPAINT)
            }
            DispatchOutcome::Matched(action) => {
                let mut messages = Vec::new();
                let delivered = {
                    let view = self.driver.app().view(self.window);
                    path.handlers_for(action).into_iter().any(|target| {
                        view.invoke_action(&mut self.tree, target, action, &mut messages)
                    })
                };
                if !delivered {
                    return Some(response.merge(self.dispatch_inner(event, true)));
                }
                self.driver
                    .dispatch_event_with(event, KeyHandling::ConsumedByBinding);
                self.suppress_text(*key);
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
    /// After a binding consumed `key`, drops the `TextInput` the platform delivers for the
    /// same physical press, so a bound printable key never also types its character.
    fn suppress_text(&mut self, key: Key) {
        self.swallow_text = printable(key);
    }
    /// Routes input through key bindings (when installed), subscriptions and the reconciled
    /// root, then processes one turn.
    pub fn dispatch(&mut self, event: &Event) -> EventResponse {
        if let Some(response) = self.dispatch_inspector(event) {
            return response;
        }
        match event {
            // A phone has recognized the gesture already. This only offers it raw.
            Event::Touch { .. } if crate::platform::portable::layered() => {
                return self.dispatch_inner(event, true);
            }
            Event::Touch { id, phase, pos } => return self.touch(*id, *phase, *pos),
            Event::Tick { .. } => {
                self.flush_expired_keys();
                let gestures = self.gesture_tick();
                let mut response = self.dispatch_inner(event, true).merge(gestures);
                response.request_tick |= self.gestures.needs_tick();
                return response;
            }
            Event::FocusLost => self.gestures.cancel(),
            _ => {}
        }
        match event {
            Event::TextInput(text) => {
                if let Some(c) = self.swallow_text.take() {
                    let mut chars = text.chars();
                    let same = matches!((chars.next(), chars.next()),
                        (Some(t), None) if t.to_lowercase().eq(c.to_lowercase()));
                    if same {
                        if self.keys_pending() {
                            self.held_text.push((c, text.clone()));
                        }
                        return EventResponse {
                            handled: true,
                            ..EventResponse::IGNORED
                        };
                    }
                }
            }
            Event::KeyDown { .. }
            | Event::KeyUp { .. }
            | Event::PointerDown { .. }
            | Event::FocusLost => self.swallow_text = None,
            _ => {}
        }
        match self.dispatch_key(event) {
            Some(response) => response,
            None => self.dispatch_inner(event, true),
        }
    }
    /// Feeds one raw touch contact through the gesture recognizer and dispatches whatever it
    /// recognizes (clicks, multi-clicks, scrolls, long presses, magnify, rotate).
    fn touch(&mut self, id: u64, phase: crate::event::TouchPhase, pos: Point) -> EventResponse {
        self.gestures.set_config(GestureConfig::new(self.compact));
        self.gestures
            .set_reduced_motion(self.theme().motion.reduced);
        let events = self.gestures.touch(id, phase, pos, self.driver.now());
        let mut response = self.dispatch_gestures(events);
        response.request_tick |= self.gestures.needs_tick();
        response
    }
    /// Advances long-press and inertia timers. Reports `handled` when events were produced.
    fn gesture_tick(&mut self) -> EventResponse {
        if !self.gestures.needs_tick() {
            return EventResponse::IGNORED;
        }
        let events = self.gestures.tick(self.driver.now());
        let mut response = self.dispatch_gestures(events);
        response.request_tick |= self.gestures.needs_tick();
        response
    }
    fn dispatch_gestures(&mut self, events: Vec<Event>) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        for event in events {
            let event = self.snap_to_touch_target(event);
            let result = self.dispatch(&event);
            let claimed = result.handled;
            response = response.merge(result);
            // An unclaimed long press is the touch spelling of a secondary click.
            if let (Event::LongPress { pos }, false) = (&event, claimed) {
                response = response.merge(self.dispatch(&Event::ContextMenu { pos: *pos }));
            }
        }
        response
    }
    /// In compact (touch-first) layouts a press that misses every control but lands inside the
    /// 44px touch zone around one is aimed at that control's center.
    fn snap_to_touch_target(&mut self, event: Event) -> Event {
        let pos = match &event {
            Event::PointerDown { pos, .. }
            | Event::PointerUp { pos, .. }
            | Event::MultiClick { pos, .. }
            | Event::LongPress { pos } => *pos,
            _ => return event,
        };
        let snapped = self.touch_target_center(pos);
        match event {
            Event::PointerDown {
                button, modifiers, ..
            } => Event::PointerDown {
                pos: snapped,
                button,
                modifiers,
            },
            Event::PointerUp {
                button, modifiers, ..
            } => Event::PointerUp {
                pos: snapped,
                button,
                modifiers,
            },
            Event::MultiClick {
                button,
                count,
                modifiers,
                ..
            } => Event::MultiClick {
                pos: snapped,
                button,
                count,
                modifiers,
            },
            _ => Event::LongPress { pos: snapped },
        }
    }
    fn touch_target_center(&mut self, pos: Point) -> Point {
        if !self.compact {
            return pos;
        }
        self.refresh_layout();
        let Some(layout) = self.layout.as_ref() else {
            return pos;
        };
        touch_target(layout, pos, self.theme().control_heights.touch).unwrap_or(pos)
    }
    fn dispatch_inner(&mut self, event: &Event, notify: bool) -> EventResponse {
        if notify {
            self.driver.dispatch_event(event);
        }
        self.refresh_layout();
        let before = self.focus.focused();
        let mut tab = false;
        match event {
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => {
                self.focus_visible = true;
                tab = if modifiers.shift {
                    self.focus.tab_prev()
                } else {
                    self.focus.tab_next()
                }
                .is_some();
            }
            Event::FocusLost => {
                self.blurred_focus = self.focus.focused().or(self.blurred_focus);
                self.focus.blur();
            }
            Event::FocusGained => {
                if let Some(id) = self.blurred_focus.take() {
                    self.focus.focus(id);
                }
            }
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                self.focus_visible = false;
                self.blurred_focus = None;
                if let Some(id) = self
                    .layout
                    .as_ref()
                    .and_then(|l| hit(l, *pos))
                    .map(|n| n.id)
                {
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
            // Roving focus: arrows / Home / End the focused widget left alone move within its group.
            if !captured {
                if let Event::KeyDown { key, modifiers, .. } = event {
                    if !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.meta
                        && self.focus.group_key(*key).is_some()
                    {
                        self.focus_visible = true;
                        captured = true;
                    }
                }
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
            // A blurred window keeps its focus owner, so the outer host must not drop it.
            release_focus: before.is_some()
                && focused.is_none()
                && !matches!(event, Event::FocusLost),
            request_tick: self.tree.needs_tick()
                || self.driver.has_pending_work()
                || self.keys_pending(),
            ..EventResponse::IGNORED
        }
    }
    /// Snapshot of the latest layout as an accessibility tree.
    pub fn accessibility_tree(&self) -> Option<crate::AccessibilityTree> {
        let layout = self.accessible_layout()?;
        Some(crate::AccessibilityTree::from_layout(
            &layout,
            self.focus.focused(),
        ))
    }
    /// The latest layout with any open developer panels.
    fn accessible_layout(&self) -> Option<LayoutNode> {
        let mut layout = self.layout.clone()?;
        layout.children.extend(self.devtools_layout());
        Some(layout)
    }
    /// Performs an assistive-technology action on node `target` by replaying the equivalent
    /// pointer or keyboard input through [`Self::dispatch`]: `Press` clicks the node, scrolled
    /// into view if need be;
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
        if self
            .accessibility_tree()
            .is_none_or(|t| t.find(target).is_none())
        {
            return EventResponse::IGNORED;
        }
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
                let mut moved = EventResponse::IGNORED;
                let Some(pos) = crate::accessibility::reach::press_point(target, |scroll| {
                    if let Some(event) = scroll {
                        moved = moved.merge(self.dispatch(event));
                        self.tree.mark_dirty(Invalidation::ALL);
                        self.refresh_layout();
                    }
                    self.accessible_layout()
                }) else {
                    return moved;
                };
                let button = MouseButton::Left;
                let down = self.dispatch(&Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                });
                let up = self.dispatch(&Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                });
                moved.merge(down).merge(up)
            }
            other => match crate::keyboard_equivalent(other) {
                Some(key) => {
                    self.focus.focus(target);
                    self.dispatch(&Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers,
                    })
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
        let started = Instant::now();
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
            let mut canvas = Canvas::record_scaled(&mut scene, width as f32, height as f32, scale);
            self.draw(&mut canvas);
        }
        self.paint_pending.set(false);
        self.bypass_reuse.set(false);
        let total = self.reuse_total.get();
        self.reuse_frame
            .set(total.since(self.reuse_frame_mark.replace(total)));
        if !self.overlay_on && !self.inspector.active {
            return Ok(scene.finish());
        }
        let primitives = scene.command_count();
        if self.overlay_on {
            self.frame_times.borrow_mut().record(started.elapsed());
        }
        scene.with_layer(devtools::LAYER, |scene| {
            let mut canvas = Canvas::record_scaled(scene, width as f32, height as f32, scale);
            self.draw_devtools(&mut canvas);
        });
        let scene = scene.finish();
        if self.overlay_on {
            let base = Scene {
                commands: scene
                    .commands
                    .iter()
                    .filter(|c| c.layer != devtools::LAYER)
                    .cloned()
                    .collect(),
                clips: Vec::new(),
                transforms: Vec::new(),
                background: scene.background,
            };
            self.scene_counts
                .set((Some(primitives), Some(base.batches().len())));
        }
        Ok(scene)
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
/// The character a key press would type, if any.
fn printable(key: Key) -> Option<char> {
    match key {
        Key::Character(c) => Some(c),
        _ => None,
    }
}
fn surface(bounds: Rect, scale: f32) -> Result<CpuSurface, RenderError> {
    let size = PhysicalSize::new(
        (bounds.width * scale).round() as u32,
        (bounds.height * scale).round() as u32,
    );
    CpuSurface::from_physical(size, scale)
}
const HANDLED_ONLY: EventResponse = EventResponse {
    handled: true,
    ..EventResponse::IGNORED
};
/// Traversal context inherited while registering focusable controls.
#[derive(Clone, Copy, Default, PartialEq)]
struct RegisterScope {
    trap: Option<WidgetId>,
    group: Option<(WidgetId, i32)>,
}
fn register(
    node: &mut LayoutNode,
    x: f32,
    y: f32,
    focus: &mut FocusManager,
    inherited: RegisterScope,
    traps: &mut Vec<WidgetId>,
) {
    // A memoized subtree handed out its cached layout: splice its recorded focusables
    // instead of walking it (verification mode walks too and compares).
    // Splices only outside traps and roving groups: cached ids carry no inherited scope.
    if let Some(ids) =
        reuse::splice_lookup(node.id).filter(|_| inherited == RegisterScope::default())
    {
        if reuse::mode().verify {
            let mut walked = Vec::new();
            reuse::interactive_ids(node, &mut walked);
            reuse::count(|s| s.verified += 1);
            if walked[..] != ids[..] {
                reuse::report_mismatch(ReuseMismatch {
                    id: node.id,
                    label: node.label.clone(),
                    kind: reuse::MismatchKind::Registration,
                    detail: format!("{} cached vs {} walked focusables", ids.len(), walked.len()),
                });
            }
        }
        if x != 0. || y != 0. {
            shift(node, x, y);
        }
        for id in ids.iter() {
            focus.register(FocusableEntry {
                id: *id,
                enabled: true,
                scope: None,
            });
        }
        reuse::count(|s| s.registrations_spliced += 1);
        return;
    }
    node.bounds.x += x;
    node.bounds.y += y;
    if let Some(content) = &mut node.content_bounds {
        content.x += x;
        content.y += y;
    }
    let mut scope = inherited;
    if node.focus.trap {
        scope.trap = Some(node.id);
        traps.push(node.id);
    }
    if let Some(orientation) = node.focus.group {
        focus.define_group(node.id, orientation);
        scope.group = Some((node.id, node.focus.tab_index));
    }
    if node.interactive {
        focus.register(FocusableEntry {
            id: node.id,
            enabled: true,
            scope: scope.trap,
        });
        let tab = match (node.focus.tab_index, scope.group) {
            (0, Some((_, inherited))) => inherited,
            (own, _) => own,
        };
        if tab != 0 {
            focus.set_tab_index(node.id, tab);
        }
        if let Some((group, _)) = scope.group {
            focus.add_to_group(node.id, group);
        }
    }
    for child in &mut node.children {
        register(child, x, y, focus, scope, traps);
    }
}
fn shift(node: &mut LayoutNode, x: f32, y: f32) {
    node.bounds.x += x;
    node.bounds.y += y;
    if let Some(content) = &mut node.content_bounds {
        content.x += x;
        content.y += y;
    }
    for child in &mut node.children {
        shift(child, x, y);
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
    fn replayable(&self) -> bool {
        true
    }
}
/// Finds the interactive node whose bounds, grown to at least `min`×`min` around their
/// center, contain `pos`, preferring the closest center.
fn nearest_target(node: &LayoutNode, pos: Point, min: f32, best: &mut Option<(f32, Point)>) {
    if node.interactive {
        let center = node.bounds.center();
        let (half_w, half_h) = (
            node.bounds.width.max(min) / 2.,
            node.bounds.height.max(min) / 2.,
        );
        if (pos.x - center.x).abs() < half_w && (pos.y - center.y).abs() < half_h {
            let d = (pos.x - center.x).hypot(pos.y - center.y);
            if best.is_none_or(|(b, _)| d < b) {
                *best = Some((d, center));
            }
        }
    }
    for child in &node.children {
        nearest_target(child, pos, min, best);
    }
}
/// The center of the control that a finger at `pos` means when it is on none: the closest one whose
/// target of at least `min` on each side holds it.
pub(crate) fn touch_target(layout: &LayoutNode, pos: Point, min: f32) -> Option<Point> {
    if hit(layout, pos).is_some() {
        return None;
    }
    let mut best = None;
    nearest_target(layout, pos, min, &mut best);
    best.map(|(_, center)| center)
}
/// The control in front at `pos`.
pub(crate) fn hit(node: &LayoutNode, pos: Point) -> Option<&LayoutNode> {
    if !node.bounds.contains_half_open(pos) {
        return None;
    }
    node.children
        .iter()
        .rev()
        .find_map(|child| hit(child, pos))
        .or_else(|| node.interactive.then_some(node))
}
impl<A: Application> Widget for ApplicationHost<A> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn tick_interval_ms(&self) -> Option<f32> {
        // Queued messages must not wait while they change nothing on the screen.
        self.driver.has_pending_work().then_some(1.)
    }
    fn wants_tick(&self) -> bool {
        self.tree.needs_tick() || self.driver.has_pending_work() || self.keys_pending()
    }
    fn measure(&self, c: Constraints, _: &UiContext) -> Size {
        c.constrain(self.app().view(self.window).size())
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext) -> LayoutNode {
        self.inherit_motion(ctx);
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
        let started = Instant::now();
        self.draw(c);
        if self.overlay_on {
            self.frame_times.borrow_mut().record(started.elapsed());
            if let Some(n) = c.recorded_commands() {
                self.scene_counts.set((Some(n), self.scene_counts.get().1));
            }
        }
        self.draw_devtools(c);
        self.paint_pending.set(false);
        self.bypass_reuse.set(false);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        self.inherit_motion(ctx);
        self.dispatch(e)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext,
    ) -> EventResponse {
        self.inherit_motion(ctx);
        self.perform_accessibility_action(target, action)
    }
}
