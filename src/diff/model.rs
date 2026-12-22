//! Diff display model: aligned segments, lazily materialised rows, folds and hunks.

use super::engine::{diff_slices, intra_line};
use super::patch::FilePatch;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// How rows are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DiffLayout {
    /// One column: removed lines, then added lines.
    Unified,
    /// Old on the left, new on the right, changed lines aligned.
    #[default]
    SideBySide,
}

/// Options controlling how two texts are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// Treat lines that differ only in leading or trailing whitespace as equal.
    pub ignore_trim_whitespace: bool,
}

/// A line of one side: its position in that side's line store and its displayed number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineRef {
    /// Index into the side's lines.
    pub index: usize,
    /// One-based line number shown in the gutter.
    pub number: usize,
}

/// One displayed row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Collapsed unchanged lines, or a patch hunk header.
    Fold {
        /// Stable key identifying this fold across rebuilds.
        key: usize,
        /// Lines hidden.
        hidden: usize,
        /// `true` when the hidden text is available and can be revealed.
        expandable: bool,
        /// The `@@` hunk header of a patch.
        header: Option<String>,
    },
    /// An unchanged line.
    Context {
        /// Old side.
        old: LineRef,
        /// New side.
        new: LineRef,
    },
    /// A removed line (unified layout); `pair` is the added line it was edited into.
    Removed {
        /// The removed line.
        old: LineRef,
        /// Counterpart for intra-line highlights.
        pair: Option<LineRef>,
    },
    /// An added line (unified layout); `pair` is the removed line it replaces.
    Added {
        /// The added line.
        new: LineRef,
        /// Counterpart for intra-line highlights.
        pair: Option<LineRef>,
    },
    /// An aligned changed row (side-by-side layout); either side may be absent.
    Changed {
        /// Left line.
        old: Option<LineRef>,
        /// Right line.
        new: Option<LineRef>,
    },
}

#[derive(Default)]
struct Lines {
    text: String,
    spans: Vec<Range<usize>>,
}

