//! Tiled, damage-tracked CPU software renderer delegating core primitives to `crate::paint::Canvas`.

use crate::runtime::Instant;

use crate::error::RenderError;
use crate::geometry::{Point, Rect};
use crate::paint::{Canvas, Pixmap};
use crate::renderer::backend::{Capabilities, PhysicalSize, Renderer};
use crate::renderer::stats::FrameStats;
use crate::scene::primitive::translate_rect;
use crate::scene::{Damage, DrawCommand, Primitive, Scene};

/// Default physical tile side length (`64 × 64` physical pixels).
pub const DEFAULT_TILE_SIZE: u32 = 64;

/// Minimum allowed physical tile size to avoid pathological grid fragmentation.
const MIN_TILE_SIZE: u32 = 8;

/// Maximum supported CPU surface dimension in physical pixels.
const MAX_CPU_SURFACE_DIM: u32 = 16_384;

/// CPU-owned offscreen RGBA8 rendering surface.
#[derive(Debug, Clone)]
pub struct CpuSurface {
    /// Backing physical RGBA8 pixel buffer.
    pub pixmap: Pixmap,
}

impl CpuSurface {
    /// Allocates a new CPU surface for logical dimensions `(logical_width, logical_height)`
    /// at `scale_factor`.
    #[must_use]
    pub fn new(logical_width: u32, logical_height: u32, scale_factor: f32) -> Self {
        Self {
            pixmap: Pixmap::new(logical_width, logical_height, scale_factor),
        }
    }

    /// Allocates a new CPU surface with exact physical dimensions.
    pub fn from_physical(size: PhysicalSize, scale_factor: f32) -> Result<Self, RenderError> {
        let byte_len = validated_surface_bytes(size, scale_factor)?;
        Ok(Self {
            pixmap: Pixmap {
                width: size.width,
                height: size.height,
                scale_factor: scale_factor.clamp(1.0, 4.0),
                data: vec![0; byte_len],
            },
        })
    }

    /// Returns the current physical dimensions of the surface.
    #[must_use]
    pub const fn physical_size(&self) -> PhysicalSize {
        PhysicalSize::new(self.pixmap.width, self.pixmap.height)
    }
}

/// Tiled, damage-tracked CPU software renderer implementing [`Renderer`].
///
/// Divides the target [`CpuSurface`] into disjoint physical pixel tiles (default `64 × 64`),
/// clears only tiles intersecting [`Damage`], and replays intersecting [`DrawCommand`]s in exact
/// painter order by clipping [`Canvas`] cleanly to each tile.
#[derive(Debug, Clone)]
pub struct CpuRenderer {
    tile_size: u32,
    last_stats: FrameStats,
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRenderer {
    /// Creates a new tiled CPU renderer with the default `64 × 64` physical pixel tile size.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tile_size: DEFAULT_TILE_SIZE,
            last_stats: FrameStats {
                commands_total: 0,
                commands_drawn: 0,
                commands_culled: 0,
                dirty_tiles: 0,
                total_tiles: 0,
                raster_us: 0,
            },
        }
    }

    /// Creates a tiled CPU renderer with a custom physical pixel tile size (clamped to `>= 8`).
    #[must_use]
    pub fn with_tile_size(tile_size: u32) -> Self {
        Self {
            tile_size: tile_size.max(MIN_TILE_SIZE),
            ..Self::new()
        }
    }

    /// Returns the configured physical tile size in pixels.
    #[must_use]
    pub const fn tile_size(&self) -> u32 {
        self.tile_size
    }

    /// Returns the [`FrameStats`] recorded by the most recent [`Renderer::render`] call.
    #[must_use]
    pub const fn last_stats(&self) -> FrameStats {
        self.last_stats
    }

    /// Replays `scene` in strict recorded painter order, without z-order independent
    /// reordering. Reference implementation used to validate [`CpuRenderer::replay_to_canvas`].
    pub fn replay_sequential_to_canvas(scene: &Scene, canvas: &mut Canvas<'_>) {
        canvas.clear_clip(scene.background);
        for cmd in &scene.commands {
            replay_command(canvas, scene, cmd);
        }
    }

    /// Replays a [`Scene`] directly onto an existing [`Canvas`] (for interactive host widgets).
    pub fn replay_to_canvas(scene: &Scene, canvas: &mut Canvas<'_>) {
        canvas.clear_clip(scene.background);
        // Same z-order independent ordering the GPU backends batch by.
        for &index in &scene.render_plan().order {
            replay_command(canvas, scene, &scene.commands[index]);
        }
    }
}

