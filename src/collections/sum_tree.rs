//! A B+tree whose nodes cache a monoidal [`Summary`] of everything below them.
//!
//! Items live in the leaves in sequence order. Every node stores the
//! [`Summary`] of its subtree, so any monotone projection of those summaries
//! (a [`Dimension`]: item count, total height, byte offset, line count, ...)
//! can be searched in `O(log n)`.
//!
//! # Sharing model
//!
//! Children are held in [`Arc`]s. Cloning a tree is `O(1)` and every edit
//! copies only the `O(log n)` nodes on the touched path, so old versions stay
//! valid snapshots (persistent / copy-on-write). `Arc` rather than `Rc` keeps
//! trees `Send + Sync` when their items are, so a snapshot can be handed to a
//! background task (syntax highlighting, search) while the UI thread keeps
//! editing; the atomic refcount cost is negligible next to node copying.
//!
//! # Complexity
//!
//! With branching factor `B` (16) and `n` items:
//!
//! | operation | cost |
//! |---|---|
//! | [`SumTree::push`], [`SumTree::append`], [`SumTree::split_off`], [`SumTree::slice`], [`SumTree::splice`] | `O(B log n)` |
//! | [`SumTree::from_items`] | `O(n)` |
//! | [`Cursor::seek`] to a later position | `O(B log d)` for a jump over `d` items, amortized `O(1)` for sequential seeks |
//! | [`Cursor::seek`] backwards / from the end | `O(B log n)` |
//! | [`Cursor::advance`] | amortized `O(1)` |
//! | [`Cursor::retreat`] | `O(B)` |
//! | [`Cursor::start`] / [`Cursor::end`] in any dimension | `O(1)` |
//! | clone | `O(1)` |
//!
//! # Fill invariant
//!
//! Every node except the root holds at least `MAX / 2` entries (items in a
//! leaf, children in an internal node), and an internal root has at least two
//! children. Splits repair the spines they cut and joins merge or redistribute
//! under-filled neighbours, so the invariant holds after every edit and the
//! tree height stays within `log_8(n)`. [`SumTree::is_well_formed`] checks it.
use std::{cmp::Ordering, fmt, ops::Range, sync::Arc};

/// Maximum number of items in a leaf and children in an internal node.
const MAX: usize = 16;
/// Minimum entries of every non-root node.
const MIN: usize = MAX / 2;

/// A value that can be accumulated over a sequence of items.
///
/// `add_summary` must be associative and `Self::default()` its identity, i.e.
/// `Summary` is a monoid. `self` is the summary of the earlier items and
/// `other` of the items that follow them (order matters for things like
/// "length of the last line").
pub trait Summary: Clone + Default {
    /// Appends the summary of the items that follow the ones summarized by `self`.
    fn add_summary(&mut self, other: &Self);
}

/// An element stored in a [`SumTree`].
pub trait Item: Clone {
    /// The monoid describing one item.
    type Summary: Summary;
    /// Summarizes this item.
    fn summary(&self) -> Self::Summary;
}

/// A monotone projection of a summary, used to seek and split by position.
///
/// Accumulating the summaries of a prefix of the sequence must give a value
/// that never decreases (per `PartialOrd`) as the prefix grows.
pub trait Dimension<S: Summary>: Clone + Default + PartialOrd {
    /// Accumulates the summary of the next run of items.
    fn add_summary(&mut self, summary: &S);
}

/// Every partially ordered summary is also a dimension of itself.
impl<S: Summary + PartialOrd> Dimension<S> for S {
    fn add_summary(&mut self, summary: &S) {
        Summary::add_summary(self, summary);
    }
}

/// How a seek or split resolves a target that lies exactly on an item boundary.
///
/// Items are located by their end position `e`: `Left` selects the first item
/// with `e >= target` (a boundary belongs to the item that ends there), `Right`
/// the first item with `e > target` (a boundary belongs to the item that
/// starts there; zero-sized items at the target stay on the left).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bias {
    /// Prefer the item ending at the target.
    Left,
    /// Prefer the item starting at the target.
    Right,
}

fn before<D: PartialOrd>(end: &D, target: &D, bias: Bias) -> bool {
    match end.partial_cmp(target) {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => bias == Bias::Right,
        _ => false,
    }
}

