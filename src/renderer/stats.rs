//! Per-frame rendering telemetry and performance counters.

/// Telemetry reported by a [`crate::renderer::Renderer`] for a single rendered frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameStats {
    /// Total number of draw commands recorded in the [`crate::scene::Scene`].
    pub commands_total: usize,
    /// Number of commands that contributed to at least one dirty tile.
    pub commands_drawn: usize,
    /// Number of commands skipped (zero-area, clipped out, or outside dirty tiles).
    pub commands_culled: usize,
    /// Number of tiles cleared and rasterized during this frame.
    pub dirty_tiles: usize,
    /// Total number of tiles covering the surface.
    pub total_tiles: usize,
    /// Elapsed rasterization time in microseconds.
    pub raster_us: u64,
}
