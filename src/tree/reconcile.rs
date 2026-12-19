//! Keyed and positional reconciliation between declarative [`Element`] views and persistent [`Tree`] state.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::core::{ElementKey, Invalidation};
use crate::error::ReconcileError;
use crate::tree::element::Element;
use crate::tree::state::Tree;
use crate::widget::WidgetId;

/// Invalidation flags applied to a node whose subtree structure changed during reconciliation.
const STRUCTURAL_INVALIDATION: Invalidation = Invalidation {
    view: false,
    layout: true,
    paint: true,
    hit_test: true,
    accessibility: true,
};

/// Summary returned by [`Tree::reconcile`] and [`reconcile_children`].
///
/// Callers use `removed` to release focus, pointer capture, IME composition, and overlays
/// owned by any widget that was unmounted or replaced during reconciliation.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Every [`WidgetId`] removed or replaced during reconciliation (including descendants).
    pub removed: Vec<WidgetId>,
    /// `true` if any node was added, removed, replaced, or reordered.
    pub changed: bool,
}

impl ReconcileReport {
    /// Creates an empty report with no removals and `changed = false`.
    #[must_use]
    pub const fn unchanged() -> Self {
        Self {
            removed: Vec::new(),
            changed: false,
        }
    }

    /// Returns `true` if at least one widget ID was removed during reconciliation.
    #[must_use]
    pub fn has_removals(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Merges another report into `self`.
    pub fn merge(&mut self, mut other: Self) {
        self.removed.append(&mut other.removed);
        self.changed = self.changed || other.changed;
    }
}

/// Validates that no two siblings in `elements` share an explicit [`ElementKey`],
/// and recursively validates every descendant sibling list.
pub(crate) fn validate_sibling_keys<M>(elements: &[Element<'_, M>]) -> Result<(), ReconcileError> {
    validate_direct_sibling_keys(elements)?;
    for element in elements {
        element.as_widget().validate_keys()?;
    }
    Ok(())
}

/// Validates uniqueness of explicit [`ElementKey`] values among direct siblings in `elements`.
fn validate_direct_sibling_keys<M>(elements: &[Element<'_, M>]) -> Result<(), ReconcileError> {
    let mut seen: HashSet<&ElementKey> = HashSet::new();
    for element in elements {
        if let Some(key) = element.element_key() {
            if !seen.insert(key) {
                return Err(ReconcileError::DuplicateKey(key.to_string()));
            }
        }
    }
    Ok(())
}

impl Tree {
    /// Reconciles this persistent [`Tree`] in place against a freshly built declarative `element`.
    ///
    /// Reconciliation is atomic with respect to key validation: if any sibling list in `element`
    /// contains duplicate explicit keys, `Err(ReconcileError::DuplicateKey(_))` is returned and
    /// `self` is left completely unmodified.
    ///
    /// When the root tag and explicit key match, `self.id` and `self.state` are preserved and
    /// children are reconciled recursively. Otherwise, `self.id` and all descendant IDs are
    /// recorded in [`ReconcileReport::removed`] and `self` is replaced with [`Tree::new`].
    pub fn reconcile<M>(
        &mut self,
        element: &Element<'_, M>,
    ) -> Result<ReconcileReport, ReconcileError> {
        element.as_widget().validate_keys()?;
        self.reconcile_validated(element)
    }

    /// Reconciles `self` against an `element` whose key uniqueness has already been validated.
    fn reconcile_validated<M>(
        &mut self,
        element: &Element<'_, M>,
    ) -> Result<ReconcileReport, ReconcileError> {
        let keys_match = self.key.as_ref() == element.element_key();
        let tags_match = self.tag == element.tag();

        if !keys_match || !tags_match {
            let mut report = ReconcileReport {
                removed: Vec::new(),
                changed: true,
            };
            self.collect_ids(&mut report.removed);
            *self = Tree::new(element);
            return Ok(report);
        }

        if element.as_widget().reuses_subtree(self) {
            crate::tree::reuse::count(|s| s.reconciles_skipped += 1);
            return Ok(ReconcileReport::unchanged());
        }
        let child_report = element.as_widget().diff_children(&mut self.children)?;
        if child_report.changed {
            self.mark_dirty(STRUCTURAL_INVALIDATION);
        }
        element.as_widget().reconciled(self);
        Ok(child_report)
    }
}

/// Reconciles a persistent sibling list `children` against declarative `elements`.
///
/// Matching rules:
/// 1. Explicit sibling keys in `elements` must be unique; duplicates return
///    `Err(ReconcileError::DuplicateKey(_))` without modifying `children`.
/// 2. Keyed elements match previously keyed siblings with the same [`ElementKey`] across
///    arbitrary reorders.
/// 3. Unkeyed elements match previously unkeyed siblings in positional order, preserving static
///    chrome around dynamic keyed runs.
/// 4. Matched nodes whose widget [`TypeId`](std::any::TypeId) tag changed are replaced with
///    fresh state and a new [`WidgetId`], reporting the old node and its descendants in
///    [`ReconcileReport::removed`].
/// 5. Unmatched old siblings and all of their descendants are reported in
///    [`ReconcileReport::removed`] in their original sibling order.
pub fn reconcile_children<M>(
    children: &mut Vec<Tree>,
    elements: &[Element<'_, M>],
) -> Result<ReconcileReport, ReconcileError> {
    validate_sibling_keys(elements)?;
    reconcile_children_validated(children, elements)
}

/// Internal O(N) sibling reconciliation helper that validates direct sibling keys and assumes
/// subtree key uniqueness has already been checked by [`Tree::reconcile`] or [`reconcile_children`].
pub(crate) fn reconcile_children_validated<M>(
    children: &mut Vec<Tree>,
    elements: &[Element<'_, M>],
) -> Result<ReconcileReport, ReconcileError> {
    validate_direct_sibling_keys(elements)?;

    let old_children = std::mem::take(children);
    let old_len = old_children.len();

    let mut old_keyed: HashMap<ElementKey, VecDeque<(usize, Tree)>> = HashMap::new();
    let mut old_unkeyed: VecDeque<(usize, Tree)> = VecDeque::new();

    for (old_index, child) in old_children.into_iter().enumerate() {
        if let Some(key) = child.key.clone() {
            old_keyed
                .entry(key)
                .or_default()
                .push_back((old_index, child));
        } else {
            old_unkeyed.push_back((old_index, child));
        }
    }

    let mut report = ReconcileReport::unchanged();
    let mut next_children = Vec::with_capacity(elements.len());

    if old_len != elements.len() {
        report.changed = true;
    }

    for (new_index, element) in elements.iter().enumerate() {
        let matched = match element.element_key() {
            Some(key) => old_keyed.get_mut(key).and_then(VecDeque::pop_front),
            None => old_unkeyed.pop_front(),
        };

        match matched {
            Some((old_index, mut existing)) => {
                if old_index != new_index {
                    report.changed = true;
                }
                let node_report = existing.reconcile_validated(element)?;
                report.merge(node_report);
                next_children.push(existing);
            }
            None => {
                report.changed = true;
                next_children.push(Tree::new(element));
            }
        }
    }

    // Gather every leftover old sibling in deterministic original-index order.
    let mut leftovers: Vec<(usize, Tree)> = Vec::new();
    leftovers.extend(old_unkeyed);
    for queue in old_keyed.into_values() {
        leftovers.extend(queue);
    }
    if !leftovers.is_empty() {
        report.changed = true;
        leftovers.sort_by_key(|(old_index, _)| *old_index);
        for (_, removed_tree) in leftovers {
            removed_tree.collect_ids(&mut report.removed);
        }
    }

    *children = next_children;
    Ok(report)
}
