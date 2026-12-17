//! 2D `Grid` solver supporting fixed columns, responsive auto-reflow, gaps, and equal-height rows.

use crate::color::Color;
use crate::error::LayoutError;
use crate::geometry::{Insets, Rect, Size};
use crate::layout::{ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::limits::{
    validate_insets, validate_non_negative, validate_rect, validate_size,
};
use crate::widget::WidgetId;

/// Column track sizing strategy for a [`GridSpec`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridColumns {
    /// Fixed number of equal-width columns (clamped to at least `1`).
    Fixed(usize),
    /// Automatically reflows into as many columns as fit with at least `min_column_width` each.
    AutoReflow {
        /// Minimum logical width of each column track (must be finite and `> 0.0`).
        min_column_width: f32,
        /// Optional upper cap on the computed column count.
        max_columns: Option<usize>,
    },
}

/// Configuration for a 2D grid container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSpec {
    /// Column track strategy (fixed count or auto-reflow).
    pub columns: GridColumns,
    /// Horizontal gap between adjacent columns.
    pub column_gap: f32,
    /// Vertical gap between adjacent rows.
    pub row_gap: f32,
    /// Internal padding around the grid tracks.
    pub padding: Insets,
    /// Optional explicit uniform height for every row; `None` sizes each row to its tallest item.
    pub row_height: Option<f32>,
    /// Minimum height enforced on every row track.
    pub min_row_height: f32,
}

impl GridSpec {
    /// Creates a fixed-column grid specification with zero gaps and padding.
    #[must_use]
    pub const fn fixed(columns: usize) -> Self {
        Self {
            columns: GridColumns::Fixed(columns),
            column_gap: 0.0,
            row_gap: 0.0,
            padding: Insets::ZERO,
            row_height: None,
            min_row_height: 0.0,
        }
    }

    /// Creates an auto-reflow grid specification targeting `min_column_width`.
    #[must_use]
    pub const fn auto_reflow(min_column_width: f32) -> Self {
        Self {
            columns: GridColumns::AutoReflow {
                min_column_width,
                max_columns: None,
            },
            column_gap: 0.0,
            row_gap: 0.0,
            padding: Insets::ZERO,
            row_height: None,
            min_row_height: 0.0,
        }
    }

    /// Sets uniform horizontal and vertical gaps.
    #[must_use]
    pub const fn with_gap(mut self, gap: f32) -> Self {
        self.column_gap = gap;
        self.row_gap = gap;
        self
    }

    /// Sets internal padding around the grid.
    #[must_use]
    pub const fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Sets an explicit row height for all rows.
    #[must_use]
    pub const fn with_row_height(mut self, height: f32) -> Self {
        self.row_height = Some(height);
        self
    }

    /// Sets a minimum row height enforced on every row.
    #[must_use]
    pub const fn with_min_row_height(mut self, min_height: f32) -> Self {
        self.min_row_height = min_height;
        self
    }

    fn validate(&self) -> Result<(), LayoutError> {
        validate_non_negative(self.column_gap, "grid column_gap")?;
        validate_non_negative(self.row_gap, "grid row_gap")?;
        validate_insets(self.padding, "grid padding")?;
        validate_non_negative(self.min_row_height, "grid min_row_height")?;
        if let Some(h) = self.row_height {
            validate_non_negative(h, "grid row_height")?;
        }
        if let GridColumns::AutoReflow {
            min_column_width, ..
        } = self.columns
        {
            if !min_column_width.is_finite() || min_column_width <= 0.0 {
                return Err(LayoutError::NonFiniteGeometry(format!(
                    "grid min_column_width must be finite and positive: {min_column_width}"
                )));
            }
        }
        Ok(())
    }
}

/// Specification of a single cell placed inside a grid.
#[derive(Debug, Clone, PartialEq)]
pub struct GridItem {
    /// Stable widget identifier for the emitted `LayoutNode`.
    pub id: WidgetId,
    /// Human-readable debug label.
    pub label: String,
    /// Semantic role for this cell.
    pub role: WidgetRole,
    /// Measured intrinsic content size (height determines equal row track height).
    pub intrinsic: Size,
    /// Optional minimum height for this item's row.
    pub min_height: f32,
    /// Number of columns spanned by this item (minimum `1`, clamped to column count).
    pub col_span: usize,
    /// Whether this cell is interactive.
    pub interactive: bool,
    /// Optional WCAG contrast sample.
    pub contrast: Option<ContrastSample>,
    /// Optional nested child nodes under this cell.
    pub children: Vec<LayoutNode>,
}

