//! Zero-dependency pure-Rust 2D software renderer with HiDPI scaling, analytical SDF
//! anti-aliased rounded rectangles, borders, focus rings, layered elevation shadows,
//! clipping stack, and proportional vector typography.

use crate::color::Color;
use crate::font::{self, FontWeight};
use crate::geometry::{CornerRadii, Point, Rect};
use crate::scene::{
    CirclePrim, GroupMark, ImageData, ImagePrim, LinePrim, Quad, SceneBuilder, SceneFragment,
    Shadow, TextRun,
};
use crate::theme::ThemeMode;
use std::sync::Arc;

/// An RGBA8 pixel buffer rendered in physical pixels.
#[derive(Debug, Clone)]
pub struct Pixmap {
    /// Physical width in pixels.
    pub width: u32,
    /// Physical height in pixels.
    pub height: u32,
    /// Logical-to-physical scale factor (`1.0` standard, `2.0` Retina).
    pub scale_factor: f32,
    /// Row-major RGBA8 pixel data (`width * height * 4` bytes).
    pub data: Vec<u8>,
}

impl Pixmap {
    /// Allocates a new transparent pixmap sized for logical dimensions at `scale_factor`.
    #[must_use]
    pub fn new(logical_width: u32, logical_height: u32, scale_factor: f32) -> Self {
        let scale = scale_factor.clamp(1.0, 4.0);
        let width = ((logical_width as f32) * scale).round().max(1.0) as u32;
        let height = ((logical_height as f32) * scale).round().max(1.0) as u32;
        Self {
            width,
            height,
            scale_factor: scale,
            data: vec![0; (width as usize) * (height as usize) * 4],
        }
    }

    /// Reads the color of the physical pixel at `(x, y)`.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        if x >= self.width || y >= self.height {
            return Color::TRANSPARENT;
        }
        let i = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Color::rgba(
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        )
    }

    /// Returns a drawing canvas targeting this pixmap.
    pub fn canvas(&mut self) -> Canvas<'_> {
        Canvas::new(self)
    }
}

/// CPU rasterizing drawing surface over a `Pixmap` using logical pixel coordinates.
///
/// This is the pixel-producing half of [`Canvas`]; the CPU renderer replays recorded
/// scenes through it, and `Canvas` delegates to it when it targets a pixmap.
pub(crate) struct Raster<'a> {
    pixmap: &'a mut Pixmap,
    clip_stack: Vec<Rect>,
}

impl<'a> Raster<'a> {
    /// Creates a new rasterizer bound to `pixmap`.
    pub(crate) fn new(pixmap: &'a mut Pixmap) -> Self {
        let full = Rect::new(
            0.0,
            0.0,
            pixmap.width as f32 / pixmap.scale_factor,
            pixmap.height as f32 / pixmap.scale_factor,
        );
        Self {
            pixmap,
            clip_stack: vec![full],
        }
    }

    /// Returns the active clip rectangle in logical pixels.
    #[must_use]
    pub fn current_clip(&self) -> Rect {
        self.clip_stack.last().copied().unwrap_or(Rect::ZERO)
    }

    /// Pushes a new clip rectangle intersected with the current clip region.
    pub fn push_clip(&mut self, rect: Rect) {
        let next = self
            .current_clip()
            .intersection(&rect)
            .unwrap_or(Rect::ZERO);
        self.clip_stack.push(next);
    }

    /// Restores the previous clip rectangle.
    pub fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    /// Clears the entire pixmap to `color`.
    pub fn clear(&mut self, color: Color) {
        for chunk in self.pixmap.data.chunks_exact_mut(4) {
            chunk[0] = color.r;
            chunk[1] = color.g;
            chunk[2] = color.b;
            chunk[3] = color.a;
        }
    }

    fn pixel_bounds(&self, bounds: Rect) -> Option<PixelBounds> {
        let r = bounds.intersection(&self.current_clip())?;
        let scale = self.pixmap.scale_factor;
        Some(PixelBounds {
            x0: (r.x * scale).floor() as u32,
            y0: (r.y * scale).floor() as u32,
            x1: ((r.right() * scale).ceil() as u32).min(self.pixmap.width),
            y1: ((r.bottom() * scale).ceil() as u32).min(self.pixmap.height),
        })
    }

