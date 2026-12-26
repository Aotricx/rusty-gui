//! Frame-to-frame reuse of unchanged subtrees: counters, the per-window reuse mode, and the
//! cache slot a [`Lazy`](crate::widgets::Lazy) wrapper keeps on its persistent [`Tree`](crate::tree::Tree) node.
//!
//! # Design
//!
//! A `Lazy` subtree stores, on its own [`Tree`](crate::tree::Tree) node, the revision of the description it was
//! last reconciled against plus two independently validated entries:
//!
//! * **layout entry** – the `LayoutNode`, valid while the constraints, theme, scale, compact
//!   flag, fonts, language, what a phone draws over the window and the subtree's *layout epoch*
//!   are unchanged and nothing in it is animating;
//! * **paint entry** – the recorded `SceneFragment`, valid while additionally the layout node
//!   handed to `draw`, the focus state *inside* the subtree (which of its widgets is focused
//!   and whether it is `:focus-visible`), the subtree's *paint epoch* and the enclosing
//!   clip/translation/layer are unchanged.
//!
//! Epochs are monotonic counters bumped by every `Tree::mark_dirty`, so unlike the dirty flags
//! (cleared by the host after each pass) they prove "nothing invalidated since capture".
//! Any captured event, local `Component` update, imperative `operate`, pending animation tick,
//! theme/scale/compact/size change or [`ApplicationHost::refresh`](crate::runtime::ApplicationHost::refresh)
//! therefore misses the cache.
//!
//! # Moved subtrees
//!
//! Declarative layout is origin-relative (a parent translates the node a child returns), so a
//! subtree whose siblings changed size keeps its layout entry. Its *paint* entry also survives
//! a pure move: when the new layout equals the cached one shifted by a constant offset, the
//! recorded fragment is re-inserted translated ([`SceneBuilder::insert_fragment_translated`](crate::scene::SceneBuilder::insert_fragment_translated)).
//!
//! # Verification
//!
//! [`ReuseMode::verify`] (host switch `set_reuse_verification`) re-computes every reused
//! product fresh, compares it with the cached one and records a [`ReuseMismatch`] for any
//! difference: a widget that changed appearance without `mark_dirty`, a tick or a captured
//! event shows up there.

use crate::{
    geometry::{Constraints, Insets, Point},
    input::{ActionId, KeyContext},
    layout::LayoutNode,
    scene::SceneFragment,
    theme::Theme,
    tree::WidgetOperation,
    widget::{UiContext, WidgetId},
};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// Counters describing how much subtree work was reused or redone. Cumulative per thread
/// ([`stats`]) and per host ([`ApplicationHost::reuse_stats`](crate::runtime::ApplicationHost::reuse_stats)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReuseStats {
    /// Reconciliations of a `Lazy` subtree skipped on a key hit.
    pub reconciles_skipped: u64,
    /// `Lazy` subtrees whose cached layout was reused.
    pub layouts_reused: u64,
    /// `Lazy` subtrees measured and laid out.
    pub layouts_computed: u64,
    /// `Lazy` subtrees whose recorded scene fragment was re-inserted without painting.
    pub paints_reused: u64,
    /// `Lazy` subtrees painted (and captured) because no valid fragment existed.
    pub paints_recorded: u64,
    /// Draw commands re-inserted from reused fragments.
    pub commands_reused: u64,
    /// Of `paints_reused`, fragments re-inserted translated (the subtree moved).
    pub paints_moved: u64,
    /// Key-scope/operation replays served from a subtree cache.
    pub operations_reused: u64,
    /// Focus registrations spliced from a subtree cache instead of walking its layout.
    pub registrations_spliced: u64,
    /// Cached products re-computed and compared in verification mode.
    pub verified: u64,
}