#[derive(Clone)]
enum Node<T: Item> {
    Leaf {
        items: Vec<T>,
        summaries: Vec<T::Summary>,
        summary: T::Summary,
    },
    Internal {
        children: Vec<Arc<Node<T>>>,
        summary: T::Summary,
        height: u8,
    },
}

fn total<'a, S: Summary + 'a>(parts: impl Iterator<Item = &'a S>) -> S {
    let mut sum = S::default();
    for p in parts {
        sum.add_summary(p);
    }
    sum
}

impl<T: Item> Node<T> {
    fn leaf(items: Vec<T>) -> Arc<Self> {
        let summaries: Vec<_> = items.iter().map(Item::summary).collect();
        let summary = total(summaries.iter());
        Arc::new(Self::Leaf {
            items,
            summaries,
            summary,
        })
    }
    fn internal(children: Vec<Arc<Self>>) -> Arc<Self> {
        let height = children.first().map_or(1, |c| c.height() + 1);
        let summary = total(children.iter().map(|c| c.summary()));
        Arc::new(Self::Internal {
            children,
            summary,
            height,
        })
    }
    fn summary(&self) -> &T::Summary {
        match self {
            Self::Leaf { summary, .. } | Self::Internal { summary, .. } => summary,
        }
    }
    fn height(&self) -> u8 {
        match self {
            Self::Leaf { .. } => 0,
            Self::Internal { height, .. } => *height,
        }
    }
    fn is_leaf(&self) -> bool {
        matches!(self, Self::Leaf { .. })
    }
    fn first_item(&self) -> Option<&T> {
        match self {
            Self::Leaf { items, .. } => items.first(),
            Self::Internal { children, .. } => children.first().and_then(|c| c.first_item()),
        }
    }
    fn last_item(&self) -> Option<&T> {
        match self {
            Self::Leaf { items, .. } => items.last(),
            Self::Internal { children, .. } => children.last().and_then(|c| c.last_item()),
        }
    }
    fn entries(&self) -> usize {
        match self {
            Self::Leaf { items, .. } => items.len(),
            Self::Internal { children, .. } => children.len(),
        }
    }
    fn verify(&self, is_root: bool) -> bool {
        let fill = self.entries();
        let fill_ok = fill <= MAX && (is_root || fill >= MIN);
        fill_ok
            && match self {
                Self::Leaf {
                    items, summaries, ..
                } => !items.is_empty() && items.len() == summaries.len(),
                Self::Internal {
                    children, height, ..
                } => {
                    (!is_root || children.len() >= 2)
                        && children
                            .iter()
                            .all(|c| c.height() + 1 == *height && c.verify(false))
                }
            }
    }
}

/// Unwraps an `Arc`, cloning the node only if it is still shared.
fn take<T: Item>(node: Arc<Node<T>>) -> Node<T> {
    Arc::try_unwrap(node).unwrap_or_else(|shared| (*shared).clone())
}

fn into_children<T: Item>(node: Arc<Node<T>>) -> Vec<Arc<Node<T>>> {
    match take(node) {
        Node::Internal { children, .. } => children,
        Node::Leaf { .. } => Vec::new(),
    }
}

fn leaves<T: Item>(mut items: Vec<T>) -> Vec<Arc<Node<T>>> {
    if items.len() <= MAX {
        vec![Node::leaf(items)]
    } else {
        let right = items.split_off(items.len() / 2);
        vec![Node::leaf(items), Node::leaf(right)]
    }
}

/// Builds one or two internal nodes from `children` (all of one height),
/// first merging under-filled children with their neighbours.
fn internals<T: Item>(children: Vec<Arc<Node<T>>>) -> Vec<Arc<Node<T>>> {
    let mut children = fix_children(children);
    if children.len() <= MAX {
        vec![Node::internal(children)]
    } else {
        let right = children.split_off(children.len() / 2);
        vec![Node::internal(children), Node::internal(right)]
    }
}

/// Merges or rebalances every under-filled child (fewer than [`MIN`] entries)
/// with a neighbour until none is left or only one child remains. The children
/// must all have the same height, and their own descendants must already be
/// well filled.
fn fix_children<T: Item>(mut children: Vec<Arc<Node<T>>>) -> Vec<Arc<Node<T>>> {
    while children.len() > 1 {
        let Some(i) = children.iter().position(|c| c.entries() < MIN) else {
            break;
        };
        let j = if i + 1 < children.len() { i + 1 } else { i - 1 };
        let lo = i.min(j);
        let right = children.remove(lo + 1);
        let left = children.remove(lo);
        for (k, node) in join_equal(left, right).into_iter().enumerate() {
            children.insert(lo + k, node);
        }
    }
    children
}