    pub(crate) fn clear_clip(&mut self, color: Color) {
        if let Some(r) = self.pixel_bounds(self.current_clip()) {
            let w = self.pixmap.width as usize;
            for y in r.y0..r.y1 {
                let row = y as usize * w;
                for pixel in self.pixmap.data[(row + r.x0 as usize) * 4..(row + r.x1 as usize) * 4]
                    .chunks_exact_mut(4)
                {
                    pixel.copy_from_slice(&[color.r, color.g, color.b, color.a]);
                }
            }
        }
    }

    pub(crate) fn draw_custom_shadow(&mut self, shadow: &Shadow, offset: Point) {
        if shadow.color.a == 0 || shadow.bounds.is_empty() {
            return;
        }
        let scale = self.pixmap.scale_factor;
        let shadow_rect = Rect::new(
            shadow.bounds.x + offset.x + shadow.offset.x,
            shadow.bounds.y + offset.y + shadow.offset.y,
            shadow.bounds.width,
            shadow.bounds.height,
        )
        .inflate(shadow.spread);
        if shadow_rect.is_empty() {
            return;
        }
        let blur = shadow.blur_radius.max(0.0);
        let expanded = shadow_rect.inflate(blur + 1.0);
        let Some(vis) = self.pixel_bounds(expanded) else {
            return;
        };

        let cx = (shadow_rect.x + shadow_rect.width * 0.5) * scale;
        let cy = (shadow_rect.y + shadow_rect.height * 0.5) * scale;
        let hx = shadow_rect.width * 0.5 * scale;
        let hy = shadow_rect.height * 0.5 * scale;
        let blur_px = blur * scale;
        let max_r = hx.min(hy);
        let r_tl = ((shadow.radii.top_left + shadow.spread).max(0.0) * scale).min(max_r);
        let r_tr = ((shadow.radii.top_right + shadow.spread).max(0.0) * scale).min(max_r);
        let r_br = ((shadow.radii.bottom_right + shadow.spread).max(0.0) * scale).min(max_r);
        let r_bl = ((shadow.radii.bottom_left + shadow.spread).max(0.0) * scale).min(max_r);

        for py in vis.y0..vis.y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in vis.x0..vis.x1 {
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                let falloff = if blur_px <= 0.5 {
                    (0.5 - dist).clamp(0.0, 1.0)
                } else if dist < blur_px {
                    let t = (1.0 - (dist.max(0.0) / blur_px)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                } else {
                    0.0
                };
                if falloff > 0.004 {
                    self.blend_pixel(px, py, shadow.color, falloff);
                }
            }
        }
    }

