//! Pixmap blitting with opacity and affine transforms, and offscreen layers.

use super::{Canvas, PixelBounds, Pixmap, blend_rgba};
use crate::color::Color;
use crate::geometry::{Point, Rect};
use crate::graphics::Transform2D;
use crate::scene::{CompositePrim, SceneBuilder};
use std::sync::Arc;

/// Upper bound on the physical pixels of one offscreen layer (guards runaway allocations).
const MAX_LAYER_PIXELS: u64 = 64 * 1024 * 1024;

/// Reads premultiplied RGBA at integer texel `(x, y)`; outside the image is transparent.
#[inline]
fn texel(src: &Pixmap, x: i64, y: i64) -> [f32; 4] {
    if x < 0 || y < 0 || x >= i64::from(src.width) || y >= i64::from(src.height) {
        return [0.0; 4];
    }
    let i = ((y as usize) * (src.width as usize) + (x as usize)) * 4;
    let a = f32::from(src.data[i + 3]);
    let k = a / 255.0;
    [
        f32::from(src.data[i]) * k,
        f32::from(src.data[i + 1]) * k,
        f32::from(src.data[i + 2]) * k,
        a,
    ]
}

/// Bilinear sample of `src` at continuous texel-space coordinates (texel centers at +0.5).
/// Everything outside the pixmap is transparent, so edges anti-alias under rotation.
#[inline]
fn sample(src: &Pixmap, u: f32, v: f32) -> [f32; 4] {
    let fx = u - 0.5;
    let fy = v - 0.5;
    let x0 = fx.floor();
    let y0 = fy.floor();
    let tx = fx - x0;
    let ty = fy - y0;
    let (xi, yi) = (x0 as i64, y0 as i64);
    let c = [
        texel(src, xi, yi),
        texel(src, xi + 1, yi),
        texel(src, xi, yi + 1),
        texel(src, xi + 1, yi + 1),
    ];
    let w = [
        (1.0 - tx) * (1.0 - ty),
        tx * (1.0 - ty),
        (1.0 - tx) * ty,
        tx * ty,
    ];
    let mut out = [0.0; 4];
    for (texel, weight) in c.iter().zip(w) {
        for (o, t) in out.iter_mut().zip(texel) {
            *o += t * weight;
        }
    }
    out
}

