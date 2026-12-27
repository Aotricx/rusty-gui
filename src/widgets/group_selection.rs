//! Selection for a tree shown as a flat, ordered list.
use crate::Modifiers;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// One row in preorder. Keys must be unique across groups and leaves.
#[derive(Debug, Clone)]
pub struct GroupRow<K> {
    key: K,
    depth: usize,
    expanded: Option<bool>,
    enabled: bool,
}

impl<K> GroupRow<K> {
    /// An item that can be acted on.
    pub fn leaf(key: K) -> Self {
        Self {
            key,
            depth: 0,
            expanded: None,
            enabled: true,
        }
    }
    /// A heading covering all following rows of greater depth.
    pub fn group(key: K, expanded: bool) -> Self {
        Self {
            expanded: Some(expanded),
            ..Self::leaf(key)
        }
    }
    /// Sets the indentation level, starting at zero.
    #[must_use]
    pub fn at_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
    /// Excludes this row from both direct and inherited selections.
    #[must_use]
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// Selection and keyboard cursor independent of the view's virtualization.
#[derive(Debug)]
pub struct GroupSelection<K> {
    rows: Vec<GroupRow<K>>,
    indices: HashMap<K, usize>,
    visible: Vec<bool>,
    parents: Vec<Option<usize>>,
    chosen: HashSet<K>,
    focus: Option<K>,
    anchor: Option<K>,
}

impl<K> Default for GroupSelection<K> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            indices: HashMap::new(),
            visible: Vec::new(),
            parents: Vec::new(),
            chosen: HashSet::new(),
            focus: None,
            anchor: None,
        }
    }
}

impl<K: Clone + Hash + Eq> GroupSelection<K> {
    /// Supplies all rows, including descendants of folded headings. Returns the number
    /// of previously selected leaves no longer selected. The cursor follows a fold up.
    pub fn sync(&mut self, rows: impl IntoIterator<Item = GroupRow<K>>) -> usize {
        let mut old: HashSet<_> = self.selected_leaves().cloned().collect();
        self.rows.clear();
        self.visible.clear();
        self.parents.clear();
        self.indices.clear();
        let mut stack = Vec::<usize>::new();
        for row in rows {
            while stack
                .last()
                .is_some_and(|&i| self.rows[i].depth >= row.depth)
            {
                stack.pop();
            }
            let parent = stack.last().copied();
            self.parents.push(parent);
            self.visible.push(
                parent.is_none_or(|i| self.visible[i] && self.rows[i].expanded == Some(true)),
            );
            let i = self.rows.len();
            if row.expanded.is_some() {
                stack.push(i);
            }
            self.indices.insert(row.key.clone(), i);
            self.rows.push(row);
        }
        self.chosen
            .retain(|k| self.indices.get(k).is_some_and(|&i| self.rows[i].enabled));
        self.anchor = self.anchor.take().filter(|k| self.target(k).is_some());
        let mut focus = self
            .focus
            .take()
            .and_then(|k| self.indices.get(&k).copied());
        while let Some(i) = focus {
            if self.visible[i] && self.rows[i].enabled {
                self.focus = Some(self.rows[i].key.clone());
                break;
            }
            focus = self.parents[i];
        }
        if !old.is_empty() {
            for key in self.selected_leaves() {
                old.remove(key);
            }
        }
        old.len()
    }

    fn target(&self, key: &K) -> Option<usize> {
        self.indices
            .get(key)
            .copied()
            .filter(|&i| self.visible[i] && self.rows[i].enabled)
    }

    /// Replaces the selection, toggles an explicit choice with the primary modifier,
    /// or extends from the anchor with Shift. Primary+Shift adds a range.
    pub fn select(&mut self, key: &K, modifiers: Modifiers) {
        let Some(end) = self.target(key) else { return };
        self.focus = Some(key.clone());
        if !modifiers.primary() {
            self.chosen.clear();
        }
        if let Some(start) = self
            .anchor
            .as_ref()
            .filter(|_| modifiers.shift)
            .and_then(|k| self.target(k))
        {
            for i in start.min(end)..=start.max(end) {
                let r = &self.rows[i];
                if self.visible[i]
                    && r.enabled
                    && (i == start || i == end || r.expanded != Some(true))
                {
                    self.chosen.insert(r.key.clone());
                }
            }
        } else {
            self.anchor = Some(key.clone());
            if !self.chosen.remove(key) {
                self.chosen.insert(key.clone());
            }
        }
    }
    /// Moves the keyboard cursor without changing the anchor or selection.
    pub fn set_focus(&mut self, key: &K) {
        if self.target(key).is_some() {
            self.focus = Some(key.clone());
        }
    }
    /// Clears the choices and range anchor but leaves the cursor in place.
    pub fn clear(&mut self) {
        self.chosen.clear();
        self.anchor = None;
    }
    /// Current visible cursor.
    pub fn focus(&self) -> Option<&K> {
        self.focus.as_ref()
    }
    /// Start of the next range.
    pub fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }
    // Flat views have no implicit leaves. Counting selections during paint must be constant time.
    pub(super) fn explicit_keys(&self) -> &HashSet<K> {
        &self.chosen
    }
    /// Whether the row itself was selected, independent of its ancestors.
    pub fn is_explicit(&self, key: &K) -> bool {
        self.chosen.contains(key)
    }
    /// Whether a row is selected, including leaves covered by a selected group.
    pub fn is_selected(&self, key: &K) -> bool {
        let Some(&i) = self.indices.get(key) else {
            return false;
        };
        if self.rows[i].expanded.is_some() {
            return self.is_explicit(key);
        }
        self.rows[i].enabled
            && std::iter::successors(Some(i), |&i| self.parents[i])
                .any(|i| self.is_explicit(&self.rows[i].key))
    }
    /// Unique eligible items in model order, including folded descendants.
    pub fn selected_leaves(&self) -> impl Iterator<Item = &K> {
        let mut covered = None;
        self.rows.iter().filter_map(move |r| {
            if covered.is_some_and(|depth| depth >= r.depth) {
                covered = None;
            }
            if !r.enabled {
                return None;
            }
            if r.expanded.is_some() {
                if covered.is_none() && self.is_explicit(&r.key) {
                    covered = Some(r.depth);
                }
                None
            } else {
                (covered.is_some() || self.is_explicit(&r.key)).then_some(&r.key)
            }
        })
    }
}