    /// Samples an RGBA image bilinearly over `mapping`, cropped to the rounded
    /// destination `rect`. The mapping may be larger for center-cropped content.
    pub fn draw_image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        if data.is_empty() || mapping.is_empty() || !opacity.is_finite() || opacity <= 0. {
            return;
        }
        let Some(rect) = mapping.intersection(&rect) else {
            return;
        };
        let Some(vis) = self.pixel_bounds(rect) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let dst_x0 = mapping.x * scale;
        let dst_y0 = mapping.y * scale;
        let dst_w = mapping.width * scale;
        let dst_h = mapping.height * scale;
        let cx = rect.center().x * scale;
        let cy = rect.center().y * scale;
        let hx = rect.width * scale * 0.5;
        let hy = rect.height * scale * 0.5;
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);
        let src_w = data.width();
        let src_h = data.height();
        let rgba = data.rgba();
        let opacity = opacity.clamp(0.0, 1.0);

        for py in vis.y0..vis.y1 {
            let fy = py as f32 + 0.5;
            let dy = fy - cy;
            let v = ((fy - dst_y0) / dst_h).clamp(0.0, 1.0);
            for px in vis.x0..vis.x1 {
                let fx = px as f32 + 0.5;
                let dx = fx - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let shape_cov = (0.5 - sd_rounded_box(dx, dy, hx, hy, r)).clamp(0., 1.);
                if shape_cov <= 0.0 {
                    continue;
                }
                let u = ((fx - dst_x0) / dst_w).clamp(0.0, 1.0);
                let texel = sample_bilinear(rgba, src_w, src_h, u, v);
                if texel.a > 0 {
                    self.blend_pixel(px, py, texel, opacity * shape_cov);
                }
            }
        }
    }

    /// Fills an anti-aliased rounded rectangle using an analytical signed distance field.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        if color.a == 0 || rect.is_empty() {
            return;
        }
        let Some(visible) = rect.intersection(&self.current_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (rect.x + rect.width * 0.5) * scale;
        let cy = (rect.y + rect.height * 0.5) * scale;
        let hx = rect.width * 0.5 * scale;
        let hy = rect.height * 0.5 * scale;
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);

        // Fast interior band where pixels are guaranteed 100% inside the rounded rect.
        let r_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        let inner_x0 = (cx - hx + r_max + 1.0).ceil().max(x0 as f32) as u32;
        let inner_x1 = (cx + hx - r_max - 1.0)
            .floor()
            .min(x1 as f32)
            .max(inner_x0 as f32) as u32;
        let inner_y0 = (cy - hy + 1.0).ceil().max(y0 as f32) as u32;
        let inner_y1 = (cy + hy - 1.0).floor().min(y1 as f32).max(inner_y0 as f32) as u32;

        let mid_y0 = (cy - hy + r_max + 1.0).ceil().max(y0 as f32) as u32;
        let mid_y1 = (cy + hy - r_max - 1.0)
            .floor()
            .min(y1 as f32)
            .max(mid_y0 as f32) as u32;
        let full_x0 = (cx - hx + 1.0).ceil().max(x0 as f32) as u32;
        let full_x1 = (cx + hx - 1.0).floor().min(x1 as f32).max(full_x0 as f32) as u32;

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let (fast_x0, fast_x1) = if py >= mid_y0 && py < mid_y1 {
                (full_x0, full_x1)
            } else if py >= inner_y0 && py < inner_y1 {
                (inner_x0, inner_x1)
            } else {
                (x1, x1)
            };

            let mut px = x0;
            while px < x1 {
                if px == fast_x0 && fast_x0 < fast_x1 {
                    self.fill_span(py, fast_x0, fast_x1, color);
                    px = fast_x1;
                    continue;
                }
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                let coverage = (0.5 - dist).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend_pixel(px, py, color, coverage);
                }
                px += 1;
            }
        }
    }

    /// Strokes an inner-aligned anti-aliased rounded rectangle border.
    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        stroke_width: f32,
        color: Color,
    ) {
        if color.a == 0 || stroke_width <= 0.0 || rect.is_empty() {
            return;
        }
        let Some(visible) = rect.intersection(&self.current_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (rect.x + rect.width * 0.5) * scale;
        let cy = (rect.y + rect.height * 0.5) * scale;
        let hx = rect.width * 0.5 * scale;
        let hy = rect.height * 0.5 * scale;
        let sw = (stroke_width * scale).max(1.0);
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);

        // A border cannot contribute inside the inner edge. Keep the
        // entire corner squares and an extra pixel around the AA band.
        let inset = (sw + 1.).max(r_tl).max(r_tr).max(r_bl).max(r_br);
        let left = ((cx - hx + inset).ceil() as u32).clamp(x0, x1);
        let right = ((cx + hx - inset).floor() as u32).clamp(left, x1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let (end, start) = if dy.abs() <= hy - sw - 1. {
                (left, right)
            } else {
                (x1, x1)
            };
            for px in (x0..end).chain(start..x1) {
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                // Inner border band lies in [-sw, 0].
                let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
                let inner_cov = (dist + sw + 0.5).clamp(0.0, 1.0);
                let coverage = outer_cov.min(inner_cov);
                if coverage > 0.0 {
                    self.blend_pixel(px, py, color, coverage);
                }
            }
        }
    }

    /// Draws a subtle layered elevation shadow behind `rect` (`level` in `1..=4`).
    pub fn draw_elevation_shadow(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        level: u8,
        mode: ThemeMode,
    ) {
        if level == 0 || rect.is_empty() {
            return;
        }
        let (blur, y_offset, alpha_scale) = match level {
            1 => (4.0_f32, 1.0_f32, 0.10_f32),
            2 => (10.0, 3.0, 0.14),
            3 => (18.0, 6.0, 0.20),
            _ => (28.0, 10.0, 0.26),
        };
        let alpha = match mode {
            ThemeMode::Dark => alpha_scale * 1.4,
            ThemeMode::Light => alpha_scale * 0.65,
        };
        let shadow_rect = Rect::new(rect.x, rect.y + y_offset, rect.width, rect.height);
        let expanded = shadow_rect.inflate(blur);
        let Some(visible) = expanded.intersection(&self.current_clip()) else {
            return;
        };

        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (shadow_rect.x + shadow_rect.width * 0.5) * scale;
        let cy = (shadow_rect.y + shadow_rect.height * 0.5) * scale;
        let hx = shadow_rect.width * 0.5 * scale;
        let hy = shadow_rect.height * 0.5 * scale;
        let blur_px = (blur * scale).max(1.0);
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);
        let shadow_color = Color::rgba(0, 0, 0, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);

        // Skip the opaque core fully covered by `rect` itself.
        let r_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        let skip_x0 = ((rect.x * scale) + r_max + 1.0).ceil().max(x0 as f32) as u32;
        let skip_x1 = ((rect.right() * scale) - r_max - 1.0)
            .floor()
            .min(x1 as f32)
            .max(skip_x0 as f32) as u32;
        let skip_y0 = ((rect.y * scale) + r_max + 1.0).ceil().max(y0 as f32) as u32;
        let skip_y1 = ((rect.bottom() * scale) - r_max - 1.0)
            .floor()
            .min(y1 as f32)
            .max(skip_y0 as f32) as u32;

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let in_skip_y = py >= skip_y0 && py < skip_y1;
            let mut px = x0;
            while px < x1 {
                if in_skip_y && px == skip_x0 && skip_x0 < skip_x1 {
                    px = skip_x1;
                    continue;
                }
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                if dist < blur_px {
                    let t = (1.0 - (dist.max(0.0) / blur_px)).clamp(0.0, 1.0);
                    let falloff = t * t * (3.0 - 2.0 * t);
                    if falloff > 0.004 {
                        self.blend_pixel(px, py, shadow_color, falloff);
                    }
                }
                px += 1;
            }
        }
    }

    /// Draws an anti-aliased line segment between `a` and `b`.
    pub fn draw_line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        if color.a == 0 || width <= 0.0 {
            return;
        }
        let pad = width * 0.5 + 1.5;
        let bounds = Rect::new(
            a.x.min(b.x) - pad,
            a.y.min(b.y) - pad,
            (a.x - b.x).abs() + pad * 2.0,
            (a.y - b.y).abs() + pad * 2.0,
        );
        let Some(visible) = bounds.intersection(&self.current_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let ax = a.x * scale;
        let ay = a.y * scale;
        let bx = b.x * scale;
        let by = b.y * scale;
        let half_w = (width * scale * 0.5).max(0.5);

        for py in y0..y1 {
            let y = py as f32 + 0.5;
            for px in x0..x1 {
                let x = px as f32 + 0.5;
                let dist = sd_segment(x, y, ax, ay, bx, by) - half_w;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, center: Point, radius: f32, color: Color) {
        if color.a == 0 || radius <= 0.0 {
            return;
        }
        let bounds = Rect::new(
            center.x - radius - 1.0,
            center.y - radius - 1.0,
            (radius + 1.0) * 2.0,
            (radius + 1.0) * 2.0,
        );
        let Some(visible) = bounds.intersection(&self.current_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = center.x * scale;
        let cy = center.y * scale;
        let r = radius * scale;

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let dist = dx.hypot(dy) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    /// Renders a single line of anti-aliased text starting at top-left `origin`.
    pub fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        if color.a == 0 || text.is_empty() || font_size <= 0.0 {
            return;
        }
        let clip = self.current_clip();
        let scale = self.pixmap.scale_factor;

        #[cfg(target_os = "macos")]
        if font::draw_fallback_line(self, text, origin, font_size, weight, color, scale) {
            return;
        }

        // Primary path: cached analytical TrueType glyph bitmaps.
        if let Some(glyphs) = font::shape_truetype_line(text, font_size, scale, weight) {
            let clip_x0 = (clip.x * scale).floor().max(0.0) as i32;
            let clip_y0 = (clip.y * scale).floor().max(0.0) as i32;
            let clip_x1 = (clip.right() * scale).ceil().min(self.pixmap.width as f32) as i32;
            let clip_y1 = (clip.bottom() * scale)
                .ceil()
                .min(self.pixmap.height as f32) as i32;
            if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
                return;
            }

            let base_x = origin.x * scale;
            let base_y = origin.y * scale;
            for sg in glyphs {
                let g = &sg.raster;
                if g.width == 0 || g.height == 0 {
                    continue;
                }
                let gx0 = (base_x + sg.x_px).round() as i32 + g.offset_x;
                let gy0 = (base_y + sg.baseline_y_px).round() as i32 + g.offset_y;
                let gx1 = gx0 + g.width as i32;
                let gy1 = gy0 + g.height as i32;

                let vx0 = gx0.max(clip_x0);
                let vy0 = gy0.max(clip_y0);
                let vx1 = gx1.min(clip_x1);
                let vy1 = gy1.min(clip_y1);
                if vx0 >= vx1 || vy0 >= vy1 {
                    continue;
                }

                for py in vy0..vy1 {
                    let sy = (py - gy0) as usize;
                    let src_row = sy * (g.width as usize);
                    for px in vx0..vx1 {
                        let sx = (px - gx0) as usize;
                        let cov_u8 = g.coverage[src_row + sx];
                        if cov_u8 > 0 {
                            self.blend_pixel(
                                px as u32,
                                py as u32,
                                color,
                                f32::from(cov_u8) / 255.0,
                            );
                        }
                    }
                }
            }
            return;
        }

        // Minimal fallback when running without any system TTF files.
        let u = font::unit_scale(font_size);
        let lh = font::line_height(font_size);
        let y_top = origin.y + ((lh - 12.5 * u) * 0.5).max(0.0);
        let stroke_r = (font_size * weight.stroke_factor() * scale).max(0.55);

        let mut pen_x = origin.x;
        for ch in text.chars() {
            let glyph = font::fallback_glyph(ch);
            let adv = glyph.advance * u;
            let glyph_rect = Rect::new(pen_x - 1.5, y_top - 1.5, adv + 3.0, 14.5 * u + 3.0);
            if !glyph.segments.is_empty() {
                if let Some(visible) = glyph_rect.intersection(&clip) {
                    let x0 = (visible.x * scale).floor().max(0.0) as u32;
                    let y0 = (visible.y * scale).floor().max(0.0) as u32;
                    let x1 = (visible.right() * scale)
                        .ceil()
                        .min(self.pixmap.width as f32) as u32;
                    let y1 = (visible.bottom() * scale)
                        .ceil()
                        .min(self.pixmap.height as f32) as u32;

                    let ox = pen_x * scale;
                    let oy = y_top * scale;
                    let us = u * scale;

                    for py in y0..y1 {
                        let y = py as f32 + 0.5;
                        for px in x0..x1 {
                            let x = px as f32 + 0.5;
                            let mut min_d = f32::MAX;
                            for &(sx0, sy0, sx1, sy1) in glyph.segments {
                                let d = sd_segment(
                                    x,
                                    y,
                                    ox + sx0 * us,
                                    oy + sy0 * us,
                                    ox + sx1 * us,
                                    oy + sy1 * us,
                                );
                                if d < min_d {
                                    min_d = d;
                                }
                            }
                            let cov = (0.5 - (min_d - stroke_r)).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                self.blend_pixel(px, py, color, cov);
                            }
                        }
                    }
                }
            }
            pen_x += adv;
        }
    }

    #[inline]
    fn fill_span(&mut self, y: u32, x0: u32, x1: u32, color: Color) {
        if color.a == 255 {
            let row = (y as usize) * (self.pixmap.width as usize);
            let start = (row + x0 as usize) * 4;
            let end = (row + x1 as usize) * 4;
            for chunk in self.pixmap.data[start..end].chunks_exact_mut(4) {
                chunk[0] = color.r;
                chunk[1] = color.g;
                chunk[2] = color.b;
                chunk[3] = 255;
            }
        } else {
            for px in x0..x1 {
                self.blend_pixel(px, y, color, 1.0);
            }
        }
    }

    #[inline]
    fn blend_pixel(&mut self, x: u32, y: u32, color: Color, coverage: f32) {
        let i = ((y as usize) * (self.pixmap.width as usize) + (x as usize)) * 4;
        let src_a = (f32::from(color.a) / 255.0) * coverage;
        if src_a <= 0.0 {
            return;
        }
        if src_a >= 0.999 {
            self.pixmap.data[i] = color.r;
            self.pixmap.data[i + 1] = color.g;
            self.pixmap.data[i + 2] = color.b;
            self.pixmap.data[i + 3] = 255;
            return;
        }
        let dst = Color::rgba(
            self.pixmap.data[i],
            self.pixmap.data[i + 1],
            self.pixmap.data[i + 2],
            self.pixmap.data[i + 3],
        );
        let src = Color::rgba(
            color.r,
            color.g,
            color.b,
            (src_a * 255.0).round().clamp(0.0, 255.0) as u8,
        );
        let out = src.blend_over(dst);
        self.pixmap.data[i] = out.r;
        self.pixmap.data[i + 1] = out.g;
        self.pixmap.data[i + 2] = out.b;
        self.pixmap.data[i + 3] = out.a;
    }
}