/// Joins two nodes of equal height into one or two nodes (two only when the
/// combined entries exceed [`MAX`], so each is then at least half full).
fn join_equal<T: Item>(a: Arc<Node<T>>, b: Arc<Node<T>>) -> Vec<Arc<Node<T>>> {
    if a.is_leaf() {
        let (Node::Leaf { items: mut x, .. }, Node::Leaf { items: y, .. }) = (take(a), take(b))
        else {
            return Vec::new();
        };
        x.extend(y);
        return leaves(x);
    }
    let mut x = into_children(a);
    x.extend(into_children(b));
    internals(x)
}

/// Joins two trees; the result is one or two nodes of height `max(ha, hb)`.
/// Descendants of the inputs must be well filled; the inputs themselves may
/// be under-filled.
fn concat<T: Item>(a: Arc<Node<T>>, b: Arc<Node<T>>) -> Vec<Arc<Node<T>>> {
    let (ha, hb) = (a.height(), b.height());
    if ha == hb {
        join_equal(a, b)
    } else if ha > hb {
        let mut children = into_children(a);
        let Some(last) = children.pop() else {
            return vec![b];
        };
        children.extend(concat(last, b));
        internals(children)
    } else {
        let mut children = into_children(b);
        if children.is_empty() {
            return vec![a];
        }
        let first = children.remove(0);
        let mut joined = concat(a, first);
        joined.extend(children);
        internals(joined)
    }
}

type Pair<T> = (Option<Arc<Node<T>>>, Option<Arc<Node<T>>>);

/// Splits before the first item whose end is not `before` the target. Heights
/// of the returned halves match the input node's height.
fn split_node<T: Item, D: Dimension<T::Summary>>(
    node: Arc<Node<T>>,
    mut acc: D,
    target: &D,
    bias: Bias,
) -> Pair<T> {
    match &*node {
        Node::Leaf { summaries, .. } => {
            let mut idx = summaries.len();
            for (i, s) in summaries.iter().enumerate() {
                let mut end = acc.clone();
                end.add_summary(s);
                if !before(&end, target, bias) {
                    idx = i;
                    break;
                }
                acc = end;
            }
            if idx == summaries.len() {
                return (Some(node), None);
            }
            if idx == 0 {
                return (None, Some(node));
            }
            let Node::Leaf { mut items, .. } = take(node) else {
                return (None, None);
            };
            let right = items.split_off(idx);
            (Some(Node::leaf(items)), Some(Node::leaf(right)))
        }
        Node::Internal { children, .. } => {
            let mut idx = children.len();
            for (i, c) in children.iter().enumerate() {
                let mut end = acc.clone();
                end.add_summary(c.summary());
                if !before(&end, target, bias) {
                    idx = i;
                    break;
                }
                acc = end;
            }
            if idx == children.len() {
                return (Some(node), None);
            }
            let mut left = into_children(node);
            let mut right = left.split_off(idx);
            let child = right.remove(0);
            let (l, r) = split_node(child, acc, target, bias);
            left.extend(l);
            if let Some(r) = r {
                right.insert(0, r);
            }
            // The cut spine may have produced under-filled children; repair them
            // so every proper descendant of each half stays well filled.
            let wrap =
                |v: Vec<Arc<Node<T>>>| (!v.is_empty()).then(|| Node::internal(fix_children(v)));
            (wrap(left), wrap(right))
        }
    }
}

/// Splits `n` entries into the fewest groups of at most [`MAX`], as evenly as
/// possible (so every group but a lone one holds at least [`MIN`]).
fn even_groups(n: usize) -> impl Iterator<Item = usize> {
    let groups = n.div_ceil(MAX).max(1);
    (0..groups).map(move |g| n / groups + usize::from(g < n % groups))
}

fn normalize<T: Item>(mut root: Option<Arc<Node<T>>>) -> Option<Arc<Node<T>>> {
    loop {
        match root.as_deref() {
            Some(Node::Internal { children, .. }) if children.len() == 1 => {
                root = children.first().cloned();
            }
            _ => return root,
        }
    }
}

