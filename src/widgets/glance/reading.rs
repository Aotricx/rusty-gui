//! What the cards about the body share: the large number with its unit, and the words over a point
//! of a picture.
use super::home_parts::{Look, kept, text};
use super::{GlanceSize, draw_icon, line_label};
use crate::{
    font,
    graphics::{Polyline, pen_contours},
    prelude::*,
    scene::ImageData,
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

/// Several numbers with their units in one row, such as hours and minutes. All get smaller together
/// when they are too wide. `quiet` is the ink of the units.
pub(super) fn figures(
    c: &mut Canvas<'_>,
    r: Rect,
    parts: &[(&str, &str)],
    [ink, quiet]: [Color; 2],
    t: &Theme,
) {
    let (bold, medium) = (FontWeight::SemiBold, FontWeight::Medium);
    let (mut large, mut small) = (r.height / 1.12, t.type_scale.heading.min(r.height * 0.42));
    let (near, far) = (t.spacing.s0_5, t.spacing.s1_5);
    let wide = |large: f32, small: f32| {
        parts.iter().fold(-far, |sum, (number, unit)| {
            let number = font::measure_text(number, large, bold).width;
            sum + number + near + font::measure_text(unit, small, medium).width + far
        })
    };
    let room = r.width / wide(large, small).max(1.);
    if room < 1. {
        (large, small) = (large * room, small * room);
    }
    let foot = |size: f32| font::line_height(size) * 0.5 + size * 0.36;
    let stand = r.center().y + large * 0.36;
    let mut x = r.x;
    for (number, unit) in parts {
        let at = Point::new(x, stand - foot(large));
        c.draw_text(number, at, large, bold, ink);
        x += font::measure_text(number, large, bold).width + near;
        let at = Point::new(x, stand - foot(small));
        c.draw_text(unit, at, small, medium, quiet);
        x += font::measure_text(unit, small, medium).width + far;
    }
}

/// `7h 24m`, with the units of the app.
pub(super) fn duration(minutes: u32, hours_unit: &str, minutes_unit: &str) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}{minutes_unit}"),
        (h, 0) => format!("{h}{hours_unit}"),
        (h, m) => format!("{h}{hours_unit} {m}{minutes_unit}"),
    }
}

/// Height of the two lines of [`fact`].
pub(super) fn fact_height(t: &Theme) -> f32 {
    font::line_height(t.type_scale.meta) + font::line_height(t.type_scale.copy_lg)
}
/// A small word with its value and unit below it. `shown` is how much of it is there while the
/// layout changes.
pub(super) fn fact(
    c: &mut Canvas<'_>,
    r: Rect,
    (word, value, unit): (&str, &str, &str),
    ink: Color,
    shown: f32,
    t: &Theme,
) {
    let (p, a) = (&t.palette, t.type_scale);
    let show = |ink: Color| p.surface.mix(ink, shown);
    let line = font::line_height(a.meta);
    let row = Rect::new(r.x, r.y, r.width, line);
    let regular = FontWeight::Regular;
    line_label(c, row, word, a.meta, regular, show(p.muted), false);
    let row = Rect::new(r.x, r.y + line, r.width, r.height - line);
    line_label(
        c,
        row,
        value,
        a.copy_lg,
        FontWeight::SemiBold,
        show(ink),
        false,
    );
    let wide = font::measure_text(value, a.copy_lg, FontWeight::SemiBold).width + t.spacing.s0_5;
    let row = Rect::new(r.x + wide, row.y, (r.width - wide).max(0.), row.height);
    line_label(c, row, unit, a.meta, regular, show(p.muted), false);
}

