//! Backend-agnostic `Renderer` trait, `Capabilities`, and physical surface dimensions.

use crate::error::RenderError;
use crate::renderer::stats::FrameStats;
use crate::scene::{Damage, Scene};

/// Surface dimensions in physical device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicalSize {
    /// Surface width in physical pixels.
    pub width: u32,
    /// Surface height in physical pixels.
    pub height: u32,
}

impl PhysicalSize {
    /// Creates a new physical pixel size.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Returns `true` if either width or height is zero.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Static capability descriptors exposed by a rendering backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Short backend identifier (for example `"cpu"` or `"metal"`).
    pub name: &'static str,
    /// Whether the backend supports partial dirty-region updates (`Damage::Regions`).
    pub partial_damage: bool,
    /// Whether rasterization is GPU hardware-accelerated.
    pub hardware_accelerated: bool,
    /// Maximum supported surface or texture dimension in physical pixels.
    pub max_texture_size: u32,
}

/// Interchangeable rendering backend contract consuming an owned [`Scene`].
pub trait Renderer {
    /// Backend-owned surface type (such as [`crate::renderer::CpuSurface`]).
    type Surface;

    /// Returns static capability metadata for this backend.
    fn capabilities(&self) -> Capabilities;

    /// Resizes `surface` to `size` physical pixels at `scale_factor`.
    fn resize(
        &mut self,
        surface: &mut Self::Surface,
        size: PhysicalSize,
        scale_factor: f32,
    ) -> Result<(), RenderError>;

    /// Renders `scene` into `surface`, updating at least the region described by `damage`.
    fn render(
        &mut self,
        surface: &mut Self::Surface,
        scene: &Scene,
        damage: &Damage,
    ) -> Result<FrameStats, RenderError>;

    /// Presents the rendered surface to the host display (no-op for offscreen CPU buffers).
    fn present(&mut self, surface: &mut Self::Surface) -> Result<(), RenderError>;
}