fn replay_command(canvas: &mut Canvas<'_>, scene: &Scene, cmd: &DrawCommand) {
    if cmd.bounds.is_empty() {
        return;
    }
    let pushed_clip = if let Some(clip_rect) = scene.clip_rect(cmd.clip) {
        canvas.push_clip(clip_rect);
        true
    } else {
        false
    };

    let offset = scene.transform_offset(cmd.transform);
    match &cmd.primitive {
        Primitive::Quad(q) => {
            let rect = translate_rect(q.bounds, offset);
            if q.fill.a > 0 {
                canvas.fill_rounded_rect(rect, q.radii, q.fill);
            }
            if q.border.a > 0 && q.border_width > 0.0 {
                canvas.stroke_rounded_rect(rect, q.radii, q.border_width, q.border);
            }
        }
        Primitive::Shadow(s) => {
            let rect = translate_rect(s.bounds, offset);
            if let Some((level, mode)) = s.elevation {
                canvas.draw_elevation_shadow(rect, s.radii, level, mode);
            } else {
                canvas.draw_custom_shadow(s, offset);
            }
        }
        Primitive::TextRun(run) => {
            let origin = Point::new(run.origin.x + offset.x, run.origin.y + offset.y);
            run.with_style(|| {
                canvas.draw_text(&run.text, origin, run.font_size, run.weight, run.color);
            });
        }
        Primitive::Line(line) => {
            let a = Point::new(line.a.x + offset.x, line.a.y + offset.y);
            let b = Point::new(line.b.x + offset.x, line.b.y + offset.y);
            canvas.draw_line(a, b, line.width, line.color);
        }
        Primitive::Circle(circle) => {
            let center = Point::new(circle.center.x + offset.x, circle.center.y + offset.y);
            canvas.fill_circle(center, circle.radius, circle.color);
        }
        Primitive::Polygon(area) => {
            canvas.fill_polygon_at(&area.points, offset, area.color);
        }
        Primitive::Image(img) => {
            let rect = translate_rect(img.bounds, offset);
            let mapping = translate_rect(img.mapped_rect(), offset);
            canvas.draw_image(&img.data, mapping, rect, img.radii, img.opacity);
        }
        Primitive::Composite(group) => {
            let Some(group) = group.shifted(offset, false) else {
                return;
            };
            if group.blur() > 0.0 {
                canvas.draw_layer(
                    group.source(),
                    group.transform(),
                    group.opacity(),
                    |layer| {
                        replay_group(&group, layer);
                    },
                );
                return;
            }
            // A tile or a damaged region rasterizes just the part of the group it shows. Bilinear
            // samples reach one texel past it.
            let visible = group.transform().inverted().and_then(|back| {
                let clip = canvas.current_clip().inflate(1.0);
                let [a, _, _, d, ..] = back.0;
                let at = back.transform_point(Point::new(clip.x, clip.y));
                Rect::new(at.x, at.y, clip.width * a, clip.height * d)
                    .inflate(2.0)
                    .intersection(&group.source())
            });
            if let Some(visible) = visible {
                canvas.draw_layer(visible, group.transform(), group.opacity(), |layer| {
                    CpuRenderer::replay_to_canvas(group.scene(), layer);
                });
            }
        }
    }

    if pushed_clip {
        canvas.pop_clip();
    }
}

/// Draws the content of `group` in the group's own coordinates.
pub(crate) fn replay_group(group: &crate::scene::CompositePrim, canvas: &mut Canvas<'_>) {
    CpuRenderer::replay_to_canvas(group.scene(), canvas);
    if group.blur() > 0.0 {
        canvas.blur_backdrop(group.source(), group.radii(), group.blur());
    }
}

