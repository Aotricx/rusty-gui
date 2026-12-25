//! Memoized lazy subtree wrapper that reuses the previous frame's output.
//!
//! [`Lazy::view`] shares the element description while its key is unchanged. On top of that,
//! the wrapped subtree keeps its previous *work product* on its persistent
//! [`Tree`] node (see [`crate::tree::reuse`]): a key hit skips
//! reconciliation, an otherwise-clean subtree skips measuring/layout, and an otherwise-clean,
//! unmoved subtree re-inserts its recorded scene fragment instead of painting.
use crate::{
    core::Invalidation,
    error::{LayoutError, ReconcileError},
    event::Event,
    geometry::{Constraints, Point, Size},
    input::ActionId,
    layout::LayoutNode,
    paint::Canvas,
    scene::SceneFragment,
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
    fn store_layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
        node: &LayoutNode,
    ) {
        if tree.needs_tick() {
            return;
        }
        let epochs = tree.subtree_epochs();
        let mut interactive = Vec::new();
        let plain = reuse::interactive_ids(node, &mut interactive);
        let mut slot = tree.reuse.borrow_mut();
        let slot = slot.get_or_insert_with(ReuseSlot::default);
        slot.revision = self.revision();
        slot.layout = Some(LayoutEntry {
            constraints,
            theme: ctx.theme.clone(),
            scale: ctx.scale_factor,
            compact: ctx.compact,
            epochs,
            node: node.clone(),
            interactive: plain.then(|| interactive.into()),
        });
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
            && !mode.verify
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
        let mut cached = None;
        if !mode.bypass && !tree.needs_tick() {
            let epochs = tree.subtree_epochs();
            if let Some(slot) = tree
                .reuse
                .borrow()
                .as_ref()
                .filter(|s| s.revision == self.revision())
            {
                if let Some(hit) = slot.layout.as_ref().filter(|e| {
                    e.epochs == epochs
                        && e.constraints == constraints
                        && e.scale == ctx.scale_factor
                        && e.compact == ctx.compact
                        && e.theme == *ctx.theme
                }) {
                    cached = Some((hit.node.clone(), hit.interactive.clone()));
                }
            }
        }
        if let Some((node, interactive)) = cached.take() {
            if !mode.verify {
                reuse::count(|s| s.layouts_reused += 1);
                if mode.trace {
                    reuse::trace_layout(node.id, true);
                }
                if let Some(ids) = interactive {
                    reuse::splice_note(node.id, ids);
                }
                return Ok(node);
            }
            // Verification: lay out again and compare with what would have been reused.
            let fresh = self.inner().layout(tree, constraints, ctx)?;
            reuse::count(|s| s.verified += 1);
            if let Some(detail) = reuse::layout_difference(&node, &fresh) {
                reuse::report_mismatch(reuse::ReuseMismatch {
                    id: fresh.id,
                    label: fresh.label.clone(),
                    kind: reuse::MismatchKind::Layout,
                    detail,
                });
            }
            if let Some(ids) = interactive {
                reuse::splice_note(fresh.id, ids);
            }
            self.store_layout(tree, constraints, ctx, &fresh);
            if mode.trace {
                reuse::trace_layout(fresh.id, true);
            }
            return Ok(fresh);
        }
        let node = self.inner().layout(tree, constraints, ctx)?;
        reuse::count(|s| s.layouts_computed += 1);
        if mode.trace {
            reuse::trace_layout(node.id, false);
        }
        self.store_layout(tree, constraints, ctx, &node);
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
        // `Some((delta, fragment))` when a valid recording exists for this frame.
        let mut hit: Option<(Point, SceneFragment)> = None;
        let (mut marks, mut ring) = (None, None);
        if !mode.bypass && idle {
            let slot = tree.reuse.borrow();
            if let Some(entry) = slot
                .as_ref()
                .filter(|s| s.revision == self.revision())
                .and_then(|s| s.paint.as_ref())
                .filter(|e| {
                    e.epoch == epoch
                        && e.scale == ctx.scale_factor
                        && e.compact == ctx.compact
                        && e.focus == focus_inside(ctx, &e.ids)
                        && e.theme == *ctx.theme
                })
            {
                let delta = if entry.layout == *layout {
                    Some(Point::ZERO)
                } else {
                    reuse::moved_by(&entry.layout, layout)
                };
                if let Some(delta) = delta.filter(|_| canvas.fragment_fits(&entry.fragment)) {
                    hit = Some((delta, entry.fragment.clone()));
                    marks = entry.marks.map(|m| m.moved(delta));
                    ring = entry
                        .ring
                        .map(|r| crate::Rect::new(r.x + delta.x, r.y + delta.y, r.width, r.height));
                }
            }
        }
        if let Some((delta, fragment)) = hit.take_if(|_| !mode.verify) {
            let moved = delta != Point::ZERO;
            if canvas.insert_fragment_translated(&fragment, delta) {
                if let Some(marks) = marks {
                    crate::input::marks::report(marks);
                }
                if let Some(ring) = ring {
                    crate::input::ring::note(ring);
                }
                let commands = fragment.len() as u64;
                reuse::count(|s| {
                    s.paints_reused += 1;
                    s.commands_reused += commands;
                    s.paints_moved += u64::from(moved);
                });
                if mode.trace {
                    reuse::trace_paint(layout.id, true, moved);
                }
                return;
            }
        }
        let mark = canvas.begin_group();
        let (((), marks), ring) = crate::input::ring::nested(|| {
            crate::input::marks::nested(|| self.inner().draw(tree, layout, canvas, ctx))
        });
        let Some(fragment) = mark.and_then(|m| canvas.end_group(m)) else {
            reuse::count(|s| s.paints_recorded += 1);
            return;
        };
        if let Some((delta, cached)) = hit {
            // Verification: the cached recording (moved into place) must equal this one.
            reuse::count(|s| s.verified += 1);
            if let Some(expected) = cached.moved(delta) {
                if let Some(detail) = expected.difference(&fragment) {
                    reuse::report_mismatch(reuse::ReuseMismatch {
                        id: layout.id,
                        label: layout.label.clone(),
                        kind: reuse::MismatchKind::Paint,
                        detail,
                    });
                }
            }
            if mode.trace {
                reuse::trace_paint(layout.id, true, delta != Point::ZERO);
            }
        } else {
            reuse::count(|s| s.paints_recorded += 1);
            if mode.trace {
                reuse::trace_paint(layout.id, false, false);
            }
        }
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
            marks,
            ring,
        };
        let mut slot = tree.reuse.borrow_mut();
        let slot = slot.get_or_insert_with(ReuseSlot::default);
        slot.revision = self.revision();
        slot.paint = Some(entry);
    }
    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        let mode = reuse::mode();
        let replayable = mode.enabled && operation.is_read_only() && operation.replayable();
        if replayable && !mode.bypass && !tree.needs_tick() {
            let epochs = tree.subtree_epochs();
            let cached = tree
                .reuse
                .borrow()
                .as_ref()
                .filter(|s| s.revision == self.revision())
                .and_then(|s| s.operation.as_ref())
                .filter(|e| {
                    e.revision == self.revision() && e.epochs == epochs && e.root == layout.bounds
                })
                .map(|e| e.events.clone());
            if let Some(events) = cached {
                if !mode.verify {
                    reuse::count(|s| s.operations_reused += 1);
                    reuse::replay(&events, operation);
                    return;
                }
                let mut recorder = reuse::OpRecorder {
                    inner: operation,
                    events: Vec::new(),
                    poisoned: false,
                };
                self.inner().operate(tree, layout, &mut recorder);
                reuse::count(|s| s.verified += 1);
                if recorder.events != events {
                    reuse::report_mismatch(reuse::ReuseMismatch {
                        id: layout.id,
                        label: layout.label.clone(),
                        kind: reuse::MismatchKind::Operation,
                        detail: format!(
                            "{} cached vs {} fresh callbacks",
                            events.len(),
                            recorder.events.len()
                        ),
                    });
                }
                return;
            }
            let epochs = tree.subtree_epochs();
            let mut recorder = reuse::OpRecorder {
                inner: operation,
                events: Vec::new(),
                poisoned: false,
            };
            self.inner().operate(tree, layout, &mut recorder);
            if !recorder.poisoned {
                let events = recorder.events;
                let mut slot = tree.reuse.borrow_mut();
                let slot = slot.get_or_insert_with(ReuseSlot::default);
                slot.revision = self.revision();
                slot.operation = Some(reuse::OperationEntry {
                    revision: self.revision(),
                    epochs,
                    root: layout.bounds,
                    events,
                });
            }
            return;
        }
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