impl ReuseStats {
    /// Counter growth since `earlier` (field-wise saturating difference).
    #[must_use]
    pub fn since(self, earlier: Self) -> Self {
        Self {
            reconciles_skipped: self
                .reconciles_skipped
                .saturating_sub(earlier.reconciles_skipped),
            layouts_reused: self.layouts_reused.saturating_sub(earlier.layouts_reused),
            layouts_computed: self
                .layouts_computed
                .saturating_sub(earlier.layouts_computed),
            paints_reused: self.paints_reused.saturating_sub(earlier.paints_reused),
            paints_recorded: self.paints_recorded.saturating_sub(earlier.paints_recorded),
            commands_reused: self.commands_reused.saturating_sub(earlier.commands_reused),
            paints_moved: self.paints_moved.saturating_sub(earlier.paints_moved),
            operations_reused: self
                .operations_reused
                .saturating_sub(earlier.operations_reused),
            registrations_spliced: self
                .registrations_spliced
                .saturating_sub(earlier.registrations_spliced),
            verified: self.verified.saturating_sub(earlier.verified),
        }
    }

    /// Field-wise sum.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            reconciles_skipped: self.reconciles_skipped + other.reconciles_skipped,
            layouts_reused: self.layouts_reused + other.layouts_reused,
            layouts_computed: self.layouts_computed + other.layouts_computed,
            paints_reused: self.paints_reused + other.paints_reused,
            paints_recorded: self.paints_recorded + other.paints_recorded,
            commands_reused: self.commands_reused + other.commands_reused,
            paints_moved: self.paints_moved + other.paints_moved,
            operations_reused: self.operations_reused + other.operations_reused,
            registrations_spliced: self.registrations_spliced + other.registrations_spliced,
            verified: self.verified + other.verified,
        }
    }
}

/// How `Lazy` subtrees consult their caches during the current pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReuseMode {
    /// `false` disables reuse entirely (the reference behaviour for differential tests).
    pub enabled: bool,
    /// `true` ignores existing cache entries for this pass but still refreshes them
    /// (a forced full redraw).
    pub bypass: bool,
    /// `true` recomputes every reusable product anyway and records a [`ReuseMismatch`]
    /// when it differs from the cached one.
    pub verify: bool,
    /// `true` records a [`SubtreeTrace`] for every `Lazy` subtree visited.
    pub trace: bool,
}

impl Default for ReuseMode {
    fn default() -> Self {
        Self {
            enabled: true,
            bypass: false,
            verify: false,
            trace: false,
        }
    }
}

/// Which cached product a [`ReuseMismatch`] concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MismatchKind {
    /// The cached layout differs from a fresh layout.
    Layout,
    /// The cached scene fragment differs from a freshly recorded one.
    Paint,
    /// A replayed tree operation (key scopes) differs from a fresh traversal.
    Operation,
    /// Spliced focus registrations differ from a full walk of the layout tree.
    Registration,
}

/// A reused product that no longer equals a fresh computation: the subtree changed without
/// invalidating itself.
#[derive(Debug, Clone, PartialEq)]
pub struct ReuseMismatch {
    /// Layout id of the memoized subtree root.
    pub id: WidgetId,
    /// Layout label of the subtree root.
    pub label: String,
    /// The affected product.
    pub kind: MismatchKind,
    /// First observed difference.
    pub detail: String,
}

/// What a `Lazy` subtree did in the last pass (see [`ReuseMode::trace`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtreeTrace {
    /// Layout id of the subtree root.
    pub id: WidgetId,
    /// Layout outcome when the subtree was laid out: `Some(true)` served from the cache.
    pub layout_reused: Option<bool>,
    /// Paint outcome, if the subtree was drawn: `Some(true)` re-inserted, `Some(false)` recorded.
    pub paint_reused: Option<bool>,
    /// The reused fragment was translated.
    pub moved: bool,
}

thread_local! {
    static STATS: Cell<ReuseStats> = const { Cell::new(ReuseStats {
        reconciles_skipped: 0,
        layouts_reused: 0,
        layouts_computed: 0,
        paints_reused: 0,
        paints_recorded: 0,
        commands_reused: 0,
        paints_moved: 0,
        operations_reused: 0,
        registrations_spliced: 0,
        verified: 0,
    }) };
    static MODE: Cell<ReuseMode> = const { Cell::new(ReuseMode {
        enabled: true,
        bypass: false,
        verify: false,
        trace: false,
    }) };
    static MISMATCHES: RefCell<Vec<ReuseMismatch>> = const { RefCell::new(Vec::new()) };
    static TRACE: RefCell<Vec<SubtreeTrace>> = const { RefCell::new(Vec::new()) };
    static SPLICES: RefCell<HashMap<WidgetId, Rc<[WidgetId]>>> = RefCell::new(HashMap::new());
}

