//! Consecutive compatible draw-command batching preserving strict painter order.

use std::ops::Range;

use crate::core::{ClipId, LayerId};
use crate::scene::primitive::{Primitive, TextureId};
use crate::scene::recorder::DrawCommand;

/// Rendering pipeline required for a batch of homogeneous primitives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PipelineKind {
    /// Analytical SDF rounded rectangles and inner-aligned borders.
    Quad,
    /// Analytical SDF soft drop shadows.
    Shadow,
    /// Shaped glyph / text runs.
    Text,
    /// Anti-aliased line segments.
    Line,
    /// Anti-aliased filled circles.
    Circle,
    /// Filled polygons.
    Polygon,
    /// Textured RGBA8 image quads.
    Image,
    /// Groups composited from their own offscreen texture.
    Composite,
}

/// Alpha compositing mode for a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    /// Standard Porter-Duff source-over alpha blending.
    #[default]
    SourceOver,
}

/// Key identifying whether consecutive draw commands may share a single batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatchKey {
    /// Primitive pipeline kind.
    pub pipeline: PipelineKind,
    /// Active clip region (commands with different clips require separate scissors).
    pub clip: ClipId,
    /// Z-ordering layer.
    pub layer: LayerId,
    /// Bound image texture when `pipeline == PipelineKind::Image`.
    pub texture: Option<TextureId>,
    /// Active alpha blend mode.
    pub blend: BlendMode,
}

/// A contiguous index range into `Scene::commands` sharing an identical [`BatchKey`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    /// Compatibility key shared by all commands in `range`.
    pub key: BatchKey,
    /// Half-open index range into `Scene::commands`.
    pub range: Range<usize>,
}

/// Computes the [`BatchKey`] for a single [`DrawCommand`].
#[must_use]
pub fn batch_key_for(cmd: &DrawCommand) -> BatchKey {
    let (pipeline, texture) = match &cmd.primitive {
        Primitive::Quad(_) => (PipelineKind::Quad, None),
        Primitive::Shadow(_) => (PipelineKind::Shadow, None),
        Primitive::TextRun(_) => (PipelineKind::Text, None),
        Primitive::Line(_) => (PipelineKind::Line, None),
        Primitive::Circle(_) => (PipelineKind::Circle, None),
        Primitive::Polygon(_) => (PipelineKind::Polygon, None),
        Primitive::Image(img) => (PipelineKind::Image, Some(img.data.texture_id())),
        Primitive::Composite(_) => (PipelineKind::Composite, None),
    };
    BatchKey {
        pipeline,
        clip: cmd.clip,
        layer: cmd.layer,
        texture,
        blend: BlendMode::SourceOver,
    }
}

/// Merges strictly consecutive compatible draw commands into [`Batch`]es.
///
/// Commands are never reordered across incompatible primitives, clips, layers, or textures,
/// preserving exact painter order for overlapping translucent content.
#[must_use]
pub(crate) fn build_batches(commands: &[DrawCommand]) -> Vec<Batch> {
    let mut batches: Vec<Batch> = Vec::new();
    for (idx, cmd) in commands.iter().enumerate() {
        let key = batch_key_for(cmd);
        if let Some(last) = batches.last_mut() {
            if last.key == key {
                last.range.end = idx + 1;
                continue;
            }
        }
        batches.push(Batch {
            key,
            range: idx..idx + 1,
        });
    }
    batches
}