/// An immutable-ish, persistent sequence of `T` with `O(log n)` seeking by any
/// [`Dimension`] of its summaries. See the [module docs](self).
pub struct SumTree<T: Item> {
    root: Option<Arc<Node<T>>>,
}

impl<T: Item> Clone for SumTree<T> {
    fn clone(&self) -> Self {
        Self {
            root: self.root.clone(),
        }
    }
}
impl<T: Item> Default for SumTree<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T: Item + fmt::Debug> fmt::Debug for SumTree<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}
impl<T: Item> FromIterator<T> for SumTree<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::from_items(iter.into_iter().collect())
    }
}

impl<T: Item> SumTree<T> {
    /// An empty tree.
    pub fn new() -> Self {
        Self { root: None }
    }
    /// Builds a balanced tree bottom-up in `O(n)`; every node is at least
    /// half full.
    pub fn from_items(items: Vec<T>) -> Self {
        if items.is_empty() {
            return Self::new();
        }
        let mut level: Vec<Arc<Node<T>>> = Vec::new();
        let mut it = items.into_iter();
        for size in even_groups(it.len()) {
            level.push(Node::leaf(it.by_ref().take(size).collect()));
        }
        while level.len() > 1 {
            let mut next = Vec::with_capacity(level.len() / MIN + 1);
            let mut it = level.into_iter();
            for size in even_groups(it.len()) {
                next.push(Node::internal(it.by_ref().take(size).collect()));
            }
            level = next;
        }
        Self {
            root: normalize(level.pop()),
        }
    }
    /// `true` when the tree holds no items.
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }
    /// The summary of all items (`Default` when empty).
    pub fn summary(&self) -> T::Summary {
        self.root
            .as_ref()
            .map_or_else(T::Summary::default, |r| r.summary().clone())
    }
    /// First item, if any.
    pub fn first(&self) -> Option<&T> {
        self.root.as_ref().and_then(|r| r.first_item())
    }
    /// Last item, if any.
    pub fn last(&self) -> Option<&T> {
        self.root.as_ref().and_then(|r| r.last_item())
    }
    /// Checks cached heights, node sizes and the half-full fill invariant; for tests and debugging.
    pub fn is_well_formed(&self) -> bool {
        self.root.as_ref().is_none_or(|r| r.verify(true))
    }
    /// Appends one item.
    pub fn push(&mut self, item: T) {
        self.append(Self {
            root: Some(Node::leaf(vec![item])),
        });
    }
    /// Appends every item of `iter` (bulk-built, then joined).
    pub fn extend(&mut self, iter: impl IntoIterator<Item = T>) {
        self.append(Self::from_items(iter.into_iter().collect()));
    }
    /// Concatenates `other` after `self`, consuming it.
    pub fn append(&mut self, other: Self) {
        let root = match (self.root.take(), other.root) {
            (None, b) => b,
            (a, None) => a,
            (Some(a), Some(b)) => {
                let mut parts = concat(a, b);
                if parts.len() == 1 {
                    parts.pop()
                } else {
                    Some(Node::internal(parts))
                }
            }
        };
        self.root = normalize(root);
    }
    /// Splits before the item selected by `target`/`bias` (see [`Bias`]).
    /// `self` keeps the head, the tail is returned.
    pub fn split_off<D: Dimension<T::Summary>>(&mut self, target: &D, bias: Bias) -> Self {
        let Some(root) = self.root.take() else {
            return Self::new();
        };
        let (l, r) = split_node(root, D::default(), target, bias);
        self.root = normalize(l);
        Self { root: normalize(r) }
    }
    /// Splits into `(head, tail)`; see [`SumTree::split_off`].
    pub fn split_at<D: Dimension<T::Summary>>(mut self, target: &D, bias: Bias) -> (Self, Self) {
        let tail = self.split_off(target, bias);
        (self, tail)
    }
    /// A structurally shared copy of the items whose end lies in `(range.start, range.end]`
    /// (items are selected with [`Bias::Right`] at both ends).
    pub fn slice<D: Dimension<T::Summary>>(&self, range: Range<D>) -> Self {
        let mut t = self.clone();
        t.split_off(&range.end, Bias::Right);
        t.split_off(&range.start, Bias::Right)
    }
    /// Replaces the items selected by `range` ([`Bias::Right`] at both ends)
    /// with `new`. An empty range inserts; empty `new` removes.
    pub fn splice<D: Dimension<T::Summary>>(
        &mut self,
        range: Range<D>,
        new: impl IntoIterator<Item = T>,
    ) {
        let right = self.split_off(&range.end, Bias::Right);
        self.split_off(&range.start, Bias::Right);
        self.extend(new);
        self.append(right);
    }
    /// Removes the items selected by `range`; see [`SumTree::splice`].
    pub fn remove_range<D: Dimension<T::Summary>>(&mut self, range: Range<D>) {
        self.splice(range, std::iter::empty());
    }
    /// Inserts `items` before the item at `at`.
    pub fn insert_at<D: Dimension<T::Summary>>(
        &mut self,
        at: D,
        items: impl IntoIterator<Item = T>,
    ) {
        let right = self.split_off(&at, Bias::Right);
        self.extend(items);
        self.append(right);
    }
    /// A cursor positioned on the first item.
    pub fn cursor(&self) -> Cursor<'_, T> {
        let mut c = Cursor {
            tree: self,
            stack: Vec::new(),
            at_end: true,
        };
        c.seek_to_start();
        c
    }
    /// Iterates items in order.
    pub fn iter(&self) -> Cursor<'_, T> {
        self.cursor()
    }
}