/// Records a verification mismatch on the current thread.
pub(crate) fn report_mismatch(mismatch: ReuseMismatch) {
    MISMATCHES.with(|m| m.borrow_mut().push(mismatch));
}

/// Drains the verification mismatches recorded on the current thread.
#[must_use]
pub fn take_mismatches() -> Vec<ReuseMismatch> {
    MISMATCHES.with(|m| std::mem::take(&mut *m.borrow_mut()))
}

fn trace_entry(id: WidgetId, update: impl FnOnce(&mut SubtreeTrace)) {
    TRACE.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(entry) = t.iter_mut().find(|e| e.id == id) {
            update(entry);
        } else {
            let mut entry = SubtreeTrace {
                id,
                layout_reused: None,
                paint_reused: None,
                moved: false,
            };
            update(&mut entry);
            t.push(entry);
        }
    });
}

pub(crate) fn trace_layout(id: WidgetId, reused: bool) {
    trace_entry(id, |e| e.layout_reused = Some(reused));
}

pub(crate) fn trace_paint(id: WidgetId, reused: bool, moved: bool) {
    trace_entry(id, |e| {
        e.paint_reused = Some(reused);
        e.moved = moved;
    });
}

/// Drains the subtree traces recorded on the current thread.
#[must_use]
pub fn take_trace() -> Vec<SubtreeTrace> {
    TRACE.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// Interactive widget ids (document order) of every `Lazy` subtree root handed out by the
/// current layout pass, so the host can splice them instead of walking the subtree.
pub(crate) fn splice_note(root: WidgetId, ids: Rc<[WidgetId]>) {
    SPLICES.with(|s| {
        s.borrow_mut().insert(root, ids);
    });
}

pub(crate) fn splice_lookup(root: WidgetId) -> Option<Rc<[WidgetId]>> {
    SPLICES.with(|s| s.borrow().get(&root).cloned())
}

pub(crate) fn splice_clear() {
    SPLICES.with(|s| s.borrow_mut().clear());
}

/// Interactive node ids of `node`'s subtree in document order. Returns `false` when any node
/// carries a non-default [`FocusPolicy`](crate::FocusPolicy) (tab index, roving group, trap):
/// such subtrees need the host's full registration walk and are never spliced.
pub(crate) fn interactive_ids(node: &LayoutNode, out: &mut Vec<WidgetId>) -> bool {
    if node.interactive {
        out.push(node.id);
    }
    let mut plain = node.focus == crate::FocusPolicy::default();
    for child in &node.children {
        plain &= interactive_ids(child, out);
    }
    plain
}

fn shifted(new: f32, old: f32, delta: f32) -> bool {
    new == old + delta
}

/// The constant offset by which `new` equals `cached` moved, when the two trees are identical
/// in every field except an exact translation of all rectangles; `None` otherwise.
#[must_use]
pub(crate) fn moved_by(cached: &LayoutNode, new: &LayoutNode) -> Option<Point> {
    let delta = Point::new(
        new.bounds.x - cached.bounds.x,
        new.bounds.y - cached.bounds.y,
    );
    same_moved(cached, new, delta).then_some(delta)
}

fn same_moved(a: &LayoutNode, b: &LayoutNode, d: Point) -> bool {
    let rect_ok = |x: crate::geometry::Rect, y: crate::geometry::Rect| {
        shifted(y.x, x.x, d.x)
            && shifted(y.y, x.y, d.y)
            && x.width == y.width
            && x.height == y.height
    };
    a.id == b.id
        && a.label == b.label
        && a.role == b.role
        && rect_ok(a.bounds, b.bounds)
        && match (a.content_bounds, b.content_bounds) {
            (None, None) => true,
            (Some(x), Some(y)) => rect_ok(x, y),
            _ => false,
        }
        && a.padding == b.padding
        && a.interactive == b.interactive
        && a.focus == b.focus
        && a.overlap_policy == b.overlap_policy
        && a.clip_policy == b.clip_policy
        && a.contrast == b.contrast
        && a.semantics == b.semantics
        && a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(x, y)| same_moved(x, y, d))
}