/// The way through a picture that is drawn turned or scaled: how far one pixel to the right and one
/// pixel down go in it. Each pixel is then two additions, where the whole transform was worked out.
#[derive(Clone, Copy)]
struct Walk {
    /// Texels of pixel (0, 0) of the target, half a pixel in.
    start: [f32; 2],
    right: [f32; 2],
    down: [f32; 2],
}
impl Walk {
    fn new(
        inverse: &Transform2D,
        dest: Rect,
        (ux, uy): (f32, f32),
        scale: f32,
        origin: Point,
    ) -> Self {
        let to = |x: f32, y: f32| {
            let at = Point::new(x / scale + origin.x, y / scale + origin.y);
            let q = inverse.transform_point(at);
            // Texels have their centers at a half.
            [(q.x - dest.x) * ux - 0.5, (q.y - dest.y) * uy - 0.5]
        };
        let [a, b, c, d, _, _] = inverse.0;
        Self {
            start: to(0.5, 0.5),
            right: [a / scale * ux, b / scale * uy],
            down: [c / scale * ux, d / scale * uy],
        }
    }
    /// Draws the pixels from `x0` to `x1` of line `py`, mixing four texels for each.
    fn row(&self, src: &Pixmap, row: &mut [u8], (x0, x1, py): (u32, u32, u32), opacity: f32) {
        const ONE: i32 = 128;
        let size = [src.width as f32, src.height as f32];
        let line = [0, 1].map(|i| self.start[i] + self.down[i] * py as f32);
        // Only the part of the line that is inside of the picture, and its soft edge.
        let (mut from, mut to) = (x0 as f32, x1 as f32);
        for i in 0..2 {
            let (step, first, last) = (self.right[i], -1.0 - line[i], size[i] - line[i]);
            if step.abs() < 1e-6 {
                if first > 0.0 || last < 0.0 {
                    return;
                }
                continue;
            }
            let (a, b) = (first / step, last / step);
            from = from.max(a.min(b).floor());
            to = to.min(a.max(b).ceil() + 1.0);
        }
        let (wide, high) = (src.width as i32, src.height as i32);
        let stride = src.width as usize * 4;
        for px in from as u32..(to.max(from) as u32).min(x1) {
            let [u, v] = [0, 1].map(|i| line[i] + self.right[i] * px as f32);
            let (fx, fy) = (u.floor(), v.floor());
            let (xi, yi) = (fx as i32, fy as i32);
            if xi < -1 || yi < -1 || xi >= wide || yi >= high {
                continue;
            }
            let tx = ((u - fx) * ONE as f32 + 0.5) as u32;
            let ty = ((v - fy) * ONE as f32 + 0.5) as u32;
            let (lx, ly) = (ONE as u32 - tx, ONE as u32 - ty);
            // Inside of a solid picture nothing shines through, and in one tone nothing is mixed.
            if xi >= 0 && yi >= 0 && xi + 1 < wide && yi + 1 < high {
                let at = yi as usize * stride + xi as usize * 4;
                let pair = |at: usize| src.data.get(at..at + 8);
                if let (Some(top), Some(low)) = (pair(at), pair(at + stride)) {
                    let clear = top[3] | top[7] | low[3] | low[7];
                    if clear == 0 {
                        continue;
                    }
                    if opacity >= 1.0 && top[3] & top[7] & low[3] & low[7] == 255 {
                        let at = px as usize * 4;
                        let Some(out) = row.get_mut(at..at + 4) else {
                            return;
                        };
                        if top[..4] == top[4..] && top == low {
                            out.copy_from_slice(&top[..4]);
                            continue;
                        }
                        for (i, out) in out.iter_mut().enumerate() {
                            let sum = u32::from(top[i]) * lx * ly
                                + u32::from(top[i + 4]) * tx * ly
                                + u32::from(low[i]) * lx * ty
                                + u32::from(low[i + 4]) * tx * ty;
                            *out = ((sum + (ONE * ONE / 2) as u32) / (ONE * ONE) as u32) as u8;
                        }
                        continue;
                    }
                }
            }
            let mut sum = [0_u32; 4];
            let mut add = |x: i32, y: i32, weight: u32| {
                if weight == 0 || x < 0 || y < 0 || x >= wide || y >= high {
                    return;
                }
                let at = y as usize * stride + x as usize * 4;
                let Some([r, g, b, a]) = src.data.get(at..at + 4) else {
                    return;
                };
                let part = u32::from(*a) * weight;
                sum[0] += u32::from(*r) * part;
                sum[1] += u32::from(*g) * part;
                sum[2] += u32::from(*b) * part;
                sum[3] += part;
            };
            add(xi, yi, lx * ly);
            add(xi + 1, yi, tx * ly);
            add(xi, yi + 1, lx * ty);
            add(xi + 1, yi + 1, tx * ty);
            let whole = (255 * ONE * ONE) as f32;
            let alpha = sum[3] as f32 / whole;
            if alpha <= 0.002 {
                continue;
            }
            let k = 1.0 / sum[3] as f32;
            let tone = |n: u32| (n as f32 * k + 0.5) as u8;
            let color = Color::rgb(tone(sum[0]), tone(sum[1]), tone(sum[2]));
            let at = px as usize * 4;
            blend_rgba(&mut row[at..at + 4], color, alpha * opacity);
        }
    }
}

