//! Dashed rounded-rectangle outlines.

use super::{Canvas, PixelBounds, sd_segment};
use crate::color::Color;
use crate::geometry::{CornerRadii, Rect};
use std::f32::consts::FRAC_PI_2;

/// Closed polyline of a rounded rectangle's center line, clockwise from the right end of
/// the top edge, with cumulative arc lengths.
struct Outline {
    points: Vec<(f32, f32)>,
    lengths: Vec<f32>,
}

impl Outline {
    fn new(rect: Rect, radii: [f32; 4]) -> Self {
        let [tl, tr, br, bl] = radii;
        let mut points: Vec<(f32, f32)> = Vec::new();
        let mut arc = |cx: f32, cy: f32, r: f32, start: f32| {
            if r <= 0.0 {
                points.push((cx, cy));
                return;
            }
            let steps = ((FRAC_PI_2 * r / 0.5).ceil() as usize).clamp(3, 48);
            for i in 0..=steps {
                let a = start + FRAC_PI_2 * i as f32 / steps as f32;
                points.push((cx + r * a.cos(), cy + r * a.sin()));
            }
        };
        let (l, t, rt, b) = (rect.x, rect.y, rect.right(), rect.bottom());
        // Each arc begins where the previous straight edge ends.
        arc(rt - tr, t + tr, tr, -FRAC_PI_2);
        arc(rt - br, b - br, br, 0.0);
        arc(l + bl, b - bl, bl, FRAC_PI_2);
        arc(l + tl, t + tl, tl, 2.0 * FRAC_PI_2);
        // Close the loop back to the start of the top edge.
        let first = points[0];
        points.push(first);
        let mut lengths = Vec::with_capacity(points.len());
        let mut total = 0.0;
        lengths.push(0.0);
        for pair in points.windows(2) {
            total += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
            lengths.push(total);
        }
        Self { points, lengths }
    }

    fn perimeter(&self) -> f32 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    fn at(&self, s: f32) -> (f32, f32) {
        let s = s.clamp(0.0, self.perimeter());
        let i = self
            .lengths
            .partition_point(|&l| l <= s)
            .clamp(1, self.points.len() - 1);
        let span = (self.lengths[i] - self.lengths[i - 1]).max(1e-6);
        let t = (s - self.lengths[i - 1]) / span;
        let (a, b) = (self.points[i - 1], self.points[i]);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }

    /// Polyline for the arc-length interval `[s0, s1]`.
    fn slice(&self, s0: f32, s1: f32) -> Vec<(f32, f32)> {
        let mut out = vec![self.at(s0)];
        for (p, &l) in self.points.iter().zip(&self.lengths) {
            if l > s0 && l < s1 {
                out.push(*p);
            }
        }
        out.push(self.at(s1));
        out
    }
}

impl Canvas<'_> {
    /// Strokes a dashed rounded-rectangle outline, aligned inside `rect` like
    /// [`Canvas::stroke_rounded_rect`].
    ///
    /// `dash` and `gap` are the visible dash length (including its rounded caps) and the
    /// space between dashes, in logical pixels. The pattern is nudged so a whole number of
    /// dashes fits the perimeter and the outline closes without a short or doubled dash.
    /// `gap <= 0` strokes a solid outline.
    #[track_caller]
    pub fn stroke_dashed_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        color: Color,
        dash: f32,
        gap: f32,
    ) {
        if let super::Target::Pixmap(r) = &mut self.target {
            return r.stroke_dashed_rounded_rect(rect, radii, width, color, dash, gap);
        }
        self.record_pixels(rect.inflate(width + 1.), |c| {
            c.stroke_dashed_rounded_rect(rect, radii, width, color, dash, gap)
        });
    }

    /// Strokes a dashed border around `rect` using a single, theme-agnostic pattern of
    /// `width` thick dashes; a convenience over [`Canvas::stroke_dashed_rounded_rect`]
    /// for drop targets (dash `4 * width`, gap `2 * width`).
    pub fn stroke_dashed_outline(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        color: Color,
    ) {
        self.stroke_dashed_rounded_rect(rect, radii, width, color, width * 4.0, width * 2.0);
    }
}

impl super::Raster<'_> {
    fn stroke_dashed_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        color: Color,
        dash: f32,
        gap: f32,
    ) {
        if color.a == 0 || width <= 0.0 || rect.is_empty() || !dash.is_finite() || dash <= 0.0 {
            return;
        }
        if self.hooked() {
            let rect = self.rel(rect);
            let mut h = super::Hash64::new(11);
            h.rect(rect)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left)
                .f32(width)
                .color(color)
                .f32(dash)
                .f32(gap);
            self.track_bounds(rect.inflate(width + 1.0), h);
            return;
        }
        if gap <= 0.0 {
            self.stroke_rounded_rect(rect, radii, width, color);
            return;
        }
        let rect = self.rel(rect);
        let scale = self.pixmap.scale_factor;
        let w = width.max(1.0 / scale);
        let center = rect.inflate(-w * 0.5);
        if center.is_empty() {
            return;
        }
        let cap = center.width.min(center.height) * 0.5;
        let r = |v: f32| (v - w * 0.5).clamp(0.0, cap);
        let outline = Outline::new(
            center,
            [
                r(radii.top_left),
                r(radii.top_right),
                r(radii.bottom_right),
                r(radii.bottom_left),
            ],
        );
        let perimeter = outline.perimeter();
        if perimeter <= 0.0 {
            return;
        }
        let count = ((perimeter / (dash + gap)).round() as usize).max(1);
        let period = perimeter / count as f32;
        let dash = (dash / (dash + gap) * period).min(period);
        let half = w * 0.5;
        let clip = self.local_clip();
        let pad = half + 1.5 / scale;
        for k in 0..count {
            let mid = period * k as f32 + (period - dash) * 0.5 + dash * 0.5;
            // Caps extend half a width past the segment ends; keep the visible length `dash`.
            let reach = (dash * 0.5 - half).max(0.0);
            let path = outline.slice(mid - reach, mid + reach);
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for &(x, y) in &path {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
            let bounds = Rect::new(x0 - pad, y0 - pad, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad);
            let Some(vis) = bounds.intersection(&clip) else {
                continue;
            };
            let Some(PixelBounds { x0, y0, x1, y1 }) = self.pixel_bounds(vis) else {
                continue;
            };
            let radius_px = half * scale;
            for py in y0..y1 {
                let y = py as f32 + 0.5;
                for px in x0..x1 {
                    let x = px as f32 + 0.5;
                    let mut dist = f32::MAX;
                    for pair in path.windows(2) {
                        dist = dist.min(sd_segment(
                            x,
                            y,
                            pair[0].0 * scale,
                            pair[0].1 * scale,
                            pair[1].0 * scale,
                            pair[1].1 * scale,
                        ));
                    }
                    let cov = (0.5 - (dist - radius_px)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend_pixel(px, py, color, cov);
                    }
                }
            }
        }
    }
}