/// First difference between two layout trees, for diagnostics.
pub(crate) fn layout_difference(cached: &LayoutNode, fresh: &LayoutNode) -> Option<String> {
    // Widget ids of generated sub-nodes (text spans) are not stable across layouts, so only
    // the structure and values are compared.
    if cached.label != fresh.label
        || cached.bounds != fresh.bounds
        || cached.content_bounds != fresh.content_bounds
        || cached.padding != fresh.padding
        || cached.interactive != fresh.interactive
        || cached.focus != fresh.focus
        || cached.contrast != fresh.contrast
        || cached.semantics != fresh.semantics
        || cached.children.len() != fresh.children.len()
    {
        return Some(format!(
            "node `{}`: cached {:?} {:?} contrast {:?} vs fresh {:?} {:?} contrast {:?} ({} vs {} children)",
            cached.label,
            cached.bounds,
            cached.semantics,
            cached.contrast,
            fresh.bounds,
            fresh.semantics,
            fresh.contrast,
            cached.children.len(),
            fresh.children.len()
        ));
    }
    if cached.role != fresh.role
        || cached.overlap_policy != fresh.overlap_policy
        || cached.clip_policy != fresh.clip_policy
    {
        return Some(format!("node `{}`: role or policy differs", cached.label));
    }
    cached
        .children
        .iter()
        .zip(&fresh.children)
        .find_map(|(a, b)| layout_difference(a, b))
}

/// One callback of a recorded read-only [`WidgetOperation`] traversal.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OpEvent {
    Enter(WidgetId, crate::geometry::Rect, bool),
    Exit(WidgetId, crate::geometry::Rect),
    Focusable(WidgetId, crate::geometry::Rect, bool),
    KeyScope(WidgetId, KeyContext, Vec<ActionId>),
}

/// Forwards to `inner` while recording its callbacks; poisoned by `custom` (opaque state).
pub(crate) struct OpRecorder<'a> {
    pub inner: &'a mut dyn WidgetOperation,
    pub events: Vec<OpEvent>,
    pub poisoned: bool,
}

impl WidgetOperation for OpRecorder<'_> {
    fn enter_container(&mut self, id: WidgetId, bounds: crate::geometry::Rect) -> bool {
        let entered = self.inner.enter_container(id, bounds);
        self.events.push(OpEvent::Enter(id, bounds, entered));
        entered
    }
    fn exit_container(&mut self, id: WidgetId, bounds: crate::geometry::Rect) {
        self.events.push(OpEvent::Exit(id, bounds));
        self.inner.exit_container(id, bounds);
    }
    fn focusable(&mut self, id: WidgetId, bounds: crate::geometry::Rect, focused: bool) {
        self.events.push(OpEvent::Focusable(id, bounds, focused));
        self.inner.focusable(id, bounds, focused);
    }
    fn key_scope(&mut self, id: WidgetId, context: &KeyContext, actions: &[ActionId]) {
        self.events
            .push(OpEvent::KeyScope(id, context.clone(), actions.to_vec()));
        self.inner.key_scope(id, context, actions);
    }
    fn custom(&mut self, id: WidgetId, bounds: crate::geometry::Rect, state: &mut dyn Any) {
        self.poisoned = true;
        self.inner.custom(id, bounds, state);
    }
    fn is_read_only(&self) -> bool {
        self.inner.is_read_only()
    }
    fn replayable(&self) -> bool {
        self.inner.replayable()
    }
}

/// Replays a recorded traversal into `op`, honouring an `enter_container` veto.
pub(crate) fn replay(events: &[OpEvent], op: &mut dyn WidgetOperation) {
    let mut skip_depth = 0usize;
    for event in events {
        match event {
            OpEvent::Enter(id, bounds, recorded) => {
                if skip_depth > 0 {
                    skip_depth += 1;
                } else if !op.enter_container(*id, *bounds) && *recorded {
                    skip_depth = 1;
                }
            }
            OpEvent::Exit(id, bounds) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                } else {
                    op.exit_container(*id, *bounds);
                }
            }
            _ if skip_depth > 0 => {}
            OpEvent::Focusable(id, bounds, focused) => op.focusable(*id, *bounds, *focused),
            OpEvent::KeyScope(id, context, actions) => op.key_scope(*id, context, actions),
        }
    }
}