impl GridItem {
    /// Creates a new grid item spanning 1 column.
    #[must_use]
    pub fn new(id: WidgetId, label: impl Into<String>, role: WidgetRole) -> Self {
        Self {
            id,
            label: label.into(),
            role,
            intrinsic: Size::ZERO,
            min_height: 0.0,
            col_span: 1,
            interactive: role == WidgetRole::Control,
            contrast: None,
            children: Vec::new(),
        }
    }

    /// Sets measured intrinsic content size.
    #[must_use]
    pub const fn with_intrinsic(mut self, intrinsic: Size) -> Self {
        self.intrinsic = intrinsic;
        self
    }

    /// Sets minimum row height contribution for this item.
    #[must_use]
    pub const fn with_min_height(mut self, min_height: f32) -> Self {
        self.min_height = min_height;
        self
    }

    /// Sets the number of columns spanned by this item.
    #[must_use]
    pub const fn with_col_span(mut self, span: usize) -> Self {
        self.col_span = span;
        self
    }

    /// Explicitly marks interactivity.
    #[must_use]
    pub const fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Attaches a WCAG contrast sample.
    #[must_use]
    pub const fn with_contrast(mut self, fg: Color, bg: Color, large_or_ui: bool) -> Self {
        self.contrast = Some(ContrastSample {
            fg,
            bg,
            large_or_ui,
        });
        self
    }

    /// Attaches nested child nodes.
    #[must_use]
    pub fn with_children(mut self, children: Vec<LayoutNode>) -> Self {
        self.children = children;
        self
    }

    fn validate(&self) -> Result<(), LayoutError> {
        validate_size(self.intrinsic, "grid item intrinsic")?;
        validate_non_negative(self.min_height, "grid item min_height")?;
        Ok(())
    }
}

/// Output of a solved 2D grid layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct GridOutput {
    /// Parent `LayoutNode` with `OverlapPolicy::Forbid` and laid-out cell children.
    pub node: LayoutNode,
    /// Padded interior rectangle of the grid.
    pub inner_rect: Rect,
    /// Resolved cell rectangles in input order.
    pub item_rects: Vec<Rect>,
    /// Effective number of columns chosen for the available width.
    pub column_count: usize,
    /// Resolved height of each row track (top to bottom).
    pub row_heights: Vec<f32>,
    /// Total occupied content size including padding.
    pub content_size: Size,
}

/// Computes the effective column count for `spec` within `inner_width`.
pub fn resolve_column_count(spec: &GridSpec, inner_width: f32) -> Result<usize, LayoutError> {
    spec.validate()?;
    validate_non_negative(inner_width, "grid inner_width")?;

    let cols = match spec.columns {
        GridColumns::Fixed(count) => count.max(1),
        GridColumns::AutoReflow {
            min_column_width,
            max_columns,
        } => {
            let stride = min_column_width + spec.column_gap;
            let raw = ((inner_width + spec.column_gap) / stride).floor();
            let computed = if raw.is_finite() && raw >= 1.0 {
                raw as usize
            } else {
                1
            };
            match max_columns {
                Some(cap) => computed.min(cap.max(1)),
                None => computed,
            }
        }
    };
    Ok(cols)
}

#[derive(Debug, Clone, Copy)]
struct PlacedCell {
    item_index: usize,
    row: usize,
    col: usize,
    span: usize,
}

fn place_items(items: &[GridItem], col_count: usize) -> (Vec<PlacedCell>, usize) {
    let mut placements = Vec::with_capacity(items.len());
    let mut row = 0usize;
    let mut col = 0usize;

    for (item_index, item) in items.iter().enumerate() {
        let span = item.col_span.max(1).min(col_count);
        if col + span > col_count {
            row += 1;
            col = 0;
        }
        placements.push(PlacedCell {
            item_index,
            row,
            col,
            span,
        });
        col += span;
        if col >= col_count {
            row += 1;
            col = 0;
        }
    }

    let row_count = placements.last().map_or(0, |p| p.row + 1);
    (placements, row_count)
}

fn compute_row_heights(
    spec: &GridSpec,
    items: &[GridItem],
    placements: &[PlacedCell],
    row_count: usize,
) -> Vec<f32> {
    let mut heights = vec![spec.row_height.unwrap_or(spec.min_row_height); row_count];
    if spec.row_height.is_some() {
        return heights;
    }
    for cell in placements {
        let item = &items[cell.item_index];
        let desired = item.intrinsic.height.max(item.min_height);
        if desired > heights[cell.row] {
            heights[cell.row] = desired;
        }
    }
    heights
}

