//! A shader scene a GPU host can draw as the window backdrop.

/// A full-window shader scene: the program a GPU host compiles and runs for the backdrop (see
/// [`crate::Canvas::backdrop_scene`]).
///
/// `msl` is Metal Shading Language that defines
///
/// ```text
/// float3 scene_pixel(float2 frag, float2 size, float time)
/// ```
///
/// `frag` is the pixel centre with the origin at the bottom left (like GLSL's `gl_FragCoord`),
/// `size` the target size in pixels and `time` seconds. The host adds `#include <metal_stdlib>`,
/// `using namespace metal;` and the vertex and fragment entry points, clamps the result to
/// `0..=1` and draws it opaque. The program is a pure function of its arguments: the host runs it
/// only when `time` or the size changes, never per frame of foreground changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuScene {
    /// Stable id: scenes with the same id are the same program (compiled once).
    pub id: &'static str,
    /// The Metal Shading Language source.
    pub msl: &'static str,
}
