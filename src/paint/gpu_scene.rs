//! A shader scene a GPU host can draw as the window backdrop.

use crate::scene::ImageData;

pub(super) fn valid_inputs(images: &[&ImageData]) -> bool {
    images.len() <= 2
        && images
            .iter()
            .all(|img| !img.rgba().is_empty() && img.width() <= 8192 && img.height() <= 8192)
        && images.iter().map(|img| img.rgba().len()).sum::<usize>() <= 64 * 1024 * 1024
}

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
/// only when `time`, the inputs or the size changes, never per frame of foreground changes.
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
        self.render_textured_rgba(width, height, time, &[])
    }

    /// Like [`Self::render_rgba`] with the same inputs as [`crate::Canvas::backdrop_textured_scene`].
    #[must_use]
    pub fn render_textured_rgba(
        &self,
        width: u32,
        height: u32,
        time: f32,
        images: &[&ImageData],
    ) -> Option<Vec<u8>> {
        if !valid_inputs(images) {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            crate::platform::render_gpu_scene(self, width, height, time, images)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (width, height, time);
            None
        }
    }
}

/// A built-in OpenGL backdrop and optional frosted regions. See
/// [`crate::Canvas::backdrop_gl_scene`] for the fragment program contract.
pub struct GlScene<'a> {
    /// A trusted, static fragment program without a version line.
    pub source: &'static str,
    /// Physical output size in pixels.
    pub size: (u32, u32),
    /// Logical to physical pixel ratio.
    pub scale: f32,
    /// Scene clock in seconds.
    pub time: f32,
    /// Whether this is the dark palette.
    pub dark: bool,
    /// Top-down RGBA8 textures for the program, in order.
    pub inputs: &'a [&'a ImageData],
    /// Optional top-down straight-alpha artwork over the moving scene.
    pub overlay: Option<&'a ImageData>,
    /// Strength of the shared blur, from zero to 100.
    pub strength: u8,
    /// Rounded regions in logical coordinates that show the blurred copy.
    pub panes: &'a [(crate::Rect, crate::CornerRadii)],
}
impl GlScene<'_> {
    pub(super) fn key(&self) -> super::Hash64 {
        let mut h = super::Hash64::new(16);
        h.u64(self.source.as_ptr() as u64)
            .u64(self.source.len() as u64)
            .u64(self.size.0.into())
            .u64(self.size.1.into())
            .f32(self.scale)
            .f32(self.time)
            .u64(self.dark.into())
            .u64(self.strength.into())
            .u64(self.inputs.len() as u64);
        for input in self.inputs.iter().copied().chain(self.overlay) {
            h.u64(input.texture_id().0);
        }
        for &(r, c) in self.panes {
            h.rect(r)
                .f32(c.top_left)
                .f32(c.top_right)
                .f32(c.bottom_left)
                .f32(c.bottom_right);
        }
        h
    }
}