impl Lines {
    fn from_text(text: &str) -> Self {
        let mut l = Self::default();
        if text.is_empty() {
            return l;
        }
        let body = text.strip_suffix('\n').unwrap_or(text);
        for line in body.split('\n') {
            l.push(line.strip_suffix('\r').unwrap_or(line));
        }
        l
    }
    fn push(&mut self, line: &str) {
        let s = self.text.len();
        self.text.push_str(line);
        self.spans.push(s..self.text.len());
    }
    fn get(&self, i: usize) -> &str {
        self.spans.get(i).map_or("", |r| &self.text[r.clone()])
    }
    fn len(&self) -> usize {
        self.spans.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SegKind {
    Equal,
    Change,
    Gap { hidden: usize, header: String },
}

#[derive(Clone, Debug)]
struct Seg {
    kind: SegKind,
    old: Range<usize>,
    new: Range<usize>,
    old_no: usize,
    new_no: usize,
}

impl Seg {
    /// The lines of one side and the number of the first.
    fn side(&self, new_side: bool) -> (Range<usize>, usize) {
        if new_side {
            (self.new.clone(), self.new_no)
        } else {
            (self.old.clone(), self.old_no)
        }
    }
}

/// Two texts and their line-level differences.
pub struct DiffModel {
    old: Lines,
    new: Lines,
    segs: Vec<Seg>,
    intra: std::cell::RefCell<HashMap<(usize, usize), IntraPair>>,
}

/// Most line pairs whose intra-line ranges are remembered at once.
const INTRA_CACHE: usize = 4096;

/// Changed character ranges of an old and a new line.
type IntraPair = (Vec<Range<usize>>, Vec<Range<usize>>);

impl DiffModel {
    /// Diffs two complete texts.
    #[must_use]
    pub fn from_texts(old: &str, new: &str, options: DiffOptions) -> Self {
        let (ol, nl) = (Lines::from_text(old), Lines::from_text(new));
        let mut ids: HashMap<&str, u32> = HashMap::new();
        let a = intern(&mut ids, &ol, options.ignore_trim_whitespace);
        let b = intern(&mut ids, &nl, options.ignore_trim_whitespace);
        let changes = diff_slices(&a, &b);
        let mut segs = Vec::new();
        let (mut po, mut pn) = (0, 0);
        for c in changes {
            if c.old.start > po {
                segs.push(Seg {
                    kind: SegKind::Equal,
                    old: po..c.old.start,
                    new: pn..c.new.start,
                    old_no: po + 1,
                    new_no: pn + 1,
                });
            }
            po = c.old.end;
            pn = c.new.end;
            segs.push(Seg {
                old_no: c.old.start + 1,
                new_no: c.new.start + 1,
                kind: SegKind::Change,
                old: c.old,
                new: c.new,
            });
        }
        if po < ol.len() {
            segs.push(Seg {
                kind: SegKind::Equal,
                old: po..ol.len(),
                new: pn..nl.len(),
                old_no: po + 1,
                new_no: pn + 1,
            });
        }
        Self {
            old: ol,
            new: nl,
            segs,
            intra: Default::default(),
        }
    }

    /// Builds the model of one file's patch. Text between hunks is unknown, so
    /// each hunk starts with a non-expandable header row.
    #[must_use]
    pub fn from_patch(patch: &FilePatch) -> Self {
        let (mut old, mut new) = (Lines::default(), Lines::default());
        let mut segs: Vec<Seg> = Vec::new();
        let mut prev_old_end = 1usize;
        for h in &patch.hunks {
            let start = if h.old_start == 0 { 1 } else { h.old_start };
            segs.push(Seg {
                kind: SegKind::Gap {
                    hidden: start.saturating_sub(prev_old_end),
                    header: h.header.clone(),
                },
                old: old.len()..old.len(),
                new: new.len()..new.len(),
                old_no: start,
                new_no: h.new_start.max(1),
            });
            let (mut on, mut nn) = (start, h.new_start.max(1));
            for (marker, text) in &h.lines {
                let last_is = |k: &SegKind| segs.last().is_some_and(|s| &s.kind == k);
                match marker {
                    ' ' => {
                        if !last_is(&SegKind::Equal) {
                            segs.push(Seg {
                                kind: SegKind::Equal,
                                old: old.len()..old.len(),
                                new: new.len()..new.len(),
                                old_no: on,
                                new_no: nn,
                            });
                        }
                        old.push(text);
                        new.push(text);
                        if let Some(s) = segs.last_mut() {
                            s.old.end += 1;
                            s.new.end += 1;
                        }
                        on = on.saturating_add(1);
                        nn = nn.saturating_add(1);
                    }
                    _ => {
                        if !last_is(&SegKind::Change) {
                            segs.push(Seg {
                                kind: SegKind::Change,
                                old: old.len()..old.len(),
                                new: new.len()..new.len(),
                                old_no: on,
                                new_no: nn,
                            });
                        }
                        if *marker == '-' {
                            old.push(text);
                            if let Some(s) = segs.last_mut() {
                                s.old.end += 1;
                            }
                            on = on.saturating_add(1);
                        } else {
                            new.push(text);
                            if let Some(s) = segs.last_mut() {
                                s.new.end += 1;
                            }
                            nn = nn.saturating_add(1);
                        }
                    }
                }
            }
            prev_old_end = on;
        }
        Self {
            old,
            new,
            segs,
            intra: Default::default(),
        }
    }

    /// Text of an old-side line.
    #[must_use]
    pub fn old_line(&self, index: usize) -> &str {
        self.old.get(index)
    }

    /// Text of a new-side line.
    #[must_use]
    pub fn new_line(&self, index: usize) -> &str {
        self.new.get(index)
    }

    /// Number of lines on the old side.
    #[must_use]
    pub fn old_len(&self) -> usize {
        self.old.len()
    }

    /// Number of lines on the new side.
    #[must_use]
    pub fn new_len(&self) -> usize {
        self.new.len()
    }

    /// Text of a line of either side.
    pub(crate) fn line(&self, new_side: bool, index: usize) -> &str {
        if new_side {
            self.new.get(index)
        } else {
            self.old.get(index)
        }
    }

    /// Number of lines on either side.
    pub(crate) fn side_len(&self, new_side: bool) -> usize {
        if new_side {
            self.new.len()
        } else {
            self.old.len()
        }
    }

    /// The segment holding a line, or the last one before it.
    fn seg_of(&self, new_side: bool, index: usize) -> Option<&Seg> {
        let at = self
            .segs
            .partition_point(|s| s.side(new_side).0.end <= index);
        self.segs.get(at)
    }

    /// The number shown beside a line.
    pub(crate) fn number_of(&self, new_side: bool, index: usize) -> usize {
        self.seg_of(new_side, index).map_or(index + 1, |s| {
            let (range, first) = s.side(new_side);
            first.saturating_add(index.saturating_sub(range.start))
        })
    }

    /// The line numbered `number`, or the nearest one there is.
    pub(crate) fn index_near(&self, new_side: bool, number: usize) -> Option<usize> {
        let near = self
            .segs
            .iter()
            .filter(|s| !s.side(new_side).0.is_empty())
            .map(|s| {
                let (range, first) = s.side(new_side);
                let last = first.saturating_add(range.len() - 1);
                let to = number.clamp(first, last);
                (to.abs_diff(number), range.start + (to - first))
            })
            .min_by_key(|(far, _)| *far)?;
        Some(near.1)
    }

    /// The new-side line where the fold `key` begins, when it hides any.
    pub(crate) fn fold_start(&self, key: usize) -> Option<usize> {
        self.segs
            .iter()
            .find(|s| s.kind == SegKind::Equal && s.old.contains(&key))
            .map(|s| s.new.start + (key - s.old.start))
    }

    /// Largest line number either side shows, for sizing the gutter.
    #[must_use]
    pub fn max_line_number(&self) -> usize {
        self.segs
            .iter()
            .map(|s| {
                let old = s.old_no.saturating_add(s.old.len());
                old.max(s.new_no.saturating_add(s.new.len()))
            })
            .max()
            .unwrap_or(1)
    }

    /// Number of changed regions (hunks to step through).
    #[must_use]
    pub fn change_count(&self) -> usize {
        self.segs
            .iter()
            .filter(|s| s.kind == SegKind::Change)
            .count()
    }

    /// `(added, removed)` line totals.
    #[must_use]
    pub fn stats(&self) -> (usize, usize) {
        self.segs
            .iter()
            .filter(|s| s.kind == SegKind::Change)
            .fold((0, 0), |(a, r), s| (a + s.new.len(), r + s.old.len()))
    }

    /// `true` when the two sides are identical.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.change_count() == 0
    }

    /// Character ranges that differ between a paired removed and added line,
    /// `(in old, in new)`. Cached.
    #[must_use]
    pub fn intra(&self, old: usize, new: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let mut cache = self.intra.borrow_mut();
        if cache.len() >= INTRA_CACHE && !cache.contains_key(&(old, new)) {
            cache.clear();
        }
        cache
            .entry((old, new))
            .or_insert_with(|| intra_line(self.old.get(old), self.new.get(new)))
            .clone()
    }

    /// Plans the rows to display. `context` of `None` shows every line; `Some(n)`
    /// folds unchanged runs, keeping `n` lines around each change. Folds whose
    /// key is in `expanded` are shown in full.
    #[must_use]
    pub fn display(
        &self,
        layout: DiffLayout,
        context: Option<usize>,
        expanded: &HashSet<usize>,
    ) -> DisplayMap {
        let mut blocks = Vec::new();
        let n = self.segs.len();
        for (i, s) in self.segs.iter().enumerate() {
            match &s.kind {
                SegKind::Gap { hidden, header } => blocks.push(Block::Fold {
                    key: s.old_no.saturating_add(usize::MAX / 2),
                    hidden: *hidden,
                    expandable: false,
                    header: Some(header.clone()),
                }),
                SegKind::Change => blocks.push(Block::Change { seg: i }),
                SegKind::Equal => {
                    let len = s.old.len();
                    let Some(c) = context else {
                        blocks.push(Block::Equal {
                            seg: i,
                            skip: 0,
                            count: len,
                        });
                        continue;
                    };
                    let head = if i > 0 { c } else { 0 };
                    let tail = if i + 1 < n { c } else { 0 };
                    let hidden = len.saturating_sub(head + tail);
                    let key = s.old.start + head;
                    if hidden < 3 || expanded.contains(&key) {
                        blocks.push(Block::Equal {
                            seg: i,
                            skip: 0,
                            count: len,
                        });
                    } else {
                        if head > 0 {
                            blocks.push(Block::Equal {
                                seg: i,
                                skip: 0,
                                count: head,
                            });
                        }
                        blocks.push(Block::Fold {
                            key,
                            hidden,
                            expandable: true,
                            header: None,
                        });
                        if tail > 0 {
                            blocks.push(Block::Equal {
                                seg: i,
                                skip: len - tail,
                                count: tail,
                            });
                        }
                    }
                }
            }
        }
        let mut starts = Vec::with_capacity(blocks.len() + 1);
        let mut total = 0;
        let mut hunks = Vec::new();
        for b in &blocks {
            starts.push(total);
            total += match b {
                Block::Fold { .. } => 1,
                Block::Equal { count, .. } => *count,
                Block::Change { seg } => {
                    let s = &self.segs[*seg];
                    hunks.push(total);
                    match layout {
                        DiffLayout::Unified => s.old.len() + s.new.len(),
                        DiffLayout::SideBySide => s.old.len().max(s.new.len()),
                    }
                }
            };
        }
        starts.push(total);
        DisplayMap {
            layout,
            blocks,
            starts,
            hunks,
        }
    }
}

fn intern<'a>(ids: &mut HashMap<&'a str, u32>, lines: &'a Lines, trim: bool) -> Vec<u32> {
    (0..lines.len())
        .map(|i| {
            let l = lines.get(i);
            let l = if trim { l.trim() } else { l };
            let next = ids.len() as u32;
            *ids.entry(l).or_insert(next)
        })
        .collect()
}

