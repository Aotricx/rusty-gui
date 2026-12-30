//! Renderer backend trait, frame statistics, and tiled CPU software rasterizer.

pub mod atlas;
pub mod backend;
pub mod cpu;
pub mod present;
pub mod stats;

pub use atlas::{AtlasPage, AtlasRegion, AtlasStats, DirtyRect, GlyphAtlas, GlyphKey};
pub use backend::{Capabilities, PhysicalSize, Renderer};
pub use cpu::{CpuRenderer, CpuSurface, DEFAULT_TILE_SIZE};
pub use present::{
    DamagePresenter, PixelRect, PresentFrame, crop_rect, damage_pixel_rects, rgba_to_bgra_rects,
};
pub use stats::FrameStats;

#[cfg(any(test, target_os = "macos", target_os = "linux", windows))]
pub(crate) mod textures;
