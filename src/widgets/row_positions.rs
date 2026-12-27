//! Stable reading anchors for variable-height content.
use crate::collections::{Bias, Dimension, Item, SumTree, Summary};
use std::{collections::HashMap, hash::Hash, ops::Range, rc::Rc};

/// One row's vertical extent (height plus the gap below it) in the height index.
#[derive(Clone)]
pub(super) struct Extent(pub(super) f32);
/// Row count and total extent of a run of rows.
#[derive(Clone, Default)]
pub(super) struct Extents {
    rows: usize,
    height: f64,
}
impl Summary for Extents {
    fn add_summary(&mut self, other: &Self) {
        self.rows += other.rows;
        self.height += other.height;
    }
}
impl Item for Extent {
    type Summary = Extents;
    fn summary(&self) -> Extents {
        Extents {
            rows: 1,
            height: self.0.into(),
        }
    }
}
/// Row index dimension.
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
pub(super) struct RowIndex(pub(super) usize);
impl Dimension<Extents> for RowIndex {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.rows;
    }
}
/// Accumulate in double precision but compare in the same logical pixels as
/// Rect and ScrollState. Otherwise a rounded row top can seek to its predecessor.
#[derive(Clone, Copy, Default)]
pub(super) struct Offset(pub(super) f64);
impl PartialEq for Offset {
    fn eq(&self, other: &Self) -> bool {
        self.0 as f32 == other.0 as f32
    }
}
impl PartialOrd for Offset {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        (self.0 as f32).partial_cmp(&(other.0 as f32))
    }
}
impl Dimension<Extents> for Offset {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.height;
    }
}

/// Where a requested row should sit in the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAlign {
    /// Place its top at the start of the viewport.
    Start,
    /// Center it vertically.
    Center,
    /// Place its bottom at the end of the viewport.
    End,
}

/// A reading position. The old order is shared, so capturing it takes constant
/// space even when many rows are about to disappear.
#[derive(Clone, Debug)]
pub struct RowAnchor<K> {
    order: Rc<[K]>,
    index: usize,
    inset: f32,
}
impl<K> RowAnchor<K> {
    /// First visible row.
    pub fn key(&self) -> &K {
        &self.order[self.index]
    }
    /// Logical pixels scrolled into this row.
    pub fn inset(&self) -> f32 {
        self.inset
    }
}

/// An ordered height index. Heights include any space after the row.
/// Replacing all keys takes linear time. Measuring or locating a row takes
/// logarithmic time. Capture an anchor before updating the content and restore
/// it afterwards, clamping the result to the new viewport's scroll range.
pub struct RowPositions<K> {
    order: Rc<[K]>,
    indices: HashMap<K, usize>,
    heights: HashMap<K, f32>,
    tree: SumTree<Extent>,
    estimate: f32,
    width: Option<f32>,
}

impl<K: Clone + Eq + Hash> RowPositions<K> {
    /// Starts empty, with a positive estimate for unmeasured rows.
    pub fn new(estimate: f32) -> Self {
        Self {
            order: Rc::from([]),
            indices: HashMap::new(),
            heights: HashMap::new(),
            tree: SumTree::new(),
            estimate: if estimate.is_finite() {
                estimate.max(1.)
            } else {
                1.
            },
            width: None,
        }
    }

    /// Sets the order. The first occurrence wins and surviving keys keep their measurements.
    pub fn replace(&mut self, keys: impl IntoIterator<Item = K>) {
        self.indices.clear();
        let mut order = Vec::new();
        for key in keys {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                self.indices.entry(key.clone())
            {
                entry.insert(order.len());
                order.push(key);
            }
        }
        self.order = order.into();
        self.heights.retain(|k, _| self.indices.contains_key(k));
        self.rebuild();
    }