/// Cumulative counters of the current thread.
#[must_use]
pub fn stats() -> ReuseStats {
    STATS.with(Cell::get)
}

pub(crate) fn count(update: impl FnOnce(&mut ReuseStats)) {
    STATS.with(|cell| {
        let mut stats = cell.get();
        update(&mut stats);
        cell.set(stats);
    });
}

/// The reuse mode in effect on the current thread.
#[must_use]
pub fn mode() -> ReuseMode {
    MODE.with(Cell::get)
}

/// Scope guard installing a [`ReuseMode`] for the current thread; restores the previous one
/// on drop. Hosts wrap their reconcile/layout/draw passes in one.
#[derive(Debug)]
pub struct ModeGuard {
    previous: ReuseMode,
}

impl ModeGuard {
    /// Installs `mode` until the guard is dropped.
    #[must_use]
    pub fn enter(mode: ReuseMode) -> Self {
        Self {
            previous: MODE.with(|cell| cell.replace(mode)),
        }
    }
}

impl Drop for ModeGuard {
    fn drop(&mut self) {
        MODE.with(|cell| cell.set(self.previous));
    }
}

/// Everything besides the theme, the size and the focus that a layout or a drawing may read
/// without a widget saying so. What was kept for other surroundings is made anew.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Surroundings {
    scale: f32,
    compact: bool,
    fonts: u64,
    language: u64,
    /// What a phone draws over the edges of the window, and its keyboard.
    safe_area: Insets,
    keyboard: f32,
}
impl Surroundings {
    /// What is so now, for a frame at `scale`.
    pub fn now(scale: f32, compact: bool) -> Self {
        Self {
            scale,
            compact,
            fonts: crate::font::generation(),
            language: crate::locale::revision(),
            safe_area: crate::overlay::safe_area(),
            keyboard: crate::overlay::keyboard_height(),
        }
    }
    /// What is so now, for the frame of `ctx`.
    pub fn of(ctx: &UiContext<'_>) -> Self {
        Self::now(ctx.scale_factor, ctx.compact)
    }
}

/// Cached layout of one `Lazy` subtree.
pub(crate) struct LayoutEntry {
    pub constraints: Constraints,
    pub theme: Theme,
    pub around: Surroundings,
    /// `(paint, layout)` subtree epochs. Paint-only invalidations (hover, press, animation
    /// settling) also relayout because layout nodes carry paint-derived data
    /// ([`LayoutNode::contrast`]) that probes read.
    pub epochs: (u64, u64),
    pub node: LayoutNode,
    /// Interactive ids of `node` in document order (focus registration splice); `None` when
    /// the subtree declares focus policies and must be walked.
    pub interactive: Option<Rc<[WidgetId]>>,
}

/// Recorded output of one `Lazy` subtree.
pub(crate) struct PaintEntry {
    pub theme: Theme,
    pub around: Surroundings,
    pub epoch: u64,
    pub layout: LayoutNode,
    /// Focused widget inside the subtree and its `:focus-visible` flag, if any.
    pub focus: Option<(WidgetId, bool)>,
    /// Every widget and layout id in the subtree (to decide whether focus is inside it).
    pub ids: Vec<WidgetId>,
    pub fragment: SceneFragment,
    /// The selection a widget inside reported, for the handles of a touch surface.
    pub marks: Option<crate::input::marks::Marks>,
    /// The ring around what has the keyboard, for screen readers.
    pub ring: Option<crate::Rect>,
}

/// Per-node cache slot (see the module documentation).
#[derive(Default)]
pub(crate) struct ReuseSlot {
    pub revision: u64,
    pub layout: Option<LayoutEntry>,
    pub paint: Option<PaintEntry>,
    pub operation: Option<OperationEntry>,
}

/// Recorded key-scope style traversal of one `Lazy` subtree.
pub(crate) struct OperationEntry {
    pub revision: u64,
    pub epochs: (u64, u64),
    pub root: crate::geometry::Rect,
    pub events: Vec<OpEvent>,
}
