//! Overlay portals, viewport-aware anchor placement (flip/shift), and modal focus trapping.

mod placement;
mod portal;

pub use placement::{AnchorPlacement, PlacementRequest, PlacementResult, compute_placement};
pub use portal::{OverlayManager, OverlayPortal};
