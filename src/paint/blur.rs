//! Backdrop blur: a separable three-pass box blur that approximates a Gaussian.
//!
//! Each pass slides a running sum along every row and column, so the cost per pixel is
//! constant and independent of the blur radius. The cost never depends on the theme's
//! reduced-motion setting: reduced motion only affects *animation* of a blur radius,
//! never how a given radius is computed. Edges replicate (no darkening at the region
//! border) and color is blurred premultiplied (transparent pixels never bleed color).

use super::damage::Hash64;
use super::{Canvas, PixelBounds, Pixmap, sd_rounded_box, select_corner_radius};
use crate::geometry::{CornerRadii, Rect};

/// Radius, in logical pixels, past which extra blur is invisible and only costs memory.
const MAX_RADIUS: f32 = 256.0;

/// Box widths whose three successive passes approximate a Gaussian of deviation `sigma`.
fn box_radii(sigma: f32) -> [usize; 3] {
    // Ideal averaging-box width for n = 3 passes.
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut lower = ideal.floor() as i64;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let upper = lower + 2;
    let l = lower as f32;
    let m = ((12.0 * sigma * sigma - 3.0 * l * l - 12.0 * l - 9.0) / (-4.0 * l - 4.0)).round();
    let mut out = [0usize; 3];
    for (i, slot) in out.iter_mut().enumerate() {
        let width = if (i as f32) < m { lower } else { upper };
        *slot = ((width - 1) / 2) as usize;
    }
    out
}

/// The weights of the three box passes for `sigma` as one pass, from the centre outwards.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn kernel(sigma: f32) -> Vec<f32> {
    let mut row = vec![1.0_f32];
    for r in box_radii(sigma) {
        let width = 2 * r + 1;
        let mut wider = vec![0.0; row.len() + 2 * r];
        for (at, weight) in row.iter().enumerate() {
            for slot in &mut wider[at..at + width] {
                *slot += weight / width as f32;
            }
        }
        row = wider;
    }
    row.split_off(row.len() / 2)
}

/// Averages a running sum: `round(sum / window)` using a reciprocal so the loop vectorizes.
#[inline(always)]
fn average(sum: u32, inv: f32) -> u16 {
    (sum as f32 * inv + 0.5) as u16
}

/// Replicate-edge horizontal box pass over `h` rows of `w` pixels (4 channels each).
fn box_pass_rows(buf: &mut [u16], w: usize, r: usize, scratch: &mut Vec<u16>) {
    if r == 0 || w < 2 {
        return;
    }
    let inv = 1.0 / (2 * r + 1) as f32;
    scratch.resize(w * 4, 0);
    let last = w - 1;
    for row in buf.chunks_exact_mut(w * 4) {
        scratch.copy_from_slice(row);
        let px = |i: usize| -> [u32; 4] {
            let at = i * 4;
            [
                u32::from(scratch[at]),
                u32::from(scratch[at + 1]),
                u32::from(scratch[at + 2]),
                u32::from(scratch[at + 3]),
            ]
        };
        let mut sum = [0u32; 4];
        for k in 0..=2 * r {
            let p = px(k.saturating_sub(r).min(last));
            for c in 0..4 {
                sum[c] += p[c];
            }
        }
        for i in 0..w {
            let at = i * 4;
            for c in 0..4 {
                row[at + c] = average(sum[c], inv);
            }
            let add = px((i + r + 1).min(last));
            let sub = px(i.saturating_sub(r));
            for c in 0..4 {
                sum[c] = sum[c] + add[c] - sub[c];
            }
        }
    }
}

