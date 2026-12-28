//! What the instruments for daily life share: times of the day, and a value that a person moves.
use super::home_parts::{Look, ink_on, paper, text_at};
use crate::prelude::*;
use std::time::Duration;

/// Minutes of a day.
pub(in crate::widgets) const DAY: u16 = 1440;

/// The minutes from one time of the day to the next other one.
pub(in crate::widgets) fn span(from: u16, to: u16) -> u16 {
    (to % DAY + DAY - from % DAY) % DAY
}
/// Minutes in words: "8 h 15 min".
pub(in crate::widgets) fn minutes(count: u32) -> String {
    if count == 0 {
        return "0 min".into();
    }
    super::time_parts::length(Duration::from_secs(u64::from(count) * 60))
}
/// Seconds as a clock shows them: "4:05".
pub(in crate::widgets) fn clock(seconds: f32) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.).round() as u32
    } else {
        0
    };
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}
/// A time of the day as the person writes it.
pub(in crate::widgets) fn time(minute: u16) -> String {
    crate::locale::current().minutes(minute % DAY)
}
/// A number of the app, or `other` when it is none.
pub(in crate::widgets) fn sound(value: f32, other: f32) -> f32 {
    if value.is_finite() { value } else { other }
}
/// How far `at` is from `o` around it, from 0 at the top to 1, clockwise.
pub(in crate::widgets) fn turn_of(o: Point, at: Point) -> f32 {
    ((at.x - o.x).atan2(o.y - at.y) / std::f32::consts::TAU).rem_euclid(1.)
}

/// A square around `o`, for a finger or a pointer.
pub(in crate::widgets) fn around(o: Point, side: f32) -> Rect {
    Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side)
}

/// A round thing to take hold of, with a sign in it.
pub(in crate::widgets) fn knob(
    c: &mut Canvas<'_>,
    (o, side): (Point, f32),
    look: Look,
    icon: Option<IconName>,
    t: &Theme,
) {
    let side = if look.press { side * 1.08 } else { side };
    let r = around(o, side);
    let round = CornerRadii::all(side * 0.5);
    let fill = if look.hover {
        paper(t).mix(t.palette.accent, 0.12)
    } else {
        paper(t)
    };
    c.draw_elevation_shadow(r, round, 2, t.mode);
    c.fill_rounded_rect(r, round, fill);
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, t.palette.focus);
    }
    if let Some(icon) = icon {
        let r = r.inset(Insets::all(side * 0.24));
        crate::widgets::draw_icon(c, r, icon, t.input_border_width(), ink_on(fill, t));
    }
}

/// Words in the middle of `r`, on a line as high as the font.
pub(in crate::widgets) fn label(
    c: &mut Canvas<'_>,
    o: Point,
    words: &str,
    (size, weight): (f32, FontWeight),
    ink: Color,
) {
    let high = crate::font::line_height(size);
    let wide = crate::font::measure_text(words, size, weight).width.ceil() + 2.;
    let r = Rect::new(o.x - wide * 0.5, o.y - high * 0.5, wide, high);
    text_at(c, r, words, (size, weight), ink, 0.5);
}