/// Drawing surface in logical pixel coordinates with two interchangeable targets.
///
/// * **Pixmap target** ([`Pixmap::canvas`], [`Canvas::new`]) rasterizes immediately on the CPU
///   with analytical SDF anti-aliasing.
/// * **Recording target** ([`Canvas::record`]) appends the equivalent scene
///   [`Primitive`](crate::scene::Primitive)s (`Quad`, `Shadow`, `TextRun`, `Line`, `Circle`,
///   `Image`) to a [`SceneBuilder`] and clip push/pop to scene clips. Replaying that scene
///   with [`CpuRenderer`](crate::renderer::CpuRenderer) reproduces the pixmap output, while GPU
///   backends can consume the primitives directly.
///
/// Widgets use the same API for both; nothing is silently rasterized while recording.
/// The only intentional exception is composite layers a widget builds itself on an offscreen
/// pixmap (for example a cross-fade layer) — those reach the scene as one `Image` primitive.
pub struct Canvas<'a> {
    target: Target<'a>,
}

enum Target<'a> {
    Pixmap(Raster<'a>),
    Record(Recorder<'a>),
}

struct Recorder<'a> {
    scene: &'a mut SceneBuilder,
    clip_stack: Vec<Rect>,
}

impl<'a> Canvas<'a> {
    /// Starts capturing the primitives recorded from here on. `None` on a pixmap canvas, which
    /// rasterizes immediately and has nothing to capture.
    #[must_use]
    pub fn begin_group(&self) -> Option<GroupMark> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => Some(r.scene.begin_group()),
        }
    }

    /// Finishes the capture started by [`Canvas::begin_group`]. `None` when the group cannot
    /// be replayed later (see [`SceneBuilder::end_group`]).
    #[must_use]
    pub fn end_group(&self, mark: GroupMark) -> Option<SceneFragment> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => r.scene.end_group(mark),
        }
    }

    /// Replays a captured fragment. Returns `false` (nothing drawn) on a pixmap canvas or when
    /// the fragment's capture context (clip, translation, layer) no longer matches.
    pub fn insert_fragment(&mut self, fragment: &SceneFragment) -> bool {
        match &mut self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.insert_fragment(fragment),
        }
    }

    /// Replays a captured fragment moved by `delta`; see
    /// [`SceneBuilder::insert_fragment_translated`]. `false` on a pixmap canvas or when the
    /// fragment cannot be moved exactly.
    pub fn insert_fragment_translated(&mut self, fragment: &SceneFragment, delta: Point) -> bool {
        match &mut self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.insert_fragment_translated(fragment, delta),
        }
    }

    /// Whether `fragment` could be replayed now (recording canvas, same capture context).
    #[must_use]
    pub fn fragment_fits(&self, fragment: &SceneFragment) -> bool {
        match &self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.fragment_fits(fragment),
        }
    }

    /// Commands recorded so far (`None` on a pixmap canvas).
    #[must_use]
    pub fn recorded_commands(&self) -> Option<usize> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => Some(r.scene.command_count()),
        }
    }

    /// Creates a new canvas bound to `pixmap`.
    pub fn new(pixmap: &'a mut Pixmap) -> Self {
        Self {
            target: Target::Pixmap(Raster::new(pixmap)),
        }
    }

    /// Creates a canvas that records primitives into `scene` instead of rasterizing.
    ///
    /// `width` and `height` are the logical surface size and form the initial clip.
    pub fn record(scene: &'a mut SceneBuilder, width: f32, height: f32) -> Self {
        Self {
            target: Target::Record(Recorder {
                scene,
                clip_stack: vec![Rect::new(0.0, 0.0, width, height)],
            }),
        }
    }

    /// Returns `true` when this canvas records scene primitives rather than pixels.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        matches!(self.target, Target::Record(_))
    }

    /// Returns the active clip rectangle in logical pixels.
    #[must_use]
    pub fn current_clip(&self) -> Rect {
        match &self.target {
            Target::Pixmap(r) => r.current_clip(),
            Target::Record(r) => r.clip_stack.last().copied().unwrap_or(Rect::ZERO),
        }
    }

    /// Pushes a new clip rectangle intersected with the current clip region.
    pub fn push_clip(&mut self, rect: Rect) {
        match &mut self.target {
            Target::Pixmap(r) => r.push_clip(rect),
            Target::Record(r) => {
                let current = r.clip_stack.last().copied().unwrap_or(Rect::ZERO);
                r.clip_stack
                    .push(current.intersection(&rect).unwrap_or(Rect::ZERO));
                r.scene.push_clip(rect);
            }
        }
    }

    /// Restores the previous clip rectangle.
    pub fn pop_clip(&mut self) {
        match &mut self.target {
            Target::Pixmap(r) => r.pop_clip(),
            Target::Record(r) => {
                if r.clip_stack.len() > 1 {
                    r.clip_stack.pop();
                    r.scene.pop_clip();
                }
            }
        }
    }

    /// Clears the entire surface to `color`. While recording this discards previously
    /// recorded commands and sets the scene background.
    pub fn clear(&mut self, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.clear(color),
            Target::Record(r) => r.scene.reset(color),
        }
    }

    /// Overwrites the active clip with `color` (pixmap target only; recording scenes carry
    /// their overwrite semantics in the scene background, so this is a no-op there).
    pub(crate) fn clear_clip(&mut self, color: Color) {
        if let Target::Pixmap(r) = &mut self.target {
            r.clear_clip(color);
        }
    }

    pub(crate) fn draw_custom_shadow(&mut self, shadow: &Shadow, offset: Point) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_custom_shadow(shadow, offset),
            Target::Record(r) => {
                let mut shifted = *shadow;
                shifted.bounds.x += offset.x;
                shifted.bounds.y += offset.y;
                r.scene.shadow(shifted);
            }
        }
    }

    /// Samples an RGBA image bilinearly over `mapping`, cropped to the rounded
    /// destination `rect`. The mapping may be larger for center-cropped content.
    ///
    /// While recording, the pixels are copied into a shared buffer; prefer
    /// [`Canvas::draw_shared_image`] when the caller already holds an `Arc<ImageData>`.
    pub fn draw_image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_image(data, mapping, rect, radii, opacity),
            Target::Record(_) => {
                self.draw_shared_image(&Arc::new(data.clone()), mapping, rect, radii, opacity);
            }
        }
    }

    /// Like [`Canvas::draw_image`] for shared pixel data; recording keeps the `Arc` so GPU
    /// backends upload each texture once.
    pub fn draw_shared_image(
        &mut self,
        data: &Arc<ImageData>,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_image(data, mapping, rect, radii, opacity),
            Target::Record(r) => {
                if data.is_empty() || mapping.is_empty() || !opacity.is_finite() || opacity <= 0. {
                    return;
                }
                let Some(visible) = mapping.intersection(&rect) else {
                    return;
                };
                let mut prim = ImagePrim::new(visible, radii, opacity, Arc::clone(data));
                if visible != mapping {
                    prim = prim.with_mapping(mapping);
                }
                r.scene.image(prim);
            }
        }
    }

    /// Fills an axis-aligned rectangle with `color`.
    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.fill_rounded_rect(rect, CornerRadii::ZERO, color);
    }

    /// Fills an anti-aliased rounded rectangle using an analytical signed distance field.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.fill_rounded_rect(rect, radii, color),
            Target::Record(r) => {
                if color.a != 0 && !rect.is_empty() {
                    r.scene.quad(Quad::filled(rect, radii, color));
                }
            }
        }
    }

    /// Strokes an inner-aligned anti-aliased rounded rectangle border.
    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        stroke_width: f32,
        color: Color,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.stroke_rounded_rect(rect, radii, stroke_width, color),
            Target::Record(r) => {
                if color.a != 0 && stroke_width > 0.0 && !rect.is_empty() {
                    r.scene
                        .quad(Quad::stroked(rect, radii, color, stroke_width));
                }
            }
        }
    }

    /// Draws a standard accessible focus ring outside `rect` (`offset` gap, `width` stroke).
    pub fn draw_focus_ring(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        offset: f32,
        color: Color,
    ) {
        let expansion = offset + width;
        let outer = rect.inflate(expansion);
        let outer_radii = CornerRadii {
            top_left: radii.top_left + expansion,
            top_right: radii.top_right + expansion,
            bottom_right: radii.bottom_right + expansion,
            bottom_left: radii.bottom_left + expansion,
        };
        self.stroke_rounded_rect(outer, outer_radii, width, color);
    }

    /// Draws a subtle layered elevation shadow behind `rect` (`level` in `1..=4`).
    pub fn draw_elevation_shadow(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        level: u8,
        mode: ThemeMode,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_elevation_shadow(rect, radii, level, mode),
            Target::Record(r) => {
                if level != 0 && !rect.is_empty() {
                    r.scene.elevation_shadow(rect, radii, level, mode);
                }
            }
        }
    }

    /// Draws an anti-aliased line segment between `a` and `b`.
    pub fn draw_line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_line(a, b, width, color),
            Target::Record(r) => {
                if color.a != 0 && width > 0.0 {
                    r.scene.line(LinePrim::new(a, b, width, color));
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, center: Point, radius: f32, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.fill_circle(center, radius, color),
            Target::Record(r) => {
                if color.a != 0 && radius > 0.0 {
                    r.scene.circle(CirclePrim::new(center, radius, color));
                }
            }
        }
    }

    /// Renders a single line of anti-aliased text starting at top-left `origin`.
    pub fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_text(text, origin, font_size, weight, color),
            Target::Record(r) => {
                if color.a != 0 && !text.is_empty() && font_size > 0.0 {
                    r.scene
                        .text(TextRun::new(text, origin, font_size, weight, color));
                }
            }
        }
    }
}

