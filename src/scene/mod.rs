//! Owned backend-independent rendering scene, clip/transform recording, batching, and damage.

pub mod batch;
pub mod composite;
pub mod damage;
pub mod order;
pub mod primitive;
pub mod recorder;
pub(crate) mod reduce;

pub use batch::{Batch, BatchKey, BlendMode, PipelineKind, batch_key_for};
pub use composite::CompositePrim;
pub use damage::{Damage, DamageTracker};
pub use order::{
    BoundsIndex, DrawClass, PlannedBatch, RenderPlan, assign_levels, sequential_draw_calls,
};
pub use primitive::{
    CirclePrim, ImageData, ImagePrim, LinePrim, MAX_IMAGE_BYTES, PolygonPrim, Primitive, Quad,
    Shadow, TextRun, TextureId,
};
pub use recorder::{Clip, DrawCommand, GroupMark, Scene, SceneBuilder, SceneFragment, Transform};