/// Measures the total width and height required by a grid for `available_width`.
pub fn measure_grid(
    spec: &GridSpec,
    available_width: f32,
    items: &[GridItem],
) -> Result<Size, LayoutError> {
    spec.validate()?;
    validate_non_negative(available_width, "grid available_width")?;
    for item in items {
        item.validate()?;
    }

    let inner_width = (available_width - spec.padding.horizontal()).max(0.0);
    let col_count = resolve_column_count(spec, inner_width)?;
    let (placements, row_count) = place_items(items, col_count);
    let row_heights = compute_row_heights(spec, items, &placements, row_count);

    let total_rows_h: f32 = row_heights.iter().sum();
    let total_row_gaps = spec.row_gap * (row_count.saturating_sub(1) as f32);
    let total_h = spec.padding.vertical() + total_rows_h + total_row_gaps;

    Ok(Size::new(available_width, total_h))
}

/// Solves a 2D grid layout within `bounds`, computing equal-width column tracks and equal-height
/// row tracks and emitting a probe-ready [`LayoutNode`] tree.
pub fn solve_grid(
    id: WidgetId,
    label: impl Into<String>,
    spec: &GridSpec,
    bounds: Rect,
    items: &[GridItem],
) -> Result<GridOutput, LayoutError> {
    validate_rect(bounds, "grid container")?;
    spec.validate()?;
    for item in items {
        item.validate()?;
    }

    let inner_rect = bounds.inset(spec.padding);
    let column_count = resolve_column_count(spec, inner_rect.width)?;

    if items.is_empty() {
        let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
            .with_padding(spec.padding)
            .with_overlap_policy(OverlapPolicy::Forbid);
        return Ok(GridOutput {
            node,
            inner_rect,
            item_rects: Vec::new(),
            column_count,
            row_heights: Vec::new(),
            content_size: Size::new(spec.padding.horizontal(), spec.padding.vertical()),
        });
    }

    let total_col_gaps = f64::from(spec.column_gap) * ((column_count - 1) as f64);
    let col_width =
        ((f64::from(inner_rect.width) - total_col_gaps).max(0.0)) / (column_count as f64);

    let (placements, row_count) = place_items(items, column_count);
    let row_heights = compute_row_heights(spec, items, &placements, row_count);

    let mut row_tops = Vec::with_capacity(row_count);
    let mut y = f64::from(inner_rect.y);
    for (r, &h) in row_heights.iter().enumerate() {
        row_tops.push(y as f32);
        y += f64::from(h);
        if r + 1 < row_count {
            y += f64::from(spec.row_gap);
        }
    }

    let mut item_rects = Vec::with_capacity(items.len());
    let mut child_nodes = Vec::with_capacity(items.len());

    for cell in &placements {
        let item = &items[cell.item_index];
        let x0 =
            f64::from(inner_rect.x) + (cell.col as f64) * (col_width + f64::from(spec.column_gap));
        let span_gaps = f64::from(spec.column_gap) * ((cell.span - 1) as f64);
        let x1 = x0 + col_width * (cell.span as f64) + span_gaps;
        let x = x0 as f32;
        let w = ((x1 as f32) - x).max(0.0);
        let rect = Rect::new(x, row_tops[cell.row], w, row_heights[cell.row]);

        let mut child_node = LayoutNode::new(item.id, item.label.clone(), item.role, rect)
            .with_interactive(item.interactive);
        if let Some(sample) = item.contrast {
            child_node = child_node.with_contrast(sample.fg, sample.bg, sample.large_or_ui);
        }
        if !item.children.is_empty() {
            child_node = child_node.with_children(item.children.clone());
        }

        item_rects.push(rect);
        child_nodes.push(child_node);
    }

    let occupied_h = ((y - f64::from(inner_rect.y)).max(0.0)) as f32;
    let content_size = Size::new(
        inner_rect.width + spec.padding.horizontal(),
        occupied_h + spec.padding.vertical(),
    );

    let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
        .with_padding(spec.padding)
        .with_overlap_policy(OverlapPolicy::Forbid)
        .with_children(child_nodes);

    Ok(GridOutput {
        node,
        inner_rect,
        item_rects,
        column_count,
        row_heights,
        content_size,
    })
}
