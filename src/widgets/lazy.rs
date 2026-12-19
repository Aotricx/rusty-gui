//! Memoized lazy subtree wrapper that reuses the previous frame's output.
//!
//! [`Lazy::view`] shares the element description while its key is unchanged. On top of that,
//! the wrapped subtree keeps its previous *work product* on its persistent
//! [`Tree`](crate::tree::Tree) node (see [`crate::tree::reuse`]): a key hit skips
//! reconciliation, an otherwise-clean subtree skips measuring/layout, and an otherwise-clean,
//! unmoved subtree re-inserts its recorded scene fragment instead of painting.
use crate::{
    core::Invalidation,
    error::{LayoutError, ReconcileError},
    event::Event,
    geometry::{Constraints, Size},
    input::ActionId,
    layout::LayoutNode,
    paint::Canvas,
    tree::{
        DeclarativeWidget, Element, EventStatus, MessageSink, ReconcileReport, Tree,
        WidgetOperation,
        reconcile::validate_sibling_keys,
        reuse::{self, LayoutEntry, PaintEntry, ReuseSlot},
    },
    widget::{UiContext, WidgetId},
};
use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

/// Single-entry cache owned by the application. The key must cover every input
/// captured by the owned, immutable subtree, including message mappings and the
/// [`Component::revision`](super::Component::revision) of any local state it displays.
///
/// ```no_run
/// use rusty_gui::widgets::Lazy;
///
/// // One `Lazy` per cached region, stored next to the model (not inside the view).
/// let lazy: Lazy<u32, ()> = Lazy::default();
/// // In `Application::view`: the key is everything the subtree reads.
/// let _element = lazy.view(42, || todo!("build the expensive, owned subtree"));
/// ```
pub struct Lazy<K, M: 'static> {
    cache: RefCell<Option<(K, Rc<Entry<M>>)>>,
}
impl<K, M> Default for Lazy<K, M> {
    fn default() -> Self {
        Self {
            cache: RefCell::new(None),
        }
    }
}
impl<K: Eq, M> Lazy<K, M> {
    /// Shares the last description on a key hit, rebuilding on a miss. Either way the returned
    /// element reuses its mounted subtree's reconcile/layout/paint output while nothing
    /// inside it changed.
    pub fn view(&self, key: K, build: impl FnOnce() -> Element<'static, M>) -> Element<'static, M> {
        if let Some((_, entry)) = self.cache.borrow().as_ref().filter(|(old, _)| old == &key) {
            return entry.element();
        }
        let entry = Rc::new(Entry {
            element: build(),
            revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            keys_valid: Cell::new(false),
        });
        let element = entry.element();
        self.cache.replace(Some((key, entry)));
        element
    }
}

struct Entry<M: 'static> {
    element: Element<'static, M>,
    revision: u64,
    keys_valid: Cell<bool>,
}
impl<M: 'static> Entry<M> {
    fn element(self: &Rc<Self>) -> Element<'static, M> {
        let wrapped = Element::new(LazyWidget {
            entry: self.clone(),
            children: [self.element.clone()],
        });
        match self.element.element_key() {
            Some(key) => wrapped.key(key.clone()),
            None => wrapped,
        }
    }
}

/// Transparent wrapper: same tag, state and children as the wrapped element, so mounted tree
/// shape and widget identity are unchanged. Adds the reuse caches.
struct LazyWidget<M: 'static> {
    entry: Rc<Entry<M>>,
    children: [Element<'static, M>; 1],
}
impl<M: 'static> LazyWidget<M> {
    fn inner(&self) -> &Element<'static, M> {
        &self.children[0]
    }
    fn revision(&self) -> u64 {
        self.entry.revision
    }
}

fn collect_layout_ids(node: &LayoutNode, out: &mut Vec<WidgetId>) {
    out.push(node.id);
    for child in &node.children {
        collect_layout_ids(child, out);
    }
}