impl Canvas<'_> {
    /// Blits `src` scaled into `dest` with `opacity`, using bilinear filtering (box-averaged
    /// supersampling when minified), clipped to the current clip.
    #[track_caller]
    pub fn draw_pixmap(&mut self, src: &Pixmap, dest: Rect, opacity: f32) {
        self.draw_pixmap_transformed(src, dest, Transform2D::IDENTITY, opacity);
    }

    /// Blits `src` into `dest`, then rotates the result clockwise by `radians` about `pivot`.
    pub fn draw_pixmap_rotated(
        &mut self,
        src: &Pixmap,
        dest: Rect,
        pivot: Point,
        radians: f32,
        opacity: f32,
    ) {
        self.draw_pixmap_transformed(
            src,
            dest,
            Transform2D::rotate_about(radians, pivot),
            opacity,
        );
    }

    /// Blits `src` into `dest` and maps the result through `transform` (logical coordinates).
    ///
    /// Sampling is inverse-mapped per destination pixel with premultiplied bilinear
    /// filtering. When the image is minified, each destination pixel averages up to 4x4
    /// taps so shrunken previews stay smooth. Pixmap edges anti-alias under rotation.
    #[track_caller]
    pub fn draw_pixmap_transformed(
        &mut self,
        src: &Pixmap,
        dest: Rect,
        transform: Transform2D,
        opacity: f32,
    ) {
        if let super::Target::Pixmap(r) = &mut self.target {
            return r.draw_pixmap_transformed(src, dest, transform, opacity);
        }
        let scale = super::fine::scale(self.scale_factor()).clamp(1., 4.);
        let Some(bounds) = blit_bounds(dest, transform, scale) else {
            return;
        };
        self.record_pixels(bounds, |c| {
            c.draw_pixmap_transformed(src, dest, transform, opacity)
        });
    }

    /// Paints `draw` into an offscreen layer covering `bounds`, then composites the layer
    /// through `transform` with `opacity`.
    ///
    /// `draw` receives a canvas in the same logical coordinates as this one, clipped to
    /// `bounds` (snapped outward to whole device pixels). Use it for entrance fades, drag
    /// previews and rotated or scaled content. The layer is composited as one unit, so
    /// overlapping children never double-blend under partial opacity.
    #[track_caller]
    pub fn draw_layer(
        &mut self,
        bounds: Rect,
        transform: Transform2D,
        opacity: f32,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) {
        if let super::Target::Pixmap(r) = &mut self.target {
            if r.track_opaque() {
                return;
            }
        }
        let Some(draw) = self.record_layer(bounds, transform, opacity, draw) else {
            return;
        };
        let scale = super::fine::scale(self.scale_factor());
        if let Some((layer, area)) = render_layer(bounds, scale, draw) {
            self.draw_pixmap_transformed(&layer, area, transform, opacity);
        }
    }

    /// Records the layer as a group when a native host draws the recording. Gives `draw` back when
    /// this canvas needs its pixels now.
    #[track_caller]
    fn record_layer<F: FnOnce(&mut Canvas<'_>)>(
        &mut self,
        bounds: Rect,
        transform: Transform2D,
        opacity: f32,
        draw: F,
    ) -> Option<F> {
        let super::Target::Record(r) = &mut self.target else {
            return Some(draw);
        };
        let needs_pixels = r.needs_pixels;
        // A portable host has no groups, but words in one must reach it as words.
        if needs_pixels.is_none() && !crate::platform::portable::draws_text() {
            return Some(draw);
        }
        if bounds.is_empty() || !opacity.is_finite() || opacity <= 0.0 {
            return None;
        }
        if !CompositePrim::takes(bounds, transform) {
            if needs_pixels.is_none() {
                return Some(draw);
            }
            self.require_pixels();
            return None;
        }
        let mut group = SceneBuilder::with_background(Color::TRANSPARENT);
        let scale = r.scale;
        draw(&mut Canvas {
            target: super::Target::Record(super::Recorder {
                scene: &mut group,
                needs_pixels,
                clip_stack: vec![bounds],
                scale,
            }),
        });
        let group = CompositePrim::new(bounds, transform, opacity, Arc::new(group.finish()));
        match group {
            Some(group) if needs_pixels.is_some() || group.has_text() => {
                r.scene.composite(group);
            }
            Some(group) => {
                let replay = |c: &mut Canvas<'_>| crate::renderer::cpu::replay_group(&group, c);
                if let Some((layer, area)) = render_layer(bounds, super::fine::scale(scale), replay)
                {
                    self.draw_pixmap_transformed(&layer, area, transform, opacity);
                }
            }
            None => {}
        }
        None
    }

    /// Paints `draw` offscreen and composites it with `opacity` (a group fade).
    #[track_caller]
    pub fn draw_with_opacity(
        &mut self,
        bounds: Rect,
        opacity: f32,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) {
        self.draw_layer(bounds, Transform2D::IDENTITY, opacity, draw);
    }

    /// Paints `draw` offscreen and composites it rotated clockwise by `radians` about
    /// `pivot` (logical coordinates), so everything drawn by the closure turns as one.
    #[track_caller]
    pub fn draw_rotated(
        &mut self,
        bounds: Rect,
        pivot: Point,
        radians: f32,
        opacity: f32,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) {
        self.draw_layer(
            bounds,
            Transform2D::rotate_about(radians, pivot),
            opacity,
            draw,
        );
    }
}