/// The subset of drawing calls used by mixed-font text painting, implemented by both the
/// rasterizer and [`Canvas`] so fallback glyph runs work for pixmap and recording targets.
#[cfg(target_os = "macos")]
pub(crate) trait TextSink {
    /// Draws one single-font text span.
    fn draw_text(&mut self, text: &str, origin: Point, size: f32, weight: FontWeight, color: Color);
    /// Draws a shared color-glyph bitmap over `rect`.
    fn draw_shared_image(&mut self, data: &Arc<ImageData>, rect: Rect, opacity: f32);
}

#[cfg(target_os = "macos")]
impl TextSink for Raster<'_> {
    fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        Raster::draw_text(self, text, origin, size, weight, color);
    }
    fn draw_shared_image(&mut self, data: &Arc<ImageData>, rect: Rect, opacity: f32) {
        self.draw_image(data, rect, rect, CornerRadii::ZERO, opacity);
    }
}

#[cfg(target_os = "macos")]
impl TextSink for Canvas<'_> {
    fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        Canvas::draw_text(self, text, origin, size, weight, color);
    }
    fn draw_shared_image(&mut self, data: &Arc<ImageData>, rect: Rect, opacity: f32) {
        Canvas::draw_shared_image(self, data, rect, rect, CornerRadii::ZERO, opacity);
    }
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

