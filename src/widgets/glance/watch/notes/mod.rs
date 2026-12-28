//! Field notes share input and lettering. Each subject lays out its own drawing.
use super::*;
use crate::font;
use crate::widgets::glance::home_parts::{band, ink_on};
mod making;
mod outdoors;
mod practice;
pub use making::*;
pub use outdoors::*;
pub use practice::*;

fn room(card: &GlanceCard, t: &Theme) -> Rect {
    let mut r = card.content(t);
    if !card.state().is_live() {
        r.height = (r.height - t.spacing.s6).max(0.);
    }
    r
}
fn line(t: &Theme) -> f32 {
    font::line_height(t.type_scale.label)
}
fn strong(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, align: f32) {
    let a = t.type_scale;
    let weight = FontWeight::SemiBold;
    let size = [a.display * 1.5, a.display, a.heading, a.copy_lg, a.copy]
        .into_iter()
        .find(|v| {
            font::line_height(*v) <= r.height && font::measure_text(s, *v, weight).width <= r.width
        })
        .unwrap_or(a.label);
    text(c, t, r, s, (size, weight), t.palette.text, align);
}
fn button(c: &mut Canvas<'_>, r: Rect, label: &str, t: &Theme) {
    c.fill_rounded_rect(
        r,
        CornerRadii::all(t.radii.control()),
        t.palette.surface_sunken,
    );
    text(
        c,
        t,
        r,
        label,
        (t.type_scale.copy, FontWeight::SemiBold),
        t.palette.text,
        0.5,
    );
}
fn relative(r: Rect, p: Point) -> Point {
    Point::new(
        r.x + p.x.clamp(0., 1.) * r.width,
        r.y + p.y.clamp(0., 1.) * r.height,
    )
}

// A single adjustable item keeps even a long feed to one Tab stop. Defer changes
// until release so a thumb starting a vertical page scroll doesn't select a zone.
#[derive(Default)]
struct Browse {
    track: Rect,
    drag: Option<(Point, Point)>,
    threshold: f32,
    phase: f32,
}
impl Browse {
    fn bind(
        &mut self,
        controls: &mut Controls,
        name: &str,
        r: Rect,
        range: (usize, usize),
        spoken: String,
        t: &Theme,
    ) {
        let (index, count) = range;
        if count < 2 {
            return;
        }
        self.threshold = t.spacing.s5;
        // The phone treats a square slider as a two-axis pad. Keep this
        // horizontal control wide so vertical drags always go to the page.
        let r = bottom(r, r.height.min(r.width * 0.79));
        controls.add(
            0,
            r,
            name,
            Deed::Turn([index as f64, 0., (count - 1) as f64, 1.], spoken),
            true,
        );
        // Let the phone's gesture recognizer decide when a press becomes a scroll.
        controls.grip(Rect::ZERO);
    }
    fn choice(
        &mut self,
        a: Act,
        r: Rect,
        index: usize,
        count: usize,
        tap: impl FnOnce(Point) -> Option<usize>,
    ) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let next = match a {
            Act::Drag(_, p) => {
                let start = self.drag.map_or(p, |d| d.0);
                self.drag = Some((start, p));
                return None;
            }
            Act::Drop(_) => {
                let (a, b) = self.drag.take()?;
                let dx = b.x - a.x;
                if (b.y - a.y).abs() > self.threshold.max(dx.abs()) {
                    return None;
                }
                if dx.abs() >= self.threshold {
                    if dx < 0. {
                        (index + 1) % count
                    } else if index == 0 {
                        last
                    } else {
                        index - 1
                    }
                } else if r.contains_half_open(b) {
                    tap(b)?
                } else {
                    return None;
                }
            }
            Act::Undo(_) => {
                self.drag = None;
                return None;
            }
            Act::Step(_, by) => (index as f64 + by) as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Set(_, at) => at.round() as usize,
            _ => return None,
        }
        .min(last);
        (next != index).then_some(next)
    }
}
fn dots(c: &mut Canvas<'_>, r: Rect, i: usize, n: usize, t: &Theme) {
    if n < 2 {
        return;
    }
    let step = (r.width / n as f32).min(t.spacing.s3);
    let y = r.center().y;
    if step < t.spacing.s1 {
        let x = r.x + r.width * i as f32 / (n - 1) as f32;
        c.draw_line(
            Point::new(r.x, y),
            Point::new(r.right(), y),
            t.border_width(),
            t.palette.muted,
        );
        c.fill_circle(Point::new(x, y), t.spacing.s1, t.palette.text);
        return;
    }
    for j in 0..n {
        let x = r.center().x + (j as f32 - (n - 1) as f32 * 0.5) * step;
        c.fill_circle(
            Point::new(x, y),
            if i == j { t.spacing.s1 } else { t.spacing.s0_5 },
            if i == j {
                t.palette.text
            } else {
                t.palette.muted
            },
        );
    }
}

mod worlds;
pub use worlds::*;