/// Renders `draw` into a new pixmap covering `bounds` at `scale_factor`. Returns the layer
/// and the pixel-snapped logical rectangle it covers, or `None` when `bounds` is empty,
/// non-finite or too large.
pub(crate) fn render_layer(
    bounds: Rect,
    scale_factor: f32,
    draw: impl FnOnce(&mut Canvas<'_>),
) -> Option<(Pixmap, Rect)> {
    let finite = [bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|v| v.is_finite());
    if bounds.is_empty() || !finite {
        return None;
    }
    let scale = scale_factor.clamp(1.0, 4.0);
    let x0 = (bounds.x * scale).floor();
    let y0 = (bounds.y * scale).floor();
    let x1 = (bounds.right() * scale).ceil();
    let y1 = (bounds.bottom() * scale).ceil();
    let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    if (w as u64) * (h as u64) > MAX_LAYER_PIXELS {
        return None;
    }
    let area = Rect::new(x0 / scale, y0 / scale, w / scale, h / scale);
    let mut layer = Pixmap::with_physical_size(w as u32, h as u32, scale);
    {
        let mut canvas = layer.canvas_at(Point::new(area.x, area.y));
        draw(&mut canvas);
    }
    Some((layer, area))
}

/// The transformed footprint, including the sampling fringe. Both scene
/// recording and raster drawing need precisely this region of the canvas.
fn blit_bounds(dest: Rect, transform: Transform2D, scale: f32) -> Option<Rect> {
    let corners = [
        Point::new(dest.x, dest.y),
        Point::new(dest.right(), dest.y),
        Point::new(dest.right(), dest.bottom()),
        Point::new(dest.x, dest.bottom()),
    ]
    .map(|p| transform.transform_point(p));
    let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
    let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
    for p in corners {
        if !p.x.is_finite() || !p.y.is_finite() {
            return None;
        }
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    // Include the half-pixel anti-aliasing fringe.
    let fringe = 1.0 / scale;
    Some(Rect::new(
        min_x - fringe,
        min_y - fringe,
        max_x - min_x + 2.0 * fringe,
        max_y - min_y + 2.0 * fringe,
    ))
}

impl super::Raster<'_> {
    /// Composites `src` texel `(px + offset)` over destination pixel `(px, py)` for the pixel
    /// rectangle `(x0, y0, x1, y1)`, skipping transparent texels.
    fn blit_aligned(
        &mut self,
        src: &Pixmap,
        (x0, y0, x1, y1): (u32, u32, u32, u32),
        (off_x, off_y): (i64, i64),
        opacity: f32,
    ) {
        let (sw, sh) = (i64::from(src.width), i64::from(src.height));
        for py in y0..y1 {
            let sy = i64::from(py) + off_y;
            if sy < 0 || sy >= sh {
                continue;
            }
            // Clamp the column range to the source so the inner loop needs no bounds tests.
            let first = (i64::from(x0)).max(-off_x);
            let last = (i64::from(x1)).min(sw - off_x);
            let mut px = first;
            while px < last {
                let si = ((sy * sw + px + off_x) as usize) * 4;
                let a = src.data[si + 3];
                if a != 0 {
                    let color = Color::rgba(src.data[si], src.data[si + 1], src.data[si + 2], 255);
                    self.blend_pixel(px as u32, py, color, f32::from(a) / 255.0 * opacity);
                }
                px += 1;
            }
        }
    }
}

impl super::Raster<'_> {
    fn draw_pixmap_transformed(
        &mut self,
        src: &Pixmap,
        dest: Rect,
        transform: Transform2D,
        opacity: f32,
    ) {
        if self.track_opaque() {
            return;
        }
        if !opacity.is_finite() || opacity <= 0.0 || dest.is_empty() {
            return;
        }
        let Some(inverse) = transform.inverted() else {
            return;
        };
        let Some(bounds) = blit_bounds(dest, transform, self.pixmap.scale_factor) else {
            return;
        };
        let Some(PixelBounds { x0, y0, x1, y1 }) = self.pixel_bounds(self.rel(bounds)) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let (ox, oy) = (self.origin.x, self.origin.y);
        let (sw, sh) = (src.width as f32, src.height as f32);
        let (ux, uy) = (sw / dest.width, sh / dest.height);
        let minify = (inverse.stretch() / scale * ux.max(uy)).max(0.0);
        let taps = if minify > 1.25 {
            (minify.ceil() as u32).clamp(1, 4)
        } else {
            1
        };
        let opacity = opacity.clamp(0.0, 1.0);
        // Pixel-aligned identity blit (layers, drag previews): copy texels directly. Sampling
        // at integer offsets is exactly the texel, so this matches the filtered path.
        let (off_x, off_y) = ((ox - dest.x) * scale, (oy - dest.y) * scale);
        let aligned = |v: f32| (v - v.round()).abs() < 1e-3;
        if transform.0 == Transform2D::IDENTITY.0
            && taps == 1
            && (ux - scale).abs() < 1e-3
            && (uy - scale).abs() < 1e-3
            && aligned(off_x)
            && aligned(off_y)
        {
            self.blit_aligned(
                src,
                (x0, y0, x1, y1),
                (off_x.round() as i64, off_y.round() as i64),
                opacity,
            );
            return;
        }
        let walk = Walk::new(&inverse, dest, (ux, uy), scale, Point::new(ox, oy));
        let weight = 1.0 / (taps * taps) as f32;
        let stride = self.pixmap.width as usize;
        let rows = (y1 - y0) as usize;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let n = if rows * (x1 - x0) as usize >= 64 * 1024 {
            cores.clamp(1, 8).min(rows)
        } else {
            1
        };
        let per = rows.div_ceil(n);
        let region = &mut self.pixmap.data[y0 as usize * stride * 4..y1 as usize * stride * 4];
        std::thread::scope(|scope| {
            for (band, chunk) in region.chunks_mut(per * stride * 4).enumerate() {
                let mut work = move || {
                    for (dy, row) in chunk.chunks_exact_mut(stride * 4).enumerate() {
                        let py = y0 + (band * per + dy) as u32;
                        if taps == 1 {
                            walk.row(src, row, (x0, x1, py), opacity);
                            continue;
                        }
                        for px in x0..x1 {
                            let mut acc = [0.0_f32; 4];
                            for j in 0..taps {
                                for i in 0..taps {
                                    let sx = px as f32 + (i as f32 + 0.5) / taps as f32;
                                    let sy = py as f32 + (j as f32 + 0.5) / taps as f32;
                                    let q = inverse.transform_point(Point::new(
                                        sx / scale + ox,
                                        sy / scale + oy,
                                    ));
                                    let t = sample(src, (q.x - dest.x) * ux, (q.y - dest.y) * uy);
                                    for (a, t) in acc.iter_mut().zip(t) {
                                        *a += t * weight;
                                    }
                                }
                            }
                            let alpha = acc[3] / 255.0;
                            if alpha <= 0.002 {
                                continue;
                            }
                            let k = 255.0 / acc[3];
                            let color = Color::rgba(
                                (acc[0] * k).round().clamp(0.0, 255.0) as u8,
                                (acc[1] * k).round().clamp(0.0, 255.0) as u8,
                                (acc[2] * k).round().clamp(0.0, 255.0) as u8,
                                255,
                            );
                            let at = px as usize * 4;
                            blend_rgba(&mut row[at..at + 4], color, alpha * opacity);
                        }
                    }
                };
                if n == 1 {
                    work();
                } else {
                    scope.spawn(work);
                }
            }
        });
    }
}