struct PixelBounds {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

#[inline]
fn select_corner_radius(dx: f32, dy: f32, tl: f32, tr: f32, br: f32, bl: f32) -> f32 {
    match (dx >= 0.0, dy >= 0.0) {
        (false, false) => tl,
        (true, false) => tr,
        (true, true) => br,
        (false, true) => bl,
    }
}

#[inline]
fn sample_bilinear(rgba: &[u8], w: u32, h: u32, u: f32, v: f32) -> Color {
    let sx = (u * (w as f32) - 0.5).clamp(0.0, (w - 1) as f32);
    let sy = (v * (h as f32) - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = sx.floor() as u32;
    let y0 = sy.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = sx - (x0 as f32);
    let ty = sy - (y0 as f32);

    let c00 = read_texel(rgba, w, x0, y0);
    let c10 = read_texel(rgba, w, x1, y0);
    let c01 = read_texel(rgba, w, x0, y1);
    let c11 = read_texel(rgba, w, x1, y1);

    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    // Weight in premultiplied space so hidden RGB never bleeds across transparent edges.
    let a = w00 * f32::from(c00[3]);
    let b = w10 * f32::from(c10[3]);
    let c = w01 * f32::from(c01[3]);
    let d = w11 * f32::from(c11[3]);
    let alpha = a + b + c + d;
    if alpha <= 0. {
        return Color::TRANSPARENT;
    }
    let ch = |i: usize| {
        ((f32::from(c00[i]) * a
            + f32::from(c10[i]) * b
            + f32::from(c01[i]) * c
            + f32::from(c11[i]) * d)
            / alpha)
            .round() as u8
    };
    Color::rgba(ch(0), ch(1), ch(2), alpha.round() as u8)
}

#[inline]
fn read_texel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    if idx + 3 < rgba.len() {
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    } else {
        [0, 0, 0, 0]
    }
}
