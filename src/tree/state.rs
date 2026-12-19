//! Persistent widget state [`Tree`] nodes with checked downcasts and identity tracking.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::fmt;

use crate::core::{ElementKey, Invalidation};
use crate::tree::element::Element;
use crate::tree::reuse::ReuseSlot;
use crate::widget::WidgetId;

/// Internal marker tag used exclusively by [`Tree::empty`] so an uninitialized placeholder
/// never accidentally collides with a stateless widget tagged with `TypeId::of::<()>()`.
struct EmptyTag;

/// Persistent node storing stable identity, reconciliation key, type-erased widget state,
/// child subtrees, and invalidation flags across disposable declarative view rebuilds.
pub struct Tree {
    pub(crate) id: WidgetId,
    pub(crate) key: Option<ElementKey>,
    pub(crate) tag: TypeId,
    pub(crate) state: Box<dyn Any>,
    pub(crate) children: Vec<Tree>,
    pub(crate) dirty: Invalidation,
    tick: bool,
    /// Monotonic counters bumped by every invalidation (see [`Tree::subtree_epochs`]).
    paint_epoch: u64,
    layout_epoch: u64,
    /// Subtree output cache owned by a [`Lazy`](crate::widgets::Lazy) wrapper.
    pub(crate) reuse: RefCell<Option<ReuseSlot>>,
}

impl Tree {
    /// Constructs a fresh persistent [`Tree`] subtree from a declarative [`Element`].
    ///
    /// Allocates a unique [`WidgetId`] for this node and recursively mounts every child.
    #[must_use]
    pub fn new<M>(element: &Element<'_, M>) -> Self {
        let widget = element.as_widget();
        let mut tree = Self {
            id: WidgetId::next(),
            key: element.element_key().cloned(),
            tag: widget.tag(),
            state: widget.state(),
            children: widget.build_children(),
            dirty: Invalidation::ALL,
            tick: false,
            paint_epoch: 0,
            layout_epoch: 0,
            reuse: RefCell::new(None),
        };
        widget.reconciled(&mut tree);
        tree
    }

    /// Creates an empty placeholder [`Tree`] suitable for initializing a window before its
    /// first declarative view pass.
    ///
    /// The first [`Tree::reconcile`] call replaces this placeholder with the real root tree.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            id: WidgetId::next(),
            key: None,
            tag: TypeId::of::<EmptyTag>(),
            state: Box::new(()),
            children: Vec::new(),
            dirty: Invalidation::ALL,
            tick: false,
            paint_epoch: 0,
            layout_epoch: 0,
            reuse: RefCell::new(None),
        }
    }

    /// Returns this node's stable [`WidgetId`].
    #[must_use]
    pub const fn id(&self) -> WidgetId {
        self.id
    }

    /// Returns this node's explicit reconciliation [`ElementKey`], if any.
    #[must_use]
    pub fn key(&self) -> Option<&ElementKey> {
        self.key.as_ref()
    }

    /// Returns the [`TypeId`] state tag associated with this node.
    #[must_use]
    pub const fn tag(&self) -> TypeId {
        self.tag
    }

    /// Returns the current [`Invalidation`] flags recorded on this node.
    #[must_use]
    pub const fn dirty(&self) -> Invalidation {
        self.dirty
    }

    /// Merges `invalidation` into this node's dirty flags.
    pub fn mark_dirty(&mut self, invalidation: Invalidation) {
        self.dirty = self.dirty.merge(invalidation);
        self.bump(invalidation);
    }

    /// Records that `invalidation` happened, independent of the (clearable) dirty flags.
    pub(crate) fn bump(&mut self, invalidation: Invalidation) {
        if invalidation.any() {
            self.paint_epoch = self.paint_epoch.wrapping_add(1);
        }
        if invalidation.view
            || invalidation.layout
            || invalidation.hit_test
            || invalidation.accessibility
        {
            self.layout_epoch = self.layout_epoch.wrapping_add(1);
        }
    }

    /// Sums the `(paint, layout)` invalidation counters over this subtree. Unlike the dirty
    /// flags the counters are never cleared, so two equal readings prove that nothing in the
    /// subtree was invalidated in between (within one mounted structure).
    #[must_use]
    pub fn subtree_epochs(&self) -> (u64, u64) {
        self.children
            .iter()
            .fold((self.paint_epoch, self.layout_epoch), |(p, l), child| {
                let (cp, cl) = child.subtree_epochs();
                (p.wrapping_add(cp), l.wrapping_add(cl))
            })
    }

    /// Clears all dirty flags on this node.
    pub fn clear_dirty(&mut self) {
        self.dirty = Invalidation::NONE;
    }

    /// Sets this node's demand for animation frames. Clear on the final tick.
    pub fn request_tick(&mut self, active: bool) {
        self.tick = active;
    }

    /// Whether any mounted node requests a frame.
    #[must_use]
    pub fn needs_tick(&self) -> bool {
        self.tick || self.children.iter().any(Self::needs_tick)
    }

    pub(crate) fn clear_subtree(&mut self) {
        self.clear_dirty();
        for child in &mut self.children {
            child.clear_subtree();
        }
    }
    pub(crate) fn invalidation(&self) -> Invalidation {
        self.children
            .iter()
            .fold(self.dirty, |flags, child| flags.merge(child.invalidation()))
    }

    /// Attempts to downcast this node's persistent state immutably to `T`.
    #[must_use]
    pub fn state<T: 'static>(&self) -> Option<&T> {
        self.state.downcast_ref::<T>()
    }

    /// Attempts to downcast this node's persistent state mutably to `T`.
    #[must_use]
    pub fn state_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.state.downcast_mut::<T>()
    }

    /// Returns an immutable slice of this node's persistent child trees.
    #[must_use]
    pub fn children(&self) -> &[Tree] {
        &self.children
    }

    /// Returns a mutable slice of this node's persistent child trees.
    #[must_use]
    pub fn children_mut(&mut self) -> &mut [Tree] {
        &mut self.children
    }

    /// Splits a mutable borrow of this node into its downcast state `T` and mutable child slice.
    ///
    /// Returns `None` if this node's stored state is not of concrete type `T`.
    #[must_use]
    pub fn parts_mut<T: 'static>(&mut self) -> Option<(&mut T, &mut [Tree])> {
        let state = self.state.downcast_mut::<T>()?;
        Some((state, self.children.as_mut_slice()))
    }

    /// Appends this node's [`WidgetId`] and all descendant IDs in pre-order into `out`.
    pub fn collect_ids(&self, out: &mut Vec<WidgetId>) {
        out.push(self.id);
        for child in &self.children {
            child.collect_ids(out);
        }
    }

    /// Finds a node in this subtree by [`WidgetId`].
    #[must_use]
    pub fn find(&self, id: WidgetId) -> Option<&Tree> {
        if self.id == id {
            return Some(self);
        }
        for child in &self.children {
            if let Some(found) = child.find(id) {
                return Some(found);
            }
        }
        None
    }

    /// Finds a mutable node in this subtree by [`WidgetId`].
    #[must_use]
    pub fn find_mut(&mut self, id: WidgetId) -> Option<&mut Tree> {
        if self.id == id {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(id) {
                return Some(found);
            }
        }
        None
    }
}

impl fmt::Debug for Tree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tree")
            .field("id", &self.id)
            .field("key", &self.key)
            .field("tag", &self.tag)
            .field("children", &self.children)
            .field("dirty", &self.dirty)
            .finish()
    }
}
