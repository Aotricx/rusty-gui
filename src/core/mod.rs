//! Core framework primitives shared across runtime, widget tree, layout, input, and rendering.

pub mod id;
pub mod invalidation;

pub use id::{ClipId, ElementKey, LayerId, TransformId, WindowId};
pub use invalidation::{Invalidation, RedrawRequest};
