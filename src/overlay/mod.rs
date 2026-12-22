//! Overlay portals, viewport-aware anchor placement (flip/shift), and modal focus trapping.

mod placement;
mod portal;
mod window;

pub use placement::{AnchorPlacement, PlacementRequest, PlacementResult, compute_placement};
pub use portal::{OverlayManager, OverlayPortal};
pub(crate) use window::without_window;
pub use window::{window_viewport, with_window_viewport};
