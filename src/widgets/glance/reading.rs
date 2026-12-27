//! What the cards about the body share: the large number with its unit, and the words over a point
//! of a picture.
use super::{GlanceSize, line_label};
use crate::{
    font,
    graphics::{Polyline, pen_contours},
    prelude::*,
};

/// Height of the row for [`figure`].
pub(super) fn height(size: GlanceSize, t: &Theme) -> f32 {
    let scale = if size == GlanceSize::Small { 1.3 } else { 1.7 };
    (t.type_scale.display * scale * 1.12).round()
}

/// A large number that fills the height of `r`, with its unit on the same line of writing. The
/// unit gives way first when both are too wide.
pub(super) fn figure(c: &mut Canvas<'_>, r: Rect, number: &str, unit: &str, ink: Color, t: &Theme) {
    let weight = FontWeight::SemiBold;
    let mut size = r.height / 1.12;
    let wide = font::measure_text(number, size, weight).width;
    if wide > r.width {
        size *= r.width / wide;
    }
    let wide = font::measure_text(number, size, weight).width;
    // Where the letters stand, measured from the top of their line.
    let foot = |size: f32| font::line_height(size) * 0.5 + size * 0.36;
    let stand = r.center().y + size * 0.36;
    c.draw_text(
        number,
        Point::new(r.x, stand - foot(size)),
        size,
        weight,
        ink,
    );
    let small = t.type_scale.copy;
    let left = r.x + wide + t.spacing.s1;
    let line = font::line_height(small);
    let row = Rect::new(left, stand - foot(small), r.right() - left, line);
    let (weight, ink) = (FontWeight::Medium, t.palette.muted);
    line_label(c, row, unit, small, weight, ink, false);
}

/// A small label over the picture, centered on `x` and kept inside `within`.
pub(super) fn bubble(c: &mut Canvas<'_>, within: Rect, y: f32, x: f32, text: &str, t: &Theme) {
    let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
    let weight = FontWeight::Medium;
    let wide = font::measure_text(text, size, weight).width + s.s2 * 2.;
    let high = font::line_height(size) + s.s0_5;
    let left = (x - wide * 0.5).clamp(within.x, (within.right() - wide).max(within.x));
    let r = Rect::new(left, y, wide, high);
    c.fill_rounded_rect(r, CornerRadii::all(t.radii.sm), p.text);
    line_label(c, r, text, size, weight, p.surface, true);
}

/// A line of one color and even width through `points`, with round ends.
pub(super) fn line(c: &mut Canvas<'_>, points: &[Point], width: f32, ink: Color) {
    if points.len() < 2 {
        return;
    }
    let mut pen = Stroke::new(width, ink);
    (pen.join, pen.cap) = (LineJoin::Round, LineCap::Round);
    let way = Polyline {
        points: points.to_vec(),
        closed: false,
    };
    for area in pen_contours(vec![way], pen, 4., 0.04) {
        c.fill_polygon(&area, ink);
    }
}

/// The closed line around `points`.
pub(super) fn outline(c: &mut Canvas<'_>, points: &[Point], width: f32, ink: Color) {
    let mut all = points.to_vec();
    all.extend(points.iter().take(2));
    line(c, &all, width, ink);
}

/// An upright bar with round ends whose color changes from `tone(0.)` at the foot to `tone(1.)`.
pub(super) fn shaded_bar(c: &mut Canvas<'_>, r: Rect, tone: impl Fn(f32) -> Color) {
    // Pieces that meet on whole device pixels leave no seam.
    let scale = c.scale_factor().max(1.);
    let snap = |v: f32| (v * scale).round() / scale;
    let r = Rect::new(snap(r.x), snap(r.y), snap(r.width), snap(r.height));
    let cap = r.width * 0.5;
    let length = r.height - r.width;
    let count = length.floor().max(0.) as usize;
    if count == 0 {
        c.fill_rounded_rect(r, CornerRadii::all(cap), tone(0.5));
        return;
    }
    let foot = Rect::new(r.x, r.bottom() - r.width, r.width, r.width);
    let head = Rect::new(r.x, r.y, r.width, r.width);
    for (end, part) in [(foot, 0.), (head, 1.)] {
        c.fill_rounded_rect(end, CornerRadii::all(cap), tone(part));
    }
    let at = |i: usize| snap(r.bottom() - cap - length * i as f32 / count as f32);
    for i in 0..count {
        let (low, high) = (at(i), at(i + 1));
        let piece = Rect::new(r.x, high, r.width, low - high);
        c.fill_rect(piece, tone((i as f32 + 0.5) / count as f32));
    }
}

/// From 0 to 1, slow at both ends.
pub(super) fn smooth(part: f32) -> f32 {
    let part = part.clamp(0., 1.);
    part * part * (3. - 2. * part)
}

/// Fills `r` with `tint`, which comes out of `paper` on the way to `solid` (a part of the width).
///
/// Between two colors this close there are fewer steps than pixels, and each would show as a line.
/// Columns of one device pixel take turns between two neighbors instead.
pub(super) fn wash(c: &mut Canvas<'_>, r: Rect, solid: f32, paper: Color, tint: Color) {
    const TURNS: [f32; 4] = [0.125, 0.625, 0.375, 0.875];
    let scale = c.scale_factor().max(1.);
    let count = (r.width * solid * scale).round();
    let wide = 1. / scale;
    for i in 0..count as usize {
        let part = smooth((i as f32 + 0.5) / count);
        let turn = TURNS[i % 4];
        let of = |a: u8, b: u8| {
            let value = f32::from(a) + (f32::from(b) - f32::from(a)) * part;
            (value + turn).floor().clamp(0., 255.) as u8
        };
        let ink = Color::rgb(
            of(paper.r, tint.r),
            of(paper.g, tint.g),
            of(paper.b, tint.b),
        );
        c.fill_rect(Rect::new(r.x + i as f32 * wide, r.y, wide, r.height), ink);
    }
    let left = count * wide;
    c.fill_rect(Rect::new(r.x + left, r.y, r.width - left, r.height), tint);
}