/// The width of [`pill`] with these words.
pub(super) fn pill_width(words: &str, t: &Theme) -> f32 {
    let wide = font::measure_text(words, t.type_scale.copy, FontWeight::Medium).width;
    (wide + t.spacing.s4 * 3. + t.spacing.s1).ceil()
}
/// A button with round ends that says what it does, with a sign in front of the words. `ground` is
/// its color at rest, and how much of the button is there while the layout changes.
pub(super) fn pill(
    c: &mut Canvas<'_>,
    r: Rect,
    (icon, words): (Option<IconName>, &str),
    (look, enabled): (Look, bool),
    (ground, shown): (Color, f32),
    t: &Theme,
) {
    let (s, p) = (t.spacing, &t.palette);
    let show = |ink: Color| p.surface.mix(ink, shown);
    let round = CornerRadii::all(r.height * 0.5);
    let fill = match look {
        Look { press: true, .. } => p.press,
        Look { hover: true, .. } => p.hover,
        _ => ground,
    };
    c.fill_rounded_rect(r, round, show(fill));
    if t.mode == ThemeMode::Dark {
        c.stroke_rounded_rect(r, round, t.border_width(), show(p.border_subtle));
    }
    let ink = show(if enabled { p.text } else { p.muted });
    let font = (t.type_scale.copy, FontWeight::Medium);
    if let Some(icon) = icon {
        let side = s.s4;
        let wide = font::measure_text(words, font.0, font.1).width + side + s.s1;
        let left = r.center().x - wide * 0.5 - s.s0_5;
        let sign = Rect::new(left, r.center().y - side * 0.5, side, side);
        draw_icon(c, sign, icon, t.input_border_width(), ink);
        let left = sign.right() + s.s1;
        let row = Rect::new(left, r.y, r.right() - left - s.s1, r.height);
        text(c, t, row, words, font, ink, 0.);
    } else {
        text(c, t, r, words, font, ink, 0.5);
    }
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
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
pub(in crate::widgets) fn line(c: &mut Canvas<'_>, points: &[Point], width: f32, ink: Color) {
    for area in stroked(points, width) {
        c.fill_polygon(&area, ink);
    }
}
/// The areas [`line`] fills.
pub(super) fn stroked(points: &[Point], width: f32) -> Vec<Vec<Point>> {
    if points.len() < 2 {
        return Vec::new();
    }
    let mut pen = Stroke::new(width, Color::BLACK);
    (pen.join, pen.cap) = (LineJoin::Round, LineCap::Round);
    let way = Polyline {
        points: points.to_vec(),
        closed: false,
    };
    pen_contours(vec![way], pen, 4., 0.04)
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
    let count = (length * scale).round().max(0.) as usize;
    if count == 0 {
        c.fill_rounded_rect(r, CornerRadii::all(cap), tone(0.5));
        return;
    }
    let foot = Rect::new(r.x, r.bottom() - r.width, r.width, r.width);
    let head = Rect::new(r.x, r.y, r.width, r.width);
    for (end, part) in [(foot, 0.), (head, 1.)] {
        c.fill_rounded_rect(end, CornerRadii::all(cap), tone(part));
    }
    let middle = Rect::new(r.x, r.y + cap, r.width, length);
    stripes(c, middle, (count, true), |i| {
        tone(1. - (i as f32 + 0.5) / count as f32)
    });
}

/// From 0 to 1, slow at both ends.
pub(super) fn smooth(part: f32) -> f32 {
    let part = part.clamp(0., 1.);
    part * part * (3. - 2. * part)
}

/// Light that falls from the top of `r`, where it has the color `tint`, and is gone at its bottom.
/// Rows of one device pixel take turns between neighbors, as in [`wash`].
pub(super) fn light(c: &mut Canvas<'_>, r: Rect, paper: Color, tint: Color) {
    let scale = c.scale_factor().max(1.);
    let count = (r.height * scale).round();
    let high = 1. / scale;
    let place = Rect::new(r.x, r.y, r.width, count * high);
    let colors = [paper, tint].map(|v| [v.r, v.g, v.b, v.a]);
    column(c, place, count as usize, ("light", colors), |i| {
        let left = 1. - (i as f32 + 0.5) / count;
        between(paper, tint, left * left, TURNS[i % 4])
    });
}

/// Fills `r` with a color that goes from `from` at its top to `to` at its bottom.
pub(super) fn deepen(c: &mut Canvas<'_>, r: Rect, from: Color, to: Color) {
    let scale = c.scale_factor().max(1.);
    let count = (r.height * scale).round();
    let high = 1. / scale;
    let place = Rect::new(r.x, r.y, r.width, count * high);
    stripes(c, place, (count as usize, true), |i| {
        between(from, to, (i as f32 + 0.5) / count, TURNS[i % 4])
    });
}

/// Repeated columns in one chart share their pixels without resampling their colors.
pub(super) fn column(
    c: &mut Canvas<'_>,
    r: Rect,
    count: usize,
    key: impl std::hash::Hash,
    mut ink: impl FnMut(usize) -> Color,
) {
    if r.is_empty() || count == 0 || ImageData::byte_len(1, count as u32).is_none() {
        return;
    }
    let image = kept(("column", count, key), || {
        let mut rgba = Vec::with_capacity(count * 4);
        for i in 0..count {
            let v = ink(i);
            rgba.extend([v.r, v.g, v.b, v.a]);
        }
        ImageData::new(1, count as u32, rgba)
    });
    if let Some(image) = image {
        c.draw_shared_image(&image, r, r, CornerRadii::ZERO, 1.);
    }
}

/// Fills `r` with `count` stripes of one device pixel each, one below the other when `down` and
/// side by side otherwise.
///
/// They are one picture of a single row of pixels that is drawn out. Hundreds of rectangles would
/// have to be packed and painted for every frame, which a phone feels.
pub(super) fn stripes(
    c: &mut Canvas<'_>,
    r: Rect,
    (count, down): (usize, bool),
    ink: impl Fn(usize) -> Color,
) {
    if count == 0 || r.is_empty() {
        return;
    }
    let mut rgba = Vec::with_capacity(count * 4);
    for i in 0..count {
        let ink = ink(i);
        rgba.extend([ink.r, ink.g, ink.b, ink.a]);
    }
    let (wide, high) = if down { (1, count) } else { (count, 1) };
    let image = kept((down, rgba.clone()), || {
        ImageData::new(wide as u32, high as u32, rgba)
    });
    if let Some(image) = image {
        c.draw_shared_image(&image, r, r, CornerRadii::ZERO, 1.);
    }
}

/// When a row or column of pixels goes on to the next of the few colors between two others.
const TURNS: [f32; 4] = [0.125, 0.625, 0.375, 0.875];
fn between(from: Color, to: Color, part: f32, turn: f32) -> Color {
    let of = |a: u8, b: u8| {
        let value = f32::from(a) + (f32::from(b) - f32::from(a)) * part;
        (value + turn).floor().clamp(0., 255.) as u8
    };
    Color::rgb(of(from.r, to.r), of(from.g, to.g), of(from.b, to.b))
}

/// Fills `r` with `tint`, which comes out of `paper` on the way to `solid` (a part of the width).
///
/// Between two colors this close there are fewer steps than pixels, and each would show as a line.
/// Columns of one device pixel take turns between two neighbors instead.
pub(super) fn wash(c: &mut Canvas<'_>, r: Rect, solid: f32, paper: Color, tint: Color) {
    let scale = c.scale_factor().max(1.);
    let count = (r.width * solid * scale).round();
    let wide = 1. / scale;
    let place = Rect::new(r.x, r.y, count * wide, r.height);
    stripes(c, place, (count as usize, false), |i| {
        let part = smooth((i as f32 + 0.5) / count);
        between(paper, tint, part, TURNS[i % 4])
    });
    let left = count * wide;
    c.fill_rect(Rect::new(r.x + left, r.y, r.width - left, r.height), tint);
}
