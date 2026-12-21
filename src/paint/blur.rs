//! Backdrop blur: a separable three-pass box blur that approximates a Gaussian.
//!
//! Each pass slides a running sum along every row and column, so the cost per pixel is
//! constant and independent of the blur radius. The cost never depends on the theme's
//! reduced-motion setting: reduced motion only affects *animation* of a blur radius,
//! never how a given radius is computed. Edges replicate (no darkening at the region
//! border) and color is blurred premultiplied (transparent pixels never bleed color).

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

impl super::Raster<'_> {
    fn blur_backdrop(&mut self, rect: Rect, radii: CornerRadii, radius: f32) {
        if !radius.is_finite() || radius <= 0.0 || rect.is_empty() {
            return;
        }
        if self.track_opaque() {
            return;
        }
        let rect = self.rel(rect);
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
        let clip = self.pixel_bounds(self.local_clip());
        let Some(clip) = clip else {
            return;
        };
        let w = (region.x1 - region.x0) as usize;
        let h = (region.y1 - region.y0) as usize;
        let stride = self.pixmap.width as usize;
        let mut original = Vec::with_capacity(w * h * 4);
        for y in region.y0..region.y1 {
            let row = (y as usize * stride + region.x0 as usize) * 4;
            original.extend_from_slice(&self.pixmap.data[row..row + w * 4]);
        }
        blur_pixels(self.pixmap, &region, radius.min(MAX_RADIUS) * scale * 0.5);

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
        for y in 0..h {
            let py = region.y0 + y as u32;
            let dy = (py as f32 + 0.5) - cy;
            // Rows clear of the rounded corners are fully covered between the side edges:
            // skip the distance field for that solid span.
            let solid =
                (dy.abs() + corner_max + 1.0 <= hy && py >= clip.y0 && py < clip.y1).then(|| {
                    let lo = (cx - hx + 1.0).max(clip.x0 as f32);
                    let hi = (cx + hx - 1.0).min(clip.x1 as f32);
                    // Pixel centres at px + 0.5 must lie within [lo, hi].
                    let first = (lo - 0.5).ceil().max(region.x0 as f32) as u32;
                    let last = (hi - 0.5).floor().min(region.x1 as f32 - 1.0);
                    (first, last)
                });
            let mut x = 0;
            while x < w {
                let px = region.x0 + x as u32;
                if let Some((first, last)) = solid {
                    if px >= first && last >= 0.0 && px as f32 <= last {
                        x = (last as u32 + 1 - region.x0) as usize;
                        continue;
                    }
                }
                let col = x;
                x += 1;
                let inside_clip = px >= clip.x0 && px < clip.x1 && py >= clip.y0 && py < clip.y1;
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let cov = if inside_clip {
                    (0.5 - sd_rounded_box(dx, dy, hx, hy, r)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if cov >= 0.999 {
                    continue;
                }
                let i = (py as usize * stride + px as usize) * 4;
                let o = (y * w + col) * 4;
                for c in 0..4 {
                    let blurred = f32::from(self.pixmap.data[i + c]);
                    let before = f32::from(original[o + c]);
                    self.pixmap.data[i + c] = (before + (blurred - before) * cov)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}
