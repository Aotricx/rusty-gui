//! Constraint-based Flexbox, Balanced, Container, Stack, Grid, Scrollable, Split, and Responsive layout solvers.
//!
//! Every solver emits valid [`crate::layout::LayoutNode`] trees (using
//! [`crate::layout::OverlapPolicy::AllowIntentional`] on `Stack` and
//! [`crate::layout::ClipPolicy::ScrollViewport`] on `Scrollable`) so composed screens are
//! automatically verified by [`crate::probe::audit_tree`].

pub mod balanced;
pub mod container;
pub mod flex;
pub mod grid;
pub mod length;
pub mod limits;
pub mod responsive;
pub mod scroll;
pub mod split;
pub mod stack;

use crate::layout::LayoutNode;

pub use balanced::{
    BALANCED_MAX_COLUMNS, BalancedLayout, BalancedPlacement, BalancedPlacements, BalancedSpec,
    GridDirection, balanced_placements, balanced_row_lengths, solve_balanced_grid,
};
pub use container::{
    ContainerChild, ContainerOutput, ContainerSpec, measure_container, nested_corner_radii,
    nested_radius_uniform, solve_container,
};
pub use flex::{FlexItem, FlexOutput, FlexSpec, measure_flex, solve_flex};
pub use grid::{
    GridColumns, GridItem, GridOutput, GridSpec, measure_grid, resolve_column_count, solve_grid,
};
pub use length::{Alignment, Axis, Length, Sizing};
pub use limits::Limits;
pub use responsive::{
    Breakpoint, COMPACT_MAX_WIDTH, MEDIUM_MAX_WIDTH, ResponsiveThresholds, is_compact_viewport,
};
pub use scroll::{
    ScrollAxes, ScrollState, ScrollableOutput, ScrollbarGeometry, ScrollbarSpec, WheelOutcome,
    solve_scrollable,
};
pub use split::{SplitOutput, SplitSpec, solve_split, solve_split_rects};
pub use stack::{StackLayer, StackOutput, StackSpec, solve_stack};

/// Recursively translates a laid-out [`LayoutNode`] subtree by `(dx, dy)` logical pixels.
///
/// Useful when composing nested layout passes or positioning scrolled content inside a viewport.
pub fn translate_layout_node(node: &mut LayoutNode, dx: f32, dy: f32) {
    node.bounds.x += dx;
    node.bounds.y += dy;
    if let Some(content) = node.content_bounds.as_mut() {
        content.x += dx;
        content.y += dy;
    }
    for child in &mut node.children {
        translate_layout_node(child, dx, dy);
    }
}