    pub(super) fn set_estimate(&mut self, height: f32) {
        if self.estimate != height {
            self.estimate = height;
            self.heights.clear();
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.tree = self
            .order
            .iter()
            .map(|key| Extent(self.height(key)))
            .collect();
    }

    /// Discards stale measurements when the available width changes.
    pub fn set_width(&mut self, width: f32) {
        if self.width.replace(width).is_some_and(|w| w != width) {
            self.invalidate_all();
        }
    }

    /// Returns all rows to the estimate, for example after changing font sizes.
    pub fn invalidate_all(&mut self) {
        if !self.heights.is_empty() {
            self.heights.clear();
            self.rebuild();
        }
    }

    /// Records the actual extent of an existing row. Ignores invalid sizes.
    pub fn measure(&mut self, key: &K, height: f32) {
        if let Some(i) = self.index(key) {
            if height.is_finite() && height > 0. && self.height(key) != height {
                self.heights.insert(key.clone(), height);
                self.tree
                    .splice(RowIndex(i)..RowIndex(i + 1), [Extent(height)]);
            }
        }
    }

    /// Current keys in display order.
    pub fn keys(&self) -> &[K] {
        &self.order
    }

    /// Current zero-based position of a key.
    pub fn index(&self, key: &K) -> Option<usize> {
        self.indices.get(key).copied()
    }

    pub(super) fn height(&self, key: &K) -> f32 {
        self.heights.get(key).copied().unwrap_or(self.estimate)
    }

    /// Top of a row, or total content height for indices past the end.
    pub fn top(&self, index: usize) -> f32 {
        if index >= self.order.len() {
            return self.tree.summary().height as f32;
        }
        let mut cursor = self.tree.cursor();
        cursor.seek(&RowIndex(index), Bias::Right);
        cursor.start::<Offset>().0 as f32
    }

    fn locate(&self, y: f32, bias: Bias) -> usize {
        let mut cursor = self.tree.cursor();
        cursor.seek(&Offset(y.into()), bias);
        cursor.start::<RowIndex>().0
    }

    /// Indices intersecting the half-open interval from y to y + height.
    pub fn visible_range(&self, y: f32, height: f32) -> Range<usize> {
        let first = self.locate(y.max(0.), Bias::Right);
        if height <= 0. || y + height <= 0. || first >= self.order.len() {
            return first..first;
        }
        let end = self.locate(y + height, Bias::Left) + 1;
        first..end.min(self.order.len())
    }

    /// Saves the key and inset at a content offset, if it intersects a row.
    pub fn anchor(&self, y: f32) -> Option<RowAnchor<K>> {
        let index = self.locate(y.max(0.), Bias::Right);
        self.order.get(index)?;
        Some(RowAnchor {
            order: self.order.clone(),
            index,
            inset: (y - self.top(index)).max(0.),
        })
    }

    /// Restores a reading position. If deleted, use the nearest surviving
    /// neighbor's top, preferring the following row on ties.
    pub fn restore(&self, anchor: &RowAnchor<K>) -> Option<f32> {
        if let Some(i) = self.index(anchor.key()) {
            let height = self.height(anchor.key());
            return Some(
                self.top(i)
                    + if anchor.inset < height {
                        anchor.inset
                    } else {
                        0.
                    },
            );
        }
        for distance in 1..anchor.order.len() {
            let after = anchor.order.get(anchor.index + distance);
            let before = anchor.index.checked_sub(distance).map(|i| &anchor.order[i]);
            if let Some(i) = after.into_iter().chain(before).find_map(|k| self.index(k)) {
                return Some(self.top(i));
            }
        }
        None
    }

    /// Scroll offset that places the requested row in a viewport of this height.
    pub fn reveal(&self, key: &K, align: RowAlign, height: f32) -> Option<f32> {
        let top = self.top(self.index(key)?);
        let delta = self.height(key) - height;
        let y = top
            + match align {
                RowAlign::Start => 0.,
                RowAlign::Center => delta / 2.,
                RowAlign::End => delta,
            };
        Some(y.clamp(0., (self.top(self.order.len()) - height).max(0.)))
    }
}
