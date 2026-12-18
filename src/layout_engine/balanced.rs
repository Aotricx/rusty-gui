//! Balanced row geometry: equal-height rows of equal-width cells, longer rows first.
//!
//! This is the pure, allocation-light model behind [`crate::BalancedGrid`]. Apps can use it on
//! its own to place, hit test, and keyboard-navigate any keyed collection of tiles.
//!
//! # The balancing rule
//!
//! For `count` items and a column cap `max_columns` (default [`BALANCED_MAX_COLUMNS`]):
//!
//! - `0` items: no rows.
//! - `1..=2` items: one row.
//! - `3+` items: at least two rows, and enough rows that no row exceeds `max_columns`.
//! - Items are spread as evenly as possible; when they do not divide exactly, the earlier rows
//!   hold one extra item (longer rows first). Adjacent rows never differ by more than one.
//!
//! Each row splits the full width equally between its cells, and every row has the same height.
//! Equivalently, cells sit on `lcm(row lengths)` shared column tracks, with a cell in a row of
//! length `m` spanning `tracks / m` of them ([`balanced_placements`]).
//!
//! # Minimums and scrolling
//!
//! [`BalancedSpec::min_cell`] is a floor for every cell. When the bounds are too small, the
//! resulting [`BalancedLayout::content`] grows past the bounds and the caller scrolls it.
//!
//! # Compact viewports
//!
//! Below [`BalancedSpec::compact_below`] logical pixels of width, the column cap drops to
//! [`BalancedSpec::compact_max_columns`] so tiles stack instead of being squeezed.

use crate::geometry::{Point, Rect, Size};
use crate::layout_engine::responsive::COMPACT_MAX_WIDTH;
use crate::theme::Theme;

/// Default upper bound on the number of cells in one row.
pub const BALANCED_MAX_COLUMNS: usize = 6;

/// Row lengths for `count` items under the balancing rule, longest rows first.
///
/// A `max_columns` of `0` is treated as `1`.
#[must_use]
pub fn balanced_row_lengths(count: usize, max_columns: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let cap = max_columns.max(1);
    let base = if count < 3 { 1 } else { 2 };
    let rows = base.max(count.div_ceil(cap)).min(count);
    (0..rows)
        .map(|i| count / rows + usize::from(i < count % rows))
        .collect()
}

/// Position of one cell on the shared column tracks of [`BalancedPlacements`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalancedPlacement {
    /// Zero-based row.
    pub row: usize,
    /// Zero-based first column track.
    pub column: usize,
    /// Number of column tracks the cell spans.
    pub span: usize,
}

/// Track placement of every item: the CSS-grid-style description of a balanced layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalancedPlacements {
    /// Items per row, longest first.
    pub rows: Vec<usize>,
    /// Shared column track count: the least common multiple of `rows` (`1` when empty).
    pub columns: usize,
    /// One placement per item, in item order (row-major).
    pub cells: Vec<BalancedPlacement>,
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Track placements for `count` items (see the module docs for the rule).
#[must_use]
pub fn balanced_placements(count: usize, max_columns: usize) -> BalancedPlacements {
    let rows = balanced_row_lengths(count, max_columns);
    let columns = rows.iter().fold(1, |a, &b| a / gcd(a, b) * b);
    let cells = rows
        .iter()
        .enumerate()
        .flat_map(|(row, &len)| {
            let span = columns / len;
            (0..len).map(move |i| BalancedPlacement {
                row,
                column: i * span,
                span,
            })
        })
        .collect();
    BalancedPlacements {
        rows,
        columns,
        cells,
    }
}

/// Spacing, minimums, and column caps for a balanced grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalancedSpec {
    /// Gap between adjacent cells, both across and down, in logical pixels.
    pub gap: f32,
    /// Smallest size any cell may take; larger demands scroll.
    pub min_cell: Size,
    /// Column cap on regular viewports (default [`BALANCED_MAX_COLUMNS`]).
    pub max_columns: usize,
    /// Column cap on viewports narrower than `compact_below` (default `1`).
    pub compact_max_columns: usize,
    /// Width below which the compact column cap applies (default [`COMPACT_MAX_WIDTH`]).
    pub compact_below: f32,
}

