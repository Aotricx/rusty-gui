//! Overlay portals, viewport-aware anchor placement (flip/shift), and modal focus trapping.

mod placement;
mod portal;
mod window;

pub use placement::{AnchorPlacement, PlacementRequest, PlacementResult, compute_placement};
pub use portal::{OverlayManager, OverlayPortal};
pub(crate) use window::{
    covered_below, popup_area, scrolled_height, set_keyboard_height, set_safe_area, uncovered,
};
pub(crate) use window::{is_visible, without_window};
pub use window::{
    keyboard_height, safe_area, visible_area, window_viewport, with_visible_area,
    with_window_viewport,
};