enum Block {
    Fold {
        key: usize,
        hidden: usize,
        expandable: bool,
        header: Option<String>,
    },
    Equal {
        seg: usize,
        skip: usize,
        count: usize,
    },
    Change {
        seg: usize,
    },
}

/// Row plan for one layout and folding state. Rows are built on demand from the
/// [`DiffModel`] it was made from, so a million-line diff costs memory
/// proportional to its block count.
pub struct DisplayMap {
    layout: DiffLayout,
    blocks: Vec<Block>,
    starts: Vec<usize>,
    hunks: Vec<usize>,
}

impl DisplayMap {
    /// Total rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.starts.last().copied().unwrap_or(0)
    }

    /// `true` when there is nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// First row of each changed region, in order.
    #[must_use]
    pub fn hunk_rows(&self) -> &[usize] {
        &self.hunks
    }

    /// Builds row `i`, or `None` past the end.
    #[must_use]
    pub fn row(&self, model: &DiffModel, i: usize) -> Option<Row> {
        if i >= self.len() {
            return None;
        }
        let b = self.starts.partition_point(|&s| s <= i) - 1;
        let k = i - self.starts[b];
        Some(match &self.blocks[b] {
            Block::Fold {
                key,
                hidden,
                expandable,
                header,
            } => Row::Fold {
                key: *key,
                hidden: *hidden,
                expandable: *expandable,
                header: header.clone(),
            },
            Block::Equal { seg, skip, .. } => {
                let s = &model.segs[*seg];
                let off = skip + k;
                Row::Context {
                    old: LineRef {
                        index: s.old.start + off,
                        number: s.old_no.saturating_add(off),
                    },
                    new: LineRef {
                        index: s.new.start + off,
                        number: s.new_no.saturating_add(off),
                    },
                }
            }
            Block::Change { seg } => {
                let s = &model.segs[*seg];
                let old = |j: usize| {
                    (j < s.old.len()).then(|| LineRef {
                        index: s.old.start + j,
                        number: s.old_no.saturating_add(j),
                    })
                };
                let new = |j: usize| {
                    (j < s.new.len()).then(|| LineRef {
                        index: s.new.start + j,
                        number: s.new_no.saturating_add(j),
                    })
                };
                match self.layout {
                    DiffLayout::SideBySide => Row::Changed {
                        old: old(k),
                        new: new(k),
                    },
                    DiffLayout::Unified => {
                        if k < s.old.len() {
                            Row::Removed {
                                old: old(k)?,
                                pair: new(k),
                            }
                        } else {
                            let j = k - s.old.len();
                            Row::Added {
                                new: new(j)?,
                                pair: old(j),
                            }
                        }
                    }
                }
            }
        })
    }

    /// The row that shows a line, or the fold that hides it.
    pub(crate) fn row_of(&self, model: &DiffModel, new_side: bool, index: usize) -> Option<usize> {
        self.blocks.iter().zip(&self.starts).find_map(|(b, row)| {
            let (seg, skip, count) = match b {
                Block::Equal { seg, skip, count } => (*seg, *skip, *count),
                Block::Change { seg } => (*seg, 0, model.segs[*seg].side(new_side).0.len()),
                Block::Fold {
                    key,
                    hidden,
                    expandable: true,
                    ..
                } => {
                    let start = model.fold_start(*key)?;
                    let start = if new_side { start } else { *key };
                    return (start..start + hidden).contains(&index).then_some(*row);
                }
                Block::Fold { .. } => return None,
            };
            let s = &model.segs[seg];
            let start = s.side(new_side).0.start + skip;
            if !(start..start + count).contains(&index) {
                return None;
            }
            let added = matches!(b, Block::Change { .. }) && new_side;
            let above = if added && self.layout == DiffLayout::Unified {
                s.old.len()
            } else {
                0
            };
            Some(row + above + (index - start))
        })
    }

    /// The key of the fold on `row`, when its lines can be shown.
    pub(crate) fn fold_key(&self, row: usize) -> Option<usize> {
        let at = self.starts.partition_point(|&s| s <= row).checked_sub(1)?;
        match self.blocks.get(at)? {
            Block::Fold {
                key,
                expandable: true,
                ..
            } => Some(*key),
            _ => None,
        }
    }

    /// Index of the hunk containing or following row `i`, if any.
    #[must_use]
    pub fn hunk_at_or_after(&self, i: usize) -> Option<usize> {
        let p = self.hunks.partition_point(|&h| h < i);
        (p < self.hunks.len()).then_some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_intra_line_cache_is_bounded() {
        let model = DiffModel::from_texts("a\n", "b\n", DiffOptions::default());
        for i in 0..INTRA_CACHE * 3 {
            let _ = model.intra(i, i);
        }
        assert!(model.intra.borrow().len() <= INTRA_CACHE);
    }
}