fn finite_non_negative(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

impl BalancedSpec {
    /// A spec with the given gap and minimum cell size and default column caps.
    #[must_use]
    pub fn new(gap: f32, min_cell: Size) -> Self {
        Self {
            gap: finite_non_negative(gap),
            min_cell: Size::new(
                finite_non_negative(min_cell.width),
                finite_non_negative(min_cell.height),
            ),
            max_columns: BALANCED_MAX_COLUMNS,
            compact_max_columns: 1,
            compact_below: COMPACT_MAX_WIDTH,
        }
    }

    /// Theme-token defaults.
    ///
    /// Desktop: `spacing.s3` gaps and cells at least `7 × control_heights.md` wide and
    /// `4 × control_heights.md` tall. Compact/touch: gaps of at least `spacing.touch_gap` and
    /// minimums built from `control_heights.touch` so each tile stays a comfortable target.
    #[must_use]
    pub fn from_theme(theme: &Theme, compact: bool) -> Self {
        let s = theme.spacing;
        let h = theme.control_heights;
        if compact {
            Self::new(
                s.s3.max(s.touch_gap),
                Size::new(h.touch * 6.0, h.touch * 4.0),
            )
        } else {
            Self::new(s.s3, Size::new(h.md * 7.0, h.md * 4.0))
        }
    }

    /// Sets the regular column cap (at least `1`).
    #[must_use]
    pub fn with_max_columns(mut self, columns: usize) -> Self {
        self.max_columns = columns.max(1);
        self
    }

    /// Sets the compact column cap (at least `1`).
    #[must_use]
    pub fn with_compact_max_columns(mut self, columns: usize) -> Self {
        self.compact_max_columns = columns.max(1);
        self
    }

    /// Sets the width below which the compact cap applies (`0` disables it).
    #[must_use]
    pub fn with_compact_below(mut self, width: f32) -> Self {
        self.compact_below = finite_non_negative(width);
        self
    }

    /// Column cap for a viewport of `width` logical pixels.
    #[must_use]
    pub fn columns_for(&self, width: f32) -> usize {
        if width < self.compact_below {
            self.compact_max_columns.max(1)
        } else {
            self.max_columns.max(1)
        }
    }

    /// Track placements for `count` items in a viewport `width` wide.
    #[must_use]
    pub fn placements(&self, count: usize, width: f32) -> BalancedPlacements {
        balanced_placements(count, self.columns_for(width))
    }

    /// Smallest content box that fits `count` items at their minimum size in a viewport
    /// `width` wide.
    #[must_use]
    pub fn min_content_size(&self, count: usize, width: f32) -> Size {
        let rows = balanced_row_lengths(count, self.columns_for(width));
        let widest = rows.first().copied().unwrap_or(0);
        let span = |n: usize, min: f32| {
            if n == 0 {
                0.0
            } else {
                n as f32 * min + (n - 1) as f32 * self.gap
            }
        };
        Size::new(
            span(widest, self.min_cell.width),
            span(rows.len(), self.min_cell.height),
        )
    }
}

/// Direction for spatial keyboard navigation between cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridDirection {
    /// Previous cell in the same row.
    Left,
    /// Next cell in the same row.
    Right,
    /// Nearest cell in the row above.
    Up,
    /// Nearest cell in the row below.
    Down,
}

/// A solved balanced grid: one rectangle per item plus the scrollable content box.
#[derive(Debug, Clone, PartialEq)]
pub struct BalancedLayout {
    /// The bounds the layout was solved for (the visible viewport).
    pub bounds: Rect,
    /// The content box: `bounds` grown to fit every cell's minimum size. Same origin as `bounds`.
    pub content: Rect,
    /// Track placements behind `rects`.
    pub placements: BalancedPlacements,
    /// One rectangle per item, in item order, within `content`.
    pub rects: Vec<Rect>,
}

impl Default for BalancedLayout {
    fn default() -> Self {
        solve_balanced_grid(&BalancedSpec::new(0.0, Size::ZERO), 0, Rect::ZERO)
    }
}