/// Replicate-edge vertical box pass. Whole rows are processed together so memory access
/// stays sequential and the inner loops vectorize.
fn box_pass_columns(buf: &mut [u16], w: usize, h: usize, r: usize, scratch: &mut Vec<u16>) {
    if r == 0 || h < 2 {
        return;
    }
    let inv = 1.0 / (2 * r + 1) as f32;
    let stride = w * 4;
    scratch.clear();
    scratch.extend_from_slice(buf);
    let row = |y: usize| &scratch[y * stride..(y + 1) * stride];
    let last = h - 1;
    let mut sums = vec![0u32; stride];
    for k in 0..=2 * r {
        for (s, v) in sums.iter_mut().zip(row(k.saturating_sub(r).min(last))) {
            *s += u32::from(*v);
        }
    }
    for y in 0..h {
        let out = &mut buf[y * stride..(y + 1) * stride];
        for (o, s) in out.iter_mut().zip(&sums) {
            *o = average(*s, inv);
        }
        let add = row((y + r + 1).min(last));
        let sub = row(y.saturating_sub(r));
        for ((s, a), d) in sums.iter_mut().zip(add).zip(sub) {
            *s = *s + u32::from(*a) - u32::from(*d);
        }
    }
}

/// Downsampling factor for a blur of deviation `sigma_px`: wide blurs are smooth enough that
/// blurring a reduced copy and interpolating back is visually identical and far cheaper.
fn reduction(sigma_px: f32) -> usize {
    if sigma_px >= 16.0 {
        4
    } else if sigma_px >= 6.0 {
        2
    } else {
        1
    }
}