impl<M: 'static> DeclarativeWidget<M> for LazyWidget<M> {
    fn tag(&self) -> TypeId {
        self.inner().tag()
    }
    fn state(&self) -> Box<dyn Any> {
        self.inner().as_widget().state()
    }
    fn children(&self) -> &[Element<'_, M>] {
        &self.children
    }
    fn build_children(&self) -> Vec<Tree> {
        self.inner().as_widget().build_children()
    }
    fn diff_children(&self, children: &mut Vec<Tree>) -> Result<ReconcileReport, ReconcileError> {
        self.inner().as_widget().diff_children(children)
    }
    fn validate_keys(&self) -> Result<(), ReconcileError> {
        if self.entry.keys_valid.get() {
            return Ok(());
        }
        validate_sibling_keys(&self.children)?;
        self.entry.keys_valid.set(true);
        Ok(())
    }
    fn reuses_subtree(&self, tree: &Tree) -> bool {
        let mode = reuse::mode();
        mode.enabled
            && !mode.bypass
            && tree
                .reuse
                .borrow()
                .as_ref()
                .is_some_and(|slot| slot.revision == self.revision())
    }
    fn reconciled(&self, tree: &mut Tree) {
        let mut slot = tree.reuse.borrow_mut();
        match slot.as_mut() {
            Some(slot) if slot.revision == self.revision() => {}
            _ => {
                *slot = Some(ReuseSlot {
                    revision: self.revision(),
                    ..ReuseSlot::default()
                });
            }
        }
    }
    fn size(&self) -> Size {
        self.inner().size()
    }
    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        let mode = reuse::mode();
        if !mode.enabled {
            return self.inner().layout(tree, constraints, ctx);
        }
        if !mode.bypass && !tree.needs_tick() {
            let epoch = tree.subtree_epochs().1;
            if let Some(slot) = tree
                .reuse
                .borrow()
                .as_ref()
                .filter(|s| s.revision == self.revision())
            {
                if let Some(hit) = slot.layout.as_ref().filter(|e| {
                    e.epoch == epoch
                        && e.constraints == constraints
                        && e.scale == ctx.scale_factor
                        && e.compact == ctx.compact
                        && e.theme == *ctx.theme
                }) {
                    reuse::count(|s| s.layouts_reused += 1);
                    return Ok(hit.node.clone());
                }
            }
        }
        let node = self.inner().layout(tree, constraints, ctx)?;
        reuse::count(|s| s.layouts_computed += 1);
        if !tree.needs_tick() {
            let epoch = tree.subtree_epochs().1;
            let mut slot = tree.reuse.borrow_mut();
            let slot = slot.get_or_insert_with(ReuseSlot::default);
            slot.revision = self.revision();
            slot.layout = Some(LayoutEntry {
                constraints,
                theme: ctx.theme.clone(),
                scale: ctx.scale_factor,
                compact: ctx.compact,
                epoch,
                node: node.clone(),
            });
        }
        Ok(node)
    }
    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        let status = self.inner().event(tree, layout, event, ctx, messages);
        if status.is_captured() {
            // A consumed event may have changed state the widget did not report.
            tree.mark_dirty(Invalidation::PAINT);
        }
        status
    }
    fn draw(&self, tree: &Tree, layout: &LayoutNode, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let mode = reuse::mode();
        if !mode.enabled || !canvas.is_recording() {
            self.inner().draw(tree, layout, canvas, ctx);
            return;
        }
        let epoch = tree.subtree_epochs().0;
        let idle = !tree.needs_tick();
        if !mode.bypass && idle {
            let slot = tree.reuse.borrow();
            if let Some(hit) = slot
                .as_ref()
                .filter(|s| s.revision == self.revision())
                .and_then(|s| s.paint.as_ref())
                .filter(|e| {
                    e.epoch == epoch
                        && e.scale == ctx.scale_factor
                        && e.compact == ctx.compact
                        && e.focus == focus_inside(ctx, &e.ids)
                        && e.theme == *ctx.theme
                        && e.layout == *layout
                })
            {
                if canvas.insert_fragment(&hit.fragment) {
                    let commands = hit.fragment.len() as u64;
                    reuse::count(|s| {
                        s.paints_reused += 1;
                        s.commands_reused += commands;
                    });
                    return;
                }
            }
        }
        let mark = canvas.begin_group();
        self.inner().draw(tree, layout, canvas, ctx);
        reuse::count(|s| s.paints_recorded += 1);
        let Some(fragment) = mark.and_then(|m| canvas.end_group(m)) else {
            return;
        };
        if !idle {
            return;
        }
        let mut ids = Vec::new();
        tree.collect_ids(&mut ids);
        collect_layout_ids(layout, &mut ids);
        let entry = PaintEntry {
            theme: ctx.theme.clone(),
            scale: ctx.scale_factor,
            compact: ctx.compact,
            epoch,
            layout: layout.clone(),
            focus: focus_inside(ctx, &ids),
            ids,
            fragment,
        };
        let mut slot = tree.reuse.borrow_mut();
        let slot = slot.get_or_insert_with(ReuseSlot::default);
        slot.revision = self.revision();
        slot.paint = Some(entry);
    }
    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        self.inner().operate(tree, layout, operation);
        // Operations hand out mutable widget state; assume it changed unless read-only.
        if !operation.is_read_only() {
            tree.bump(Invalidation::ALL);
        }
    }
    fn invoke_action(
        &self,
        tree: &mut Tree,
        target: WidgetId,
        action: ActionId,
        messages: &mut dyn MessageSink<M>,
    ) -> bool {
        // Delegate so a wrapped widget's own handler (e.g. `KeyScope`) still runs.
        self.inner().invoke_action(tree, target, action, messages)
    }
}

/// The focused widget when it lives inside the subtree owning `ids`, with `:focus-visible`.
fn focus_inside(ctx: &UiContext<'_>, ids: &[WidgetId]) -> Option<(WidgetId, bool)> {
    ctx.focused
        .filter(|id| ids.contains(id))
        .map(|id| (id, ctx.focus_visible))
}