impl BalancedLayout {
    /// `true` when the content is wider than the bounds.
    #[must_use]
    pub fn overflows_x(&self) -> bool {
        self.content.width > self.bounds.width + 0.01
    }

    /// `true` when the content is taller than the bounds.
    #[must_use]
    pub fn overflows_y(&self) -> bool {
        self.content.height > self.bounds.height + 0.01
    }

    /// Item index under `pos`, using half-open cell rectangles. Gaps hit nothing.
    #[must_use]
    pub fn hit_test(&self, pos: Point) -> Option<usize> {
        self.rects.iter().position(|r| r.contains_half_open(pos))
    }

    /// Rectangle of item `index`, if it exists.
    #[must_use]
    pub fn rect(&self, index: usize) -> Option<Rect> {
        self.rects.get(index).copied()
    }

    /// Row of item `index`, if it exists.
    #[must_use]
    pub fn row_of(&self, index: usize) -> Option<usize> {
        self.placements.cells.get(index).map(|c| c.row)
    }

    /// Spatial neighbor of item `index` in `direction`, without wrapping.
    ///
    /// Left/right stay in the row. Up/down pick the cell in the adjacent row whose horizontal
    /// center is nearest; ties go to the left-hand cell.
    #[must_use]
    pub fn neighbor(&self, index: usize, direction: GridDirection) -> Option<usize> {
        let row = self.row_of(index)?;
        let cells = &self.placements.cells;
        match direction {
            GridDirection::Left => index
                .checked_sub(1)
                .filter(|&i| cells.get(i).is_some_and(|c| c.row == row)),
            GridDirection::Right => {
                Some(index + 1).filter(|&i| cells.get(i).is_some_and(|c| c.row == row))
            }
            GridDirection::Up | GridDirection::Down => {
                let target = if direction == GridDirection::Up {
                    row.checked_sub(1)?
                } else {
                    row + 1
                };
                let x = self.rects.get(index)?.center().x;
                let mut best: Option<(usize, f32)> = None;
                for (i, cell) in cells.iter().enumerate() {
                    if cell.row != target {
                        continue;
                    }
                    let d = (self.rects[i].center().x - x).abs();
                    if best.is_none_or(|(_, bd)| d + 0.01 < bd) {
                        best = Some((i, d));
                    }
                }
                best.map(|(i, _)| i)
            }
        }
    }
}

/// Places `count` items in `bounds` under `spec`.
///
/// Cells fill the bounds exactly when the minimums fit. Otherwise the content box grows on the
/// overflowing axis (from the bounds' origin) and cells take their minimum size on that axis.
/// Non-finite or negative bounds are treated as empty.
#[must_use]
pub fn solve_balanced_grid(spec: &BalancedSpec, count: usize, bounds: Rect) -> BalancedLayout {
    let bounds = Rect::new(
        if bounds.x.is_finite() { bounds.x } else { 0.0 },
        if bounds.y.is_finite() { bounds.y } else { 0.0 },
        finite_non_negative(bounds.width),
        finite_non_negative(bounds.height),
    );
    let placements = spec.placements(count, bounds.width);
    let min = spec.min_content_size(count, bounds.width);
    let content = Rect::new(
        bounds.x,
        bounds.y,
        bounds.width.max(min.width),
        bounds.height.max(min.height),
    );
    let gap = spec.gap;
    let row_count = placements.rows.len();
    let row_h = if row_count == 0 {
        0.0
    } else {
        ((content.height - gap * (row_count - 1) as f32) / row_count as f32).max(0.0)
    };
    let mut rects = Vec::with_capacity(count);
    for (row, &len) in placements.rows.iter().enumerate() {
        let cell_w = ((content.width - gap * (len - 1) as f32) / len as f32).max(0.0);
        let y = content.y + row as f32 * (row_h + gap);
        for i in 0..len {
            let x = content.x + i as f32 * (cell_w + gap);
            rects.push(Rect::new(x, y, cell_w, row_h));
        }
    }
    BalancedLayout {
        bounds,
        content,
        placements,
        rects,
    }
}
