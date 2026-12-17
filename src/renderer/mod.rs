//! Renderer backend trait, frame statistics, and tiled CPU software rasterizer.

pub mod atlas;
pub mod backend;
pub mod cpu;
pub mod stats;

pub use atlas::{AtlasPage, AtlasRegion, AtlasStats, DirtyRect, GlyphAtlas, GlyphKey};
pub use backend::{Capabilities, PhysicalSize, Renderer};
pub use cpu::{CpuRenderer, CpuSurface, DEFAULT_TILE_SIZE};
pub use stats::FrameStats;
