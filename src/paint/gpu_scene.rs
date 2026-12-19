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

impl GpuScene {
    /// Renders the scene once on the system GPU at `width` by `height` pixels and `time`
    /// seconds, as RGBA8 with row 0 at the top: what a GPU host would composite. `None` when
    /// this platform has no GPU scene host, no device is available or the GPU rejects the
    /// program. Meant for tests and previews that compare the shader with a CPU twin.
    #[must_use]
    pub fn render_rgba(&self, width: u32, height: u32, time: f32) -> Option<Vec<u8>> {
        #[cfg(target_os = "macos")]
        {
            crate::platform::render_gpu_scene(self, width, height, time)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (width, height, time);
            None
        }
    }
}
