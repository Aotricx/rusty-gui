//! What the cards for time and money share.
use super::home_parts::{Look, kept, on_ring, paper, well};
use crate::prelude::*;
use std::time::Duration;

/// A length of time in words: "45 s", "9 min", "7 h 12 min", "3 days".
pub(in crate::widgets) fn length(d: Duration) -> String {
    let s = d.as_secs();
    match (s / 86_400, s / 3600 % 24, s / 60 % 60, s % 60) {
        (0, 0, 0, s) => format!("{s} s"),
        (0, 0, m, 0) => format!("{m} min"),
        (0, 0, m, s) => format!("{m} min {s} s"),
        (0, h, 0, _) => format!("{h} h"),
        (0, h, m, _) => format!("{h} h {m} min"),
        (1, 0, ..) => "1 day".into(),
        (1, h, ..) => format!("1 day {h} h"),
        (d, ..) => format!("{d} days"),
    }
}
/// The whole minutes until something, counting the one that has begun.
pub(in crate::widgets) fn minutes_left(d: Duration) -> Duration {
    Duration::from_secs(d.as_millis().div_ceil(60_000) as u64 * 60)
}
/// Milliseconds until [`minutes_left`] is another one.
pub(in crate::widgets) fn next_minute(d: Duration) -> f32 {
    match (d.as_millis() % 60_000) as f32 {
        0. => 60_000.,
        ms => ms,
    }
}

/// A filled ellipse. `tall` is its half height as a part of `half`.
pub(in crate::widgets) fn oval(c: &mut Canvas<'_>, o: Point, half: f32, tall: f32, color: Color) {
    let at = |i: i32| {
        let p = on_ring(Point::ZERO, half, i as f32 / 40.);
        Point::new(o.x + p.x, o.y + p.y * tall)
    };
    let points: Vec<_> = (0..40).map(at).collect();
    c.fill_polygon(&points, color);
}
/// A piece of a disc from one turn to a later one.
pub(in crate::widgets) fn wedge(
    c: &mut Canvas<'_>,
    o: Point,
    r: f32,
    [from, to]: [f32; 2],
    color: Color,
) {
    if to <= from {
        return;
    }
    let steps = ((to - from) * 90.).ceil().max(2.) as usize;
    let mut points = vec![o];
    let turn = |i: usize| from + (to - from) * i as f32 / steps as f32;
    points.extend((0..=steps).map(|i| on_ring(o, r, turn(i))));
    c.fill_polygon(&points, color);
}
/// `r` with room around it, so that a finger finds it.
pub(in crate::widgets) fn for_finger(r: Rect, least: f32) -> Rect {
    if r.is_empty() {
        return r;
    }
    let more = |have: f32| -((least - have) * 0.5).max(0.);
    r.inset(Insets::symmetric(more(r.width), more(r.height)))
}
/// A line with a knob in `r`. `tone` fills it from one part of the way to the knob at another.
pub(in crate::widgets) fn slider(
    c: &mut Canvas<'_>,
    r: Rect,
    [from, at]: [f32; 2],
    (tone, known): (Color, bool),
    (look, seen): (Look, f32),
    t: &Theme,
) {
    let high = t.spacing.s1_5;
    let bar = Rect::new(r.x, r.center().y - high * 0.5, r.width, high);
    let round = CornerRadii::all(high * 0.5);
    c.fill_rounded_rect(bar, round, well(t).with_alpha(seen));
    let half = r.height * 0.5;
    let x = |k: f32| r.x + half + (r.width - half * 2.) * k.clamp(0., 1.);
    let (a, b) = (x(from).min(x(at)), x(from).max(x(at)));
    let (a, b) = match (from <= 0., at <= 0.) {
        (true, true) => (r.x, r.x),
        (true, false) => (r.x, b),
        _ => (a, b),
    };
    let filled = Rect::new(a, bar.y, b - a, high);
    c.fill_rounded_rect(filled, round, tone.with_alpha(seen));
    if from > 0. {
        let mark = Rect::new(x(from) - 1., bar.y - high * 0.6, 2., high * 2.2);
        let muted = t.palette.muted.with_alpha(seen);
        c.fill_rounded_rect(mark, CornerRadii::all(1.), muted);
    }
    let radius = t.spacing.s2 + if look.press { 1. } else { 0. };
    let o = Point::new(x(at), r.center().y);
    let knob = Rect::new(o.x - radius, o.y - radius, radius * 2., radius * 2.);
    let round = CornerRadii::all(radius);
    c.draw_elevation_shadow(knob, round, 1, t.mode);
    c.fill_rounded_rect(knob, round, if known { paper(t) } else { well(t) });
    c.stroke_rounded_rect(knob, round, t.border_width(), t.palette.border);
    if look.focus {
        let round = CornerRadii::all(half);
        c.draw_focus_ring(r, round, t.focus_width, 0., t.palette.focus);
    }
}

/// Colors that melt into each other from the top of `r` to its bottom. Each stop has its part of
/// the way, in order.
pub(in crate::widgets) fn fade(c: &mut Canvas<'_>, r: Rect, corner: f32, stops: &[(f32, Color)]) {
    const ROWS: u32 = 128;
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return;
    };
    let colors = stops
        .iter()
        .map(|(at, c)| (at.to_bits(), [c.r, c.g, c.b, c.a]));
    let image = kept(("fade", colors.collect::<Vec<_>>()), || {
        let mut rgba = Vec::with_capacity(ROWS as usize * 8);
        for row in 0..ROWS {
            let y = row as f32 / (ROWS - 1) as f32;
            let after = stops.iter().position(|s| s.0 >= y);
            let color = match after {
                Some(0) => first.1,
                None => last.1,
                Some(i) => {
                    let (a, b) = (stops[i - 1], stops[i]);
                    a.1.mix(b.1, (y - a.0) / (b.0 - a.0).max(0.001))
                }
            };
            for _ in 0..2 {
                rgba.extend([color.r, color.g, color.b, color.a]);
            }
        }
        crate::scene::ImageData::new(2, ROWS, rgba)
    });
    if let Some(image) = image {
        c.draw_shared_image(&image, r, r, CornerRadii::all(corner), 1.);
    }
}
/// Numbers from 0 to 1 that look like chance and are always the same.
pub(in crate::widgets) fn chance(i: u32, of: u32) -> f32 {
    let x = i.wrapping_mul(0x9E37_79B9) ^ of.wrapping_mul(0x85EB_CA6B);
    let x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    let x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    ((x ^ (x >> 15)) >> 8) as f32 / 16_777_216.
}