/// Number of worker bands for `rows` rows of `row_pixels` pixels each. Small jobs stay on the
/// calling thread because spawning costs more than it saves.
fn bands(rows: usize, row_pixels: usize) -> usize {
    if rows * row_pixels < 64 * 1024 {
        return 1;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.clamp(1, 8).min(rows)
}

/// Premultiplied 16-bit (`value * 257`) average of the `f x f` blocks of region `b`, read
/// straight from the pixmap so no full-size working copy is needed. Partial edge blocks
/// average the pixels they contain.
fn shrink_region(pixmap: &Pixmap, b: &PixelBounds, f: usize) -> (Vec<u16>, usize, usize) {
    let w = (b.x1 - b.x0) as usize;
    let h = (b.y1 - b.y0) as usize;
    let (w2, h2) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = vec![0u16; w2 * h2 * 4];
    let n = bands(h2, w * f);
    let per = h2.div_ceil(n);
    std::thread::scope(|scope| {
        for (band, chunk) in out.chunks_mut(per * w2 * 4).enumerate() {
            let mut work = move || shrink_rows(pixmap, b, f, band * per, chunk);
            if n == 1 {
                work();
            } else {
                scope.spawn(work);
            }
        }
    });
    (out, w2, h2)
}

/// Fills `out` with block averages for reduced rows starting at `first`.
fn shrink_rows(pixmap: &Pixmap, b: &PixelBounds, f: usize, first: usize, out: &mut [u16]) {
    let w = (b.x1 - b.x0) as usize;
    let h = (b.y1 - b.y0) as usize;
    let stride = pixmap.width as usize;
    let w2 = w.div_ceil(f);
    let mut acc = vec![0u32; w2 * 4];
    for (dy, out_row) in out.chunks_exact_mut(w2 * 4).enumerate() {
        let y2 = first + dy;
        acc.fill(0);
        let rows = (y2 * f)..((y2 + 1) * f).min(h);
        let count_y = rows.len() as u32;
        for y in rows {
            let start = ((b.y0 as usize + y) * stride + b.x0 as usize) * 4;
            let row = &pixmap.data[start..start + w * 4];
            for (x2, a) in acc.chunks_exact_mut(4).enumerate() {
                for px in row[x2 * f * 4..((x2 + 1) * f).min(w) * 4].chunks_exact(4) {
                    let alpha = u32::from(px[3]);
                    for c in 0..3 {
                        a[c] += (u32::from(px[c]) * alpha + 127) / 255;
                    }
                    a[3] += alpha;
                }
            }
        }
        for (x2, (a, o)) in acc
            .chunks_exact(4)
            .zip(out_row.chunks_exact_mut(4))
            .enumerate()
        {
            let count = count_y * (((x2 + 1) * f).min(w) - x2 * f) as u32;
            for c in 0..4 {
                o[c] = ((a[c] * 257 + count / 2) / count) as u16;
            }
        }
    }
}

/// Bilinearly upsamples `small` straight into region `b` of `pixmap` (un-premultiplying on the
/// way out). Coordinates clamp so the edge replicates.
fn grow_into(pixmap: &mut Pixmap, b: &PixelBounds, small: &[u16], w2: usize, h2: usize, f: usize) {
    let w = (b.x1 - b.x0) as usize;
    let h = (b.y1 - b.y0) as usize;
    let stride = pixmap.width as usize;
    let axis = |n: usize, n2: usize| -> Vec<(usize, usize, f32)> {
        (0..n)
            .map(|i| {
                let u = ((i as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (n2 - 1) as f32);
                let i0 = u.floor() as usize;
                (i0, (i0 + 1).min(n2 - 1), u - i0 as f32)
            })
            .collect()
    };
    let (xs, ys) = (axis(w, w2), axis(h, h2));
    let opaque = small.chunks_exact(4).all(|p| p[3] == u16::MAX);
    let region = &mut pixmap.data[b.y0 as usize * stride * 4..b.y1 as usize * stride * 4];
    let n = bands(h, w);
    let per = h.div_ceil(n);
    std::thread::scope(|scope| {
        for (band, chunk) in region.chunks_mut(per * stride * 4).enumerate() {
            let (xs, ys) = (&xs, &ys);
            let mut work = move || {
                let mut row = vec![0f32; w2 * 4];
                for (dy, dst_row) in chunk.chunks_exact_mut(stride * 4).enumerate() {
                    let (y0, y1, ty) = ys[band * per + dy];
                    let (lo, hi) = (
                        &small[y0 * w2 * 4..(y0 + 1) * w2 * 4],
                        &small[y1 * w2 * 4..(y1 + 1) * w2 * 4],
                    );
                    for ((r, a), b) in row.iter_mut().zip(lo).zip(hi) {
                        *r = f32::from(*a) + (f32::from(*b) - f32::from(*a)) * ty;
                    }
                    let start = b.x0 as usize * 4;
                    let dst = &mut dst_row[start..start + w * 4];
                    for (px, &(x0, x1, tx)) in dst.chunks_exact_mut(4).zip(xs) {
                        let mut v = [0f32; 4];
                        for (c, slot) in v.iter_mut().enumerate() {
                            let (p, q) = (row[x0 * 4 + c], row[x1 * 4 + c]);
                            *slot = p + (q - p) * tx;
                        }
                        if opaque {
                            px[3] = 255;
                            for c in 0..3 {
                                px[c] = (v[c] * (1.0 / 257.0) + 0.5).min(255.0) as u8;
                            }
                            continue;
                        }
                        let a16 = v[3];
                        px[3] = ((a16 + 128.0) / 257.0).min(255.0) as u8;
                        if a16 > 0.5 {
                            let k = 255.0 / a16;
                            for c in 0..3 {
                                px[c] = (v[c] * k + 0.5).min(255.0) as u8;
                            }
                        } else {
                            px[..3].fill(0);
                        }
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

/// Blurs the physical-pixel region `b` of `pixmap` with deviation `sigma_px`.
fn blur_pixels(pixmap: &mut Pixmap, b: &PixelBounds, sigma_px: f32) {
    if b.x1 <= b.x0 || b.y1 <= b.y0 || sigma_px < 0.3 {
        return;
    }
    let w = (b.x1 - b.x0) as usize;
    let h = (b.y1 - b.y0) as usize;
    let f = reduction(sigma_px).min(w.max(1)).min(h.max(1));
    let mut scratch = Vec::new();
    if f > 1 {
        let (mut small, w2, h2) = shrink_region(pixmap, b, f);
        let sigma = sigma_px / f as f32;
        for r in box_radii(sigma) {
            box_pass_rows(&mut small, w2, r, &mut scratch);
            box_pass_columns(&mut small, w2, h2, r, &mut scratch);
        }
        grow_into(pixmap, b, &small, w2, h2, f);
        return;
    }
    let stride = pixmap.width as usize;
    // Premultiplied 16-bit working copy (value * 257).
    let mut buf = vec![0u16; w * h * 4];
    for y in 0..h {
        let src = (b.y0 as usize + y) * stride + b.x0 as usize;
        let src = &pixmap.data[src * 4..(src + w) * 4];
        for (px, o) in src
            .chunks_exact(4)
            .zip(buf[y * w * 4..].chunks_exact_mut(4))
        {
            let a = u32::from(px[3]);
            for c in 0..3 {
                let premult = (u32::from(px[c]) * a + 127) / 255;
                o[c] = (premult * 257) as u16;
            }
            o[3] = (a * 257) as u16;
        }
    }
    for r in box_radii(sigma_px) {
        box_pass_rows(&mut buf, w, r, &mut scratch);
        box_pass_columns(&mut buf, w, h, r, &mut scratch);
    }
    for y in 0..h {
        let dst = (b.y0 as usize + y) * stride + b.x0 as usize;
        let dst = &mut pixmap.data[dst * 4..(dst + w) * 4];
        for (o, px) in buf[y * w * 4..(y + 1) * w * 4]
            .chunks_exact(4)
            .zip(dst.chunks_exact_mut(4))
        {
            let a16 = u32::from(o[3]);
            px[3] = ((a16 + 128) / 257).min(255) as u8;
            if a16 == 65535 {
                for c in 0..3 {
                    px[c] = ((u32::from(o[c]) + 128) / 257).min(255) as u8;
                }
            } else {
                for c in 0..3 {
                    let v = u32::from(o[c]);
                    px[c] = ((v * 255 + a16 / 2).checked_div(a16).unwrap_or(0)).min(255) as u8;
                }
            }
        }
    }
}

impl Pixmap {
    /// Gaussian-approximating blur of the whole pixmap. `radius` is in logical pixels and
    /// roughly equals the visible blur extent (deviation = `radius / 2`).
    pub fn blur(&mut self, radius: f32) {
        let full = Rect::new(
            0.0,
            0.0,
            self.width as f32 / self.scale_factor,
            self.height as f32 / self.scale_factor,
        );
        self.blur_region(full, radius);
    }

    /// Blurs only `region` (logical coordinates, pixmap origin at zero). Pixels outside
    /// the region are neither read nor written, and the region edge replicates.
    pub fn blur_region(&mut self, region: Rect, radius: f32) {
        if !radius.is_finite() || radius <= 0.0 || region.is_empty() {
            return;
        }
        let s = self.scale_factor;
        let b = PixelBounds {
            x0: (region.x * s).floor().max(0.0) as u32,
            y0: (region.y * s).floor().max(0.0) as u32,
            x1: ((region.right() * s).ceil().max(0.0) as u32).min(self.width),
            y1: ((region.bottom() * s).ceil().max(0.0) as u32).min(self.height),
        };
        blur_pixels(self, &b, radius.min(MAX_RADIUS) * s * 0.5);
    }
}

impl Canvas<'_> {
    /// Blurs what is already drawn beneath `rect`, shaped by `radii` and limited to the
    /// current clip. `radius` is the logical blur extent. Pixels at the region edge
    /// replicate, so a frosted panel never darkens or lightens at its border.
    ///
    /// Cost is linear in the area and independent of `radius`; call it every frame for
    /// scrims and frosted surfaces. Draw the surface tint afterwards (or use
    /// [`Canvas::draw_frosted`]).
    #[track_caller]
    pub fn blur_backdrop(&mut self, rect: Rect, radii: CornerRadii, radius: f32) {
        if let super::Target::Pixmap(r) = &mut self.target {
            r.blur_backdrop(rect, radii, radius);
            return;
        }
        if let super::Target::Record(r) = &mut self.target {
            if r.needs_pixels.is_some_and(|flag| flag.blurs) {
                let radius = radius.min(MAX_RADIUS);
                if radius > 0.0 && !rect.is_empty() {
                    r.scene.blur_backdrop(rect, radii, radius);
                }
                return;
            }
        }
        self.require_pixels();
        // Scene recording has no readable destination. The frosted tint is still recorded.
    }

    /// Frosted-glass surface: blurs the backdrop under `rect` by `blur_radius` and then
    /// fills the same rounded shape with `tint` (use a translucent surface or scrim color).
    pub fn draw_frosted(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        blur_radius: f32,
        tint: crate::color::Color,
    ) {
        self.blur_backdrop(rect, radii, blur_radius);
        self.fill_rounded_rect(rect, radii, tint);
    }
}

/// The blurred pixels of one [`Canvas::blur_backdrop`] call, before its shape and clip apply.
struct Blurred {
    key: u64,
    /// RGBA rows of the region the call covers.
    pixels: Vec<u8>,
}

/// Blur results kept between frames by [`FramePainter`](super::FramePainter).
///
/// A blur reads the pixels drawn before it, which a partial repaint no longer has: the frame on
/// screen already shows whatever was drawn on top. The recording pass therefore keys each blur by
/// the hash of everything beneath it, and a repaint takes the kept result while that key holds.
/// Typing in a dialog over a blurred window costs the field, not the window.
#[derive(Default)]
pub(crate) struct BlurCache {
    kept: Vec<Blurred>,
    /// Keys of this frame's blurs in call order, and the next call's place in them.
    keys: Vec<u64>,
    next: usize,
}

impl BlurCache {
    /// Starts a frame that makes the blurs `keys`, dropping results it does not use. Returns
    /// whether every blur has one, so that a partial repaint is possible.
    pub(crate) fn begin(&mut self, keys: Vec<u64>) -> bool {
        self.kept.retain(|b| keys.contains(&b.key));
        self.keys = keys;
        self.keys
            .iter()
            .all(|key| self.kept.iter().any(|b| b.key == *key))
    }

    /// Starts one replay of the frame's drawing calls.
    pub(crate) fn rewind(&mut self) {
        self.next = 0;
    }

    /// Drops every result.
    pub(crate) fn clear(&mut self) {
        self.kept.clear();
        self.keys.clear();
    }

    fn next_key(&mut self) -> Option<u64> {
        let key = self.keys.get(self.next).copied();
        self.next += 1;
        key
    }
}

impl super::Raster<'_> {
    #[track_caller]
    fn blur_backdrop(&mut self, rect: Rect, radii: CornerRadii, radius: f32) {
        if !radius.is_finite() || radius <= 0.0 || rect.is_empty() {
            return;
        }
        if self.skip {
            return;
        }
        let rect = self.rel(rect);
        let clip = self.local_clip();
        if let Some(tracker) = self.tracker.as_deref_mut() {
            if tracker.in_backdrop {
                tracker.mark_opaque(std::panic::Location::caller());
                return;
            }
            let mut op = Hash64::new(16);
            op.rect(rect)
                .rect(clip)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left)
                .f32(radius);
            tracker.blur(rect, op);
            return;
        }
        let key = self.blurs.as_deref_mut().and_then(BlurCache::next_key);
        let scale = self.pixmap.scale_factor;
        let full = Rect::new(
            0.0,
            0.0,
            self.pixmap.width as f32 / scale,
            self.pixmap.height as f32 / scale,
        );
        let Some(area) = rect.intersection(&full) else {
            return;
        };
        let Some(region) = self.pixel_bounds_unclipped(area) else {
            return;
        };
        let kept = key.and_then(|key| {
            let cache = self.blurs.as_deref_mut()?;
            let at = cache.kept.iter().position(|b| b.key == key)?;
            Some(cache.kept.swap_remove(at).pixels)
        });
        let blurred = kept.unwrap_or_else(|| {
            let mut pixels = self.copy_region(&region);
            blur_pixels(self.pixmap, &region, radius.min(MAX_RADIUS) * scale * 0.5);
            // Trade places: the pixmap gets its own pixels back and the blur moves out.
            self.swap_region(&region, &mut pixels);
            pixels
        });
        self.composite_blur(&blurred, &region, rect, radii);
        if let (Some(cache), Some(key)) = (self.blurs.as_deref_mut(), key) {
            cache.kept.push(Blurred {
                key,
                pixels: blurred,
            });
        }
    }

    /// The bytes of physical row `y` of `region`.
    fn region_row(&self, region: &PixelBounds, y: u32) -> std::ops::Range<usize> {
        let start = (y as usize * self.pixmap.width as usize + region.x0 as usize) * 4;
        start..start + (region.x1 - region.x0) as usize * 4
    }

    fn copy_region(&self, region: &PixelBounds) -> Vec<u8> {
        let row = (region.x1 - region.x0) as usize * 4;
        let mut out = Vec::with_capacity(row * (region.y1 - region.y0) as usize);
        for y in region.y0..region.y1 {
            out.extend_from_slice(&self.pixmap.data[self.region_row(region, y)]);
        }
        out
    }

    fn swap_region(&mut self, region: &PixelBounds, pixels: &mut [u8]) {
        let row = (region.x1 - region.x0) as usize * 4;
        for (y, pixels) in (region.y0..region.y1).zip(pixels.chunks_exact_mut(row)) {
            let range = self.region_row(region, y);
            self.pixmap.data[range].swap_with_slice(pixels);
        }
    }

    /// Draws `blurred` (the pixels of `region`) into the rounded shape `rect`, within the clip.
    fn composite_blur(
        &mut self,
        blurred: &[u8],
        region: &PixelBounds,
        rect: Rect,
        radii: CornerRadii,
    ) {
        let Some(clip) = self.pixel_bounds(self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let (x0, x1) = (region.x0.max(clip.x0), region.x1.min(clip.x1));
        let (y0, y1) = (region.y0.max(clip.y0), region.y1.min(clip.y1));
        if x0 >= x1 {
            return;
        }
        let cx = (rect.x + rect.width * 0.5) * scale;
        let cy = (rect.y + rect.height * 0.5) * scale;
        let hx = rect.width * 0.5 * scale;
        let hy = rect.height * 0.5 * scale;
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);
        let corner_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        let stride = self.pixmap.width as usize;
        let width = (region.x1 - region.x0) as usize;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let from =
                |px: u32| ((py - region.y0) as usize * width + (px - region.x0) as usize) * 4;
            let to = |px: u32| (py as usize * stride + px as usize) * 4;
            // Rows clear of the rounded corners are fully covered between the side edges:
            // copy that span without the distance field.
            let mut solid = x1..x1;
            if dy.abs() + corner_max + 1.0 <= hy {
                let first = ((cx - hx + 0.5).ceil().max(0.0) as u32).clamp(x0, x1);
                let end = ((cx + hx - 0.5).floor().max(0.0) as u32).clamp(first, x1);
                self.pixmap.data[to(first)..to(end)]
                    .copy_from_slice(&blurred[from(first)..from(end)]);
                solid = first..end;
            }
            for px in (x0..solid.start).chain(solid.end..x1) {
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let cov = (0.5 - sd_rounded_box(dx, dy, hx, hy, r)).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let (i, o) = (to(px), from(px));
                for c in 0..4 {
                    let before = f32::from(self.pixmap.data[i + c]);
                    let after = f32::from(blurred[o + c]);
                    self.pixmap.data[i + c] = if cov >= 0.999 {
                        blurred[o + c]
                    } else {
                        (before + (after - before) * cov).round().clamp(0.0, 255.0) as u8
                    };
                }
            }
        }
    }
}
