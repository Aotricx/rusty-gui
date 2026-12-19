//! Owned backend-independent rendering scene, clip/transform recording, batching, and damage.

pub mod batch;
pub mod damage;
pub mod primitive;
pub mod recorder;

pub use batch::{Batch, BatchKey, BlendMode, PipelineKind, batch_key_for};
pub use damage::{Damage, DamageTracker};
pub use primitive::{
    CirclePrim, ImageData, ImagePrim, LinePrim, MAX_IMAGE_BYTES, Primitive, Quad, Shadow, TextRun,
    TextureId,
};
pub use recorder::{Clip, DrawCommand, GroupMark, Scene, SceneBuilder, SceneFragment, Transform};
