//! What the cards for time and money share.
use super::home_parts::on_ring;
use crate::{Canvas, Color, Point, Rect, prelude::Insets};
use std::time::Duration;

/// A length of time in words: "45 s", "9 min", "7 h 12 min", "3 days".
pub(super) fn length(d: Duration) -> String {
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

/// A filled ellipse. `tall` is its half height as a part of `half`.
pub(super) fn oval(c: &mut Canvas<'_>, o: Point, half: f32, tall: f32, color: Color) {
    let at = |i: i32| {
        let p = on_ring(Point::ZERO, half, i as f32 / 40.);
        Point::new(o.x + p.x, o.y + p.y * tall)
    };
    let points: Vec<_> = (0..40).map(at).collect();
    c.fill_polygon(&points, color);
}
/// `r` with room around it, so that a finger finds it.
pub(super) fn for_finger(r: Rect, least: f32) -> Rect {
    if r.is_empty() {
        return r;
    }
    let more = |have: f32| -((least - have) * 0.5).max(0.);
    r.inset(Insets::symmetric(more(r.width), more(r.height)))
}
