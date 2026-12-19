//! Frame-to-frame reuse of unchanged subtrees: counters, the per-window reuse mode, and the
//! cache slot a [`Lazy`](crate::widgets::Lazy) wrapper keeps on its persistent [`Tree`](crate::tree::Tree) node.
//!
//! # Design
//!
//! A `Lazy` subtree stores, on its own [`Tree`](crate::tree::Tree) node, the revision of the description it was
//! last reconciled against plus two independently validated entries:
//!
//! * **layout entry** – the `LayoutNode`, valid while the constraints, theme, scale, compact
//!   flag and the subtree's *layout epoch* are unchanged and nothing in it is animating;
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

use crate::{
    geometry::Constraints, layout::LayoutNode, scene::SceneFragment, theme::Theme, widget::WidgetId,
};
use std::cell::Cell;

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
}

impl Default for ReuseMode {
    fn default() -> Self {
        Self {
            enabled: true,
            bypass: false,
        }
    }
}

thread_local! {
    static STATS: Cell<ReuseStats> = const { Cell::new(ReuseStats {
        reconciles_skipped: 0,
        layouts_reused: 0,
        layouts_computed: 0,
        paints_reused: 0,
        paints_recorded: 0,
        commands_reused: 0,
    }) };
    static MODE: Cell<ReuseMode> = const { Cell::new(ReuseMode { enabled: true, bypass: false }) };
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

/// Cached layout of one `Lazy` subtree.
pub(crate) struct LayoutEntry {
    pub constraints: Constraints,
    pub theme: Theme,
    pub scale: f32,
    pub compact: bool,
    pub epoch: u64,
    pub node: LayoutNode,
}

/// Recorded output of one `Lazy` subtree.
pub(crate) struct PaintEntry {
    pub theme: Theme,
    pub scale: f32,
    pub compact: bool,
    pub epoch: u64,
    pub layout: LayoutNode,
    /// Focused widget inside the subtree and its `:focus-visible` flag, if any.
    pub focus: Option<(WidgetId, bool)>,
    /// Every widget and layout id in the subtree (to decide whether focus is inside it).
    pub ids: Vec<WidgetId>,
    pub fragment: SceneFragment,
}

/// Per-node cache slot (see the module documentation).
#[derive(Default)]
pub(crate) struct ReuseSlot {
    pub revision: u64,
    pub layout: Option<LayoutEntry>,
    pub paint: Option<PaintEntry>,
}