/// One level of a cursor's path from the root to the current leaf item.
struct Frame<'a, T: Item> {
    node: &'a Node<T>,
    /// Child (or item) index the path takes at this node.
    idx: usize,
    /// Summary of everything before this node.
    base: T::Summary,
    /// Summary of everything before child (or item) `idx`.
    before: T::Summary,
}

/// A position in a [`SumTree`] that can seek by any [`Dimension`], step to
/// neighbours, and report where the current item starts and ends.
///
/// A cursor is either on an item or *at the end* (past the last item), which is
/// also where a seek that overshoots lands. It is also an [`Iterator`] that
/// yields the current item and then advances.
///
/// The cursor keeps the summary of everything before the current item, so
/// [`Cursor::start`] and [`Cursor::end`] are `O(1)` in every dimension, and a
/// [`Cursor::seek`] that moves forward resumes from the current position
/// instead of the root.
pub struct Cursor<'a, T: Item> {
    tree: &'a SumTree<T>,
    stack: Vec<Frame<'a, T>>,
    at_end: bool,
}

impl<'a, T: Item> Cursor<'a, T> {
    /// Moves to the first item (or the end, for an empty tree).
    pub fn seek_to_start(&mut self) {
        self.stack.clear();
        self.at_end = true;
        if let Some(root) = &self.tree.root {
            self.descend_first(root, T::Summary::default());
        }
    }
    /// Moves past the last item.
    pub fn seek_to_end(&mut self) {
        self.stack.clear();
        self.at_end = true;
    }
    fn descend_first(&mut self, mut node: &'a Node<T>, base: T::Summary) {
        loop {
            self.stack.push(Frame {
                node,
                idx: 0,
                base: base.clone(),
                before: base.clone(),
            });
            match node {
                Node::Leaf { items, .. } => {
                    if items.is_empty() {
                        self.stack.clear();
                        self.at_end = true;
                    } else {
                        self.at_end = false;
                    }
                    return;
                }
                Node::Internal { children, .. } => match children.first() {
                    Some(c) => node = c,
                    None => {
                        self.stack.clear();
                        self.at_end = true;
                        return;
                    }
                },
            }
        }
    }
    fn descend_last(&mut self, mut node: &'a Node<T>, mut base: T::Summary) {
        loop {
            match node {
                Node::Leaf { summaries, .. } => {
                    let idx = summaries.len().saturating_sub(1);
                    let mut before = base.clone();
                    summaries[..idx]
                        .iter()
                        .for_each(|s| Summary::add_summary(&mut before, s));
                    self.stack.push(Frame {
                        node,
                        idx,
                        base,
                        before,
                    });
                    self.at_end = summaries.is_empty();
                    return;
                }
                Node::Internal { children, .. } => {
                    let Some(last) = children.last() else {
                        return;
                    };
                    let idx = children.len() - 1;
                    let mut before = base.clone();
                    children[..idx]
                        .iter()
                        .for_each(|c| Summary::add_summary(&mut before, c.summary()));
                    self.stack.push(Frame {
                        node,
                        idx,
                        base,
                        before: before.clone(),
                    });
                    base = before;
                    node = last;
                }
            }
        }
    }
    /// The item under the cursor; `None` at the end.
    pub fn item(&self) -> Option<&'a T> {
        match self.stack.last() {
            Some(Frame {
                node: Node::Leaf { items, .. },
                idx,
                ..
            }) if !self.at_end => items.get(*idx),
            _ => None,
        }
    }
    /// `true` when positioned past the last item.
    pub fn is_at_end(&self) -> bool {
        self.at_end
    }
    /// Moves to the next item. Returns `false` (and sits at the end) if there is none.
    pub fn advance(&mut self) -> bool {
        if self.at_end {
            return false;
        }
        // Step within the leaf, then climb to the first ancestor with a next child.
        let mut climbing = false;
        while let Some(frame) = self.stack.last_mut() {
            let (len, passed) = match frame.node {
                Node::Leaf { items, summaries, .. } => (items.len(), &summaries[frame.idx]),
                Node::Internal { children, .. } => {
                    (children.len(), children[frame.idx].summary())
                }
            };
            Summary::add_summary(&mut frame.before, passed);
            if frame.idx + 1 < len {
                frame.idx += 1;
                if let Node::Internal { children, .. } = frame.node {
                    let child = &children[frame.idx];
                    let base = frame.before.clone();
                    self.descend_first(child, base);
                }
                return true;
            }
            self.stack.pop();
            climbing = true;
        }
        debug_assert!(climbing);
        self.at_end = true;
        false
    }
    /// Moves to the previous item (from the end: the last item). Returns
    /// `false` and stays put on the first item.
    pub fn retreat(&mut self) -> bool {
        if self.at_end {
            self.stack.clear();
            if let Some(root) = &self.tree.root {
                self.descend_last(root, T::Summary::default());
            }
            return !self.at_end;
        }
        if self.stack.iter().all(|f| f.idx == 0) {
            return false;
        }
        while self.stack.last().is_some_and(|f| f.idx == 0) {
            self.stack.pop();
        }
        let Some(frame) = self.stack.last_mut() else {
            return false;
        };
        frame.idx -= 1;
        let mut before = frame.base.clone();
        match frame.node {
            Node::Leaf { summaries, .. } => {
                summaries[..frame.idx]
                    .iter()
                    .for_each(|s| Summary::add_summary(&mut before, s));
                frame.before = before;
            }
            Node::Internal { children, .. } => {
                children[..frame.idx]
                    .iter()
                    .for_each(|c| Summary::add_summary(&mut before, c.summary()));
                frame.before = before.clone();
                let child = &children[frame.idx];
                self.descend_last(child, before);
            }
        }
        true
    }
    /// Seeks to the first item selected by `target`/`bias` (see [`Bias`]).
    /// Returns `true` if an item was found, `false` if the cursor is now at the end.
    ///
    /// When the cursor is on an item and the target lies at or after it, the
    /// search resumes from the current position: it climbs only as far as
    /// needed and descends again, so sequential seeks cost `O(B)` amortized.
    pub fn seek<D: Dimension<T::Summary>>(&mut self, target: &D, bias: Bias) -> bool {
        if !self.at_end && self.can_seek_forward(target, bias) {
            return self.seek_forward(target, bias);
        }
        self.stack.clear();
        self.at_end = true;
        let Some(root) = &self.tree.root else {
            return false;
        };
        self.descend_seek(root, D::default(), T::Summary::default(), target, bias)
    }
    /// Forward resumption is valid when everything before the current item
    /// already lies before the target (or the cursor is on the first item).
    fn can_seek_forward<D: Dimension<T::Summary>>(&self, target: &D, bias: Bias) -> bool {
        if self.stack.iter().all(|f| f.idx == 0) {
            return true;
        }
        let Some(leaf) = self.stack.last() else {
            return false;
        };
        let mut start = D::default();
        start.add_summary(&leaf.before);
        before(&start, target, bias)
    }
    fn seek_forward<D: Dimension<T::Summary>>(&mut self, target: &D, bias: Bias) -> bool {
        let mut level = self.stack.len() - 1;
        loop {
            let is_leaf_level = level + 1 == self.stack.len();
            let frame = &mut self.stack[level];
            let mut acc_s = frame.before.clone();
            let from = if is_leaf_level {
                frame.idx
            } else {
                if let Node::Internal { children, .. } = frame.node {
                    Summary::add_summary(&mut acc_s, children[frame.idx].summary());
                }
                frame.idx + 1
            };
            let mut acc_d = D::default();
            acc_d.add_summary(&acc_s);
            let mut found = None;
            match frame.node {
                Node::Leaf { summaries, .. } => {
                    for (i, s) in summaries.iter().enumerate().skip(from) {
                        let mut end = acc_d.clone();
                        end.add_summary(s);
                        if !before(&end, target, bias) {
                            found = Some(i);
                            break;
                        }
                        acc_d = end;
                        Summary::add_summary(&mut acc_s, s);
                    }
                }
                Node::Internal { children, .. } => {
                    // `acc` currently ends the child at `idx` (when climbing).
                    for (i, c) in children.iter().enumerate().skip(from) {
                        let mut end = acc_d.clone();
                        end.add_summary(c.summary());
                        if !before(&end, target, bias) {
                            found = Some(i);
                            break;
                        }
                        acc_d = end;
                        Summary::add_summary(&mut acc_s, c.summary());
                    }
                }
            }
            if let Some(i) = found {
                frame.idx = i;
                frame.before = acc_s.clone();
                let node = frame.node;
                self.stack.truncate(level + 1);
                if let Node::Internal { children, .. } = node {
                    let child = &children[i];
                    return self.descend_seek(child, acc_d, acc_s, target, bias);
                }
                self.at_end = false;
                return true;
            }
            if level == 0 {
                self.stack.clear();
                self.at_end = true;
                return false;
            }
            level -= 1;
        }
    }
    /// Descends from `node` (whose prefix is `acc_d` / `acc_s`) to the first
    /// item selected by the target, pushing a frame per level.
    fn descend_seek<D: Dimension<T::Summary>>(
        &mut self,
        mut node: &'a Node<T>,
        mut acc_d: D,
        mut acc_s: T::Summary,
        target: &D,
        bias: Bias,
    ) -> bool {
        loop {
            let base = acc_s.clone();
            let mut found = None;
            match node {
                Node::Leaf { summaries, .. } => {
                    for (i, s) in summaries.iter().enumerate() {
                        let mut end = acc_d.clone();
                        end.add_summary(s);
                        if !before(&end, target, bias) {
                            found = Some(i);
                            break;
                        }
                        acc_d = end;
                        Summary::add_summary(&mut acc_s, s);
                    }
                }
                Node::Internal { children, .. } => {
                    for (i, c) in children.iter().enumerate() {
                        let mut end = acc_d.clone();
                        end.add_summary(c.summary());
                        if !before(&end, target, bias) {
                            found = Some(i);
                            break;
                        }
                        acc_d = end;
                        Summary::add_summary(&mut acc_s, c.summary());
                    }
                }
            }
            let Some(i) = found else {
                self.stack.clear();
                self.at_end = true;
                return false;
            };
            self.stack.push(Frame {
                node,
                idx: i,
                base,
                before: acc_s.clone(),
            });
            match node {
                Node::Leaf { .. } => {
                    self.at_end = false;
                    return true;
                }
                Node::Internal { children, .. } => node = &children[i],
            }
        }
    }
    /// Position of the start of the current item in any dimension (the total
    /// at the end). `O(1)`.
    pub fn start<D: Dimension<T::Summary>>(&self) -> D {
        let mut acc = D::default();
        if self.at_end {
            if let Some(root) = &self.tree.root {
                acc.add_summary(root.summary());
            }
            return acc;
        }
        if let Some(leaf) = self.stack.last() {
            acc.add_summary(&leaf.before);
        }
        acc
    }
    /// Position of the end of the current item in any dimension. `O(1)`.
    pub fn end<D: Dimension<T::Summary>>(&self) -> D {
        let mut acc = self.start::<D>();
        if !self.at_end {
            if let Some(Frame {
                node: Node::Leaf { summaries, .. },
                idx,
                ..
            }) = self.stack.last()
            {
                acc.add_summary(&summaries[*idx]);
            }
        }
        acc
    }
    /// Summary of the current item (`Default` at the end).
    pub fn item_summary(&self) -> T::Summary {
        match self.stack.last() {
            Some(Frame {
                node: Node::Leaf { summaries, .. },
                idx,
                ..
            }) if !self.at_end => summaries[*idx].clone(),
            _ => T::Summary::default(),
        }
    }
}

impl<'a, T: Item> Iterator for Cursor<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        let item = self.item()?;
        self.advance();
        Some(item)
    }
}
