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

/// One replicate-edge box pass over `lines` lines of `n` pixels (4 channels each).
/// `line_step` and `pixel_step` are element strides into `buf`.
fn box_pass(
    buf: &mut [u16],
    lines: usize,
    n: usize,
    line_step: usize,
    pixel_step: usize,
    r: usize,
) {
    if r == 0 || n < 2 {
        return;
    }
    let window = (2 * r + 1) as u32;
    let mut src = vec![0u16; n * 4];
    for line in 0..lines {
        let base = line * line_step;
        for i in 0..n {
            let at = base + i * pixel_step;
            src[i * 4..i * 4 + 4].copy_from_slice(&buf[at..at + 4]);
        }
        for c in 0..4 {
            let get =
                |i: isize| -> u32 { u32::from(src[(i.clamp(0, n as isize - 1) as usize) * 4 + c]) };
            let mut sum: u32 = (-(r as isize)..=r as isize).map(get).sum();
            for i in 0..n {
                buf[base + i * pixel_step + c] = ((sum + window / 2) / window) as u16;
                sum = sum + get(i as isize + r as isize + 1) - get(i as isize - r as isize);
            }
        }
    }
}

/// Blurs the physical-pixel region `b` of `pixmap` with deviation `sigma_px`.
fn blur_pixels(pixmap: &mut Pixmap, b: &PixelBounds, sigma_px: f32) {
    if b.x1 <= b.x0 || b.y1 <= b.y0 || sigma_px < 0.3 {
        return;
    }
    let w = (b.x1 - b.x0) as usize;
    let h = (b.y1 - b.y0) as usize;
    let stride = pixmap.width as usize;
    // Premultiplied 16-bit working copy (value * 257).
    let mut buf = vec![0u16; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = ((b.y0 as usize + y) * stride + b.x0 as usize + x) * 4;
            let a = u32::from(pixmap.data[i + 3]);
            let o = (y * w + x) * 4;
            for c in 0..3 {
                let premult = (u32::from(pixmap.data[i + c]) * a + 127) / 255;
                buf[o + c] = (premult * 257) as u16;
            }
            buf[o + 3] = (a * 257) as u16;
        }
    }
    for r in box_radii(sigma_px) {
        box_pass(&mut buf, h, w, w * 4, 4, r);
        box_pass(&mut buf, w, h, 4, w * 4, r);
    }
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let a16 = u32::from(buf[o + 3]);
            let i = ((b.y0 as usize + y) * stride + b.x0 as usize + x) * 4;
            let a8 = (a16 + 128) / 257;
            pixmap.data[i + 3] = a8.min(255) as u8;
            for c in 0..3 {
                let v = u32::from(buf[o + c]);
                pixmap.data[i + c] =
                    ((v * 255 + a16 / 2).checked_div(a16).unwrap_or(0)).min(255) as u8;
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
    pub fn blur_backdrop(&mut self, rect: Rect, radii: CornerRadii, radius: f32) {
        if !radius.is_finite() || radius <= 0.0 || rect.is_empty() {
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
        for y in 0..h {
            let py = region.y0 + y as u32;
            let dy = (py as f32 + 0.5) - cy;
            for x in 0..w {
                let px = region.x0 + x as u32;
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
                let o = (y * w + x) * 4;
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