impl Renderer for CpuRenderer {
    type Surface = CpuSurface;

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            name: "cpu",
            partial_damage: true,
            hardware_accelerated: false,
            max_texture_size: MAX_CPU_SURFACE_DIM,
        }
    }

    fn resize(
        &mut self,
        surface: &mut Self::Surface,
        size: PhysicalSize,
        scale_factor: f32,
    ) -> Result<(), RenderError> {
        let byte_len = validated_surface_bytes(size, scale_factor)?;
        surface.pixmap.width = size.width;
        surface.pixmap.height = size.height;
        surface.pixmap.scale_factor = scale_factor.clamp(1.0, 4.0);
        surface.pixmap.data.clear();
        crate::paint::fill_zero(&mut surface.pixmap.data, byte_len);
        Ok(())
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        scene: &Scene,
        damage: &Damage,
    ) -> Result<FrameStats, RenderError> {
        let width = surface.pixmap.width;
        let height = surface.pixmap.height;
        let scale = surface.pixmap.scale_factor;
        let expected_bytes = validated_surface_bytes(PhysicalSize::new(width, height), scale)?;
        if surface.pixmap.data.len() != expected_bytes {
            return Err(RenderError::InvalidSurfaceSize);
        }

        let tile_size = self.tile_size;
        let cols = width.div_ceil(tile_size);
        let rows = height.div_ceil(tile_size);
        let total_tiles = (cols as usize).saturating_mul(rows as usize);
        let commands_total = scene.commands.len();

        // Fast path: Damage::None performs zero rasterization.
        if matches!(damage, Damage::None) {
            let stats = FrameStats {
                commands_total,
                commands_drawn: 0,
                commands_culled: commands_total,
                dirty_tiles: 0,
                total_tiles,
                raster_us: 0,
            };
            self.last_stats = stats;
            return Ok(stats);
        }

        let start = Instant::now();

        // 1. Identify dirty tiles.
        let mut dirty = vec![false; total_tiles];
        match damage {
            Damage::None => {}
            Damage::Full => {
                dirty.fill(true);
            }
            Damage::Regions(rects) => {
                for &rect in rects {
                    if let Some((tx0, ty0, tx1, ty1)) =
                        logical_rect_to_tile_range(rect, scale, width, height, tile_size)
                    {
                        for ty in ty0..=ty1 {
                            let row_base = (ty as usize) * (cols as usize);
                            for tx in tx0..=tx1 {
                                dirty[row_base + (tx as usize)] = true;
                            }
                        }
                    }
                }
            }
        }

        let dirty_tiles = dirty.iter().filter(|&&d| d).count();
        if dirty_tiles == 0 {
            let stats = FrameStats {
                commands_total,
                commands_drawn: 0,
                commands_culled: commands_total,
                dirty_tiles: 0,
                total_tiles,
                raster_us: start.elapsed().as_micros() as u64,
            };
            self.last_stats = stats;
            return Ok(stats);
        }

        // 2. Bin commands into intersecting dirty tiles in exact painter order.
        let mut tile_bins: Vec<Vec<usize>> = (0..total_tiles).map(|_| Vec::new()).collect();
        let mut drawn_flags = vec![false; commands_total];

        let plan = scene.render_plan();
        for &cmd_idx in &plan.order {
            let cmd = &scene.commands[cmd_idx];
            let Some((tx0, ty0, tx1, ty1)) =
                logical_rect_to_tile_range(cmd.bounds, scale, width, height, tile_size)
            else {
                continue;
            };
            for ty in ty0..=ty1 {
                let row_base = (ty as usize) * (cols as usize);
                for tx in tx0..=tx1 {
                    let tile_idx = row_base + (tx as usize);
                    if dirty[tile_idx] {
                        tile_bins[tile_idx].push(cmd_idx);
                        drawn_flags[cmd_idx] = true;
                    }
                }
            }
        }

        // 3. Clear each dirty tile and replay its binned commands cleanly clipped to the tile.
        let mut canvas = surface.pixmap.canvas();
        for ty in 0..rows {
            let py0 = ty * tile_size;
            let py1 = (py0 + tile_size).min(height);
            let row_base = (ty as usize) * (cols as usize);
            for tx in 0..cols {
                let tile_idx = row_base + (tx as usize);
                if !dirty[tile_idx] {
                    continue;
                }
                let px0 = tx * tile_size;
                let px1 = (px0 + tile_size).min(width);

                let tile_px = PixelRect {
                    x0: px0,
                    y0: py0,
                    x1: px1,
                    y1: py1,
                };
                let tile_clip = tile_logical_clip(tile_px, width, height, scale);

                canvas.push_clip(tile_clip);
                canvas.clear_clip(scene.background);
                for &cmd_idx in &tile_bins[tile_idx] {
                    let cmd = &scene.commands[cmd_idx];
                    replay_command(&mut canvas, scene, cmd);
                }
                canvas.pop_clip();
            }
        }

        let commands_drawn = drawn_flags.iter().filter(|&&d| d).count();
        let stats = FrameStats {
            commands_total,
            commands_drawn,
            commands_culled: commands_total.saturating_sub(commands_drawn),
            dirty_tiles,
            total_tiles,
            raster_us: start.elapsed().as_micros() as u64,
        };
        self.last_stats = stats;
        Ok(stats)
    }

    fn present(&mut self, _surface: &mut Self::Surface) -> Result<(), RenderError> {
        // Offscreen CPU RGBA8 surfaces are already up to date after `render`.
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
struct PixelRect {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

fn validated_surface_bytes(size: PhysicalSize, scale_factor: f32) -> Result<usize, RenderError> {
    if size.is_empty()
        || size.width > MAX_CPU_SURFACE_DIM
        || size.height > MAX_CPU_SURFACE_DIM
        || !scale_factor.is_finite()
        || scale_factor <= 0.0
    {
        return Err(RenderError::InvalidSurfaceSize);
    }
    (size.width as usize)
        .checked_mul(size.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or(RenderError::InvalidSurfaceSize)
}

fn logical_rect_to_tile_range(
    rect: Rect,
    scale: f32,
    width: u32,
    height: u32,
    tile_size: u32,
) -> Option<(u32, u32, u32, u32)> {
    if rect.is_empty()
        || !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
    {
        return None;
    }
    let px0 = (rect.x * scale).floor().clamp(0.0, width as f32) as u32;
    let py0 = (rect.y * scale).floor().clamp(0.0, height as f32) as u32;
    let px1 = (rect.right() * scale).ceil().clamp(0.0, width as f32) as u32;
    let py1 = (rect.bottom() * scale).ceil().clamp(0.0, height as f32) as u32;
    if px0 >= px1 || py0 >= py1 {
        return None;
    }
    let tx0 = px0 / tile_size;
    let ty0 = py0 / tile_size;
    let tx1 = (px1 - 1) / tile_size;
    let ty1 = (py1 - 1) / tile_size;
    Some((tx0, ty0, tx1, ty1))
}

/// Computes a logical clip rectangle that maps onto `[tile.x0, tile.x1) × [tile.y0, tile.y1)`
/// under `Canvas`'s `(x * scale).floor() .. (right * scale).ceil()` raster bounds without ever
/// spilling 1 pixel across interior tile seams at non-power-of-two scale factors.
fn tile_logical_clip(tile: PixelRect, width: u32, height: u32, scale: f32) -> Rect {
    let exact_binary_scale = scale == 1.0 || scale == 2.0 || scale == 4.0;
    if exact_binary_scale {
        return Rect::new(
            tile.x0 as f32 / scale,
            tile.y0 as f32 / scale,
            (tile.x1 - tile.x0) as f32 / scale,
            (tile.y1 - tile.y0) as f32 / scale,
        );
    }

    let nudge = |coord: u32| -> f32 { (coord as f32 * 2e-6).clamp(1e-3, 0.05) };

    let x0 = if tile.x0 > 0 {
        (tile.x0 as f32 + nudge(tile.x0)) / scale
    } else {
        0.0
    };
    let y0 = if tile.y0 > 0 {
        (tile.y0 as f32 + nudge(tile.y0)) / scale
    } else {
        0.0
    };
    let x1 = if tile.x1 < width {
        (tile.x1 as f32 - nudge(tile.x1)) / scale
    } else {
        width as f32 / scale
    };
    let y1 = if tile.y1 < height {
        (tile.y1 as f32 - nudge(tile.y1)) / scale
    } else {
        height as f32 / scale
    };

    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}
