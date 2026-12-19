//! Debug overlay: frame time percentiles, scene size and reuse counters.

use super::{
    FrameTimes,
    panel::{self, Corner, IdPool, Line, Tone},
};
use crate::{geometry::Rect, layout::LayoutNode, theme::Theme, tree::ReuseStats};
use std::time::Duration;

/// Numbers shown by the overlay for one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverlaySnapshot {
    /// Frame time at the 50th percentile of the rolling window.
    pub p50: Duration,
    /// Frame time at the 95th percentile.
    pub p95: Duration,
    /// Frame time at the 99th percentile.
    pub p99: Duration,
    /// Frames in the window.
    pub frames: usize,
    /// Draw commands in the most recent scene (`None` before the first one).
    pub primitives: Option<usize>,
    /// Draw batches (GPU draw calls) in the most recent scene.
    pub draw_calls: Option<usize>,
    /// Reuse counters of the most recent frame.
    pub reuse: ReuseStats,
}

impl OverlaySnapshot {
    /// Builds a snapshot from a frame-time window and the latest scene/reuse numbers.
    #[must_use]
    pub fn new(
        times: &FrameTimes,
        primitives: Option<usize>,
        draw_calls: Option<usize>,
        reuse: ReuseStats,
    ) -> Self {
        Self {
            p50: times.percentile(50.),
            p95: times.percentile(95.),
            p99: times.percentile(99.),
            frames: times.len(),
            primitives,
            draw_calls,
            reuse,
        }
    }

    fn lines(&self) -> Vec<Line> {
        let ms = |d: Duration| format!("{:.2}", d.as_secs_f64() * 1000.);
        let count = |n: Option<usize>| n.map_or_else(|| "–".to_owned(), |n| n.to_string());
        let r = &self.reuse;
        vec![
            Line::new("Debug overlay", Tone::Title),
            Line::new(
                format!(
                    "Frame ms  p50 {}  p95 {}  p99 {}",
                    ms(self.p50),
                    ms(self.p95),
                    ms(self.p99)
                ),
                Tone::Body,
            ),
            Line::new(format!("Window  {} frames", self.frames), Tone::Muted),
            Line::new(
                format!(
                    "Primitives {}  ·  draw calls {}",
                    count(self.primitives),
                    count(self.draw_calls)
                ),
                Tone::Body,
            ),
            Line::new(
                format!(
                    "Subtrees  painted {} reused {} (moved {})",
                    r.paints_recorded, r.paints_reused, r.paints_moved
                ),
                Tone::Body,
            ),
            Line::new(
                format!(
                    "Layouts  computed {} reused {}  ·  reconciles skipped {}",
                    r.layouts_computed, r.layouts_reused, r.reconciles_skipped
                ),
                Tone::Muted,
            ),
        ]
    }
}

/// Layout of the overlay panel: top-left of `area`, bottom-left when that would cover `avoid`.
pub(crate) fn layout(
    theme: &Theme,
    area: Rect,
    snapshot: &OverlaySnapshot,
    avoid: Option<Rect>,
    ids: &IdPool,
) -> LayoutNode {
    let build = |corner| build(theme, area, corner, snapshot, ids);
    let top = build(Corner::TopLeft);
    match avoid {
        Some(rect) if top.bounds.intersection(&rect).is_some() => build(Corner::BottomLeft),
        _ => top,
    }
}

fn build(
    theme: &Theme,
    area: Rect,
    corner: Corner,
    snapshot: &OverlaySnapshot,
    ids: &IdPool,
) -> LayoutNode {
    let spec = panel::Spec {
        corner,
        max_width: 340.,
        name: "Debug overlay",
        live: false,
    };
    panel::layout(theme, area, &spec, &snapshot.lines(), ids)
}
