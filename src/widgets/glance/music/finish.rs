//! Hardware shared by the instruments. The grain follows the long dimension of
//! the board and the light falls from above the keyboard.
use super::*;

pub(super) fn shift(o: Point, x: f32, y: f32) -> Point {
    Point::new(o.x + x, o.y + y)
}
pub(super) fn plate(c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>) {
    let t = ink.t;
    round(c, r, t.radii.lg, ink.night());
    let bevel = t.border_width();
    let face = r.inset(Insets::all(bevel));
    let radius = (t.radii.lg - bevel).max(0.);
    fade(
        c,
        face,
        radius,
        &[
            (0., ink.steel(1.)),
            (0.025, ink.steel(0.69)),
            (0.46, ink.steel(0.48)),
            (0.94, ink.steel(if ink.dark { 0.3 } else { 0.48 })),
            (1., ink.steel(0.08)),
        ],
    );
}

pub(super) fn grain(c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, vertical: bool) {
    let dark = ink.night();
    let honey = ink.of(1, [0.73, 0.69], 0.13);
    let timber = honey.mix(dark, 0.26);
    let edge = ink.t.border_width();
    let radius = ink.t.radii.md;
    round(c, r, radius, timber.mix(dark, 0.58));
    let inner = r.inset(Insets::all(edge));
    fade(
        c,
        inner,
        (radius - edge).max(0.),
        &[
            (0., honey),
            (0.12, timber),
            (0.57, honey.mix(timber, 0.4)),
            (0.97, timber),
            (1., dark),
        ],
    );
    let field = r.inset(Insets::all(edge * 2.));
    let place = |x, y| {
        if vertical {
            at(field, y, x)
        } else {
            at(field, x, y)
        }
    };
    // Tapering bands, with staggered starts and knots.
    for i in 1..27 {
        let k = i as f32;
        let y = (k + 0.35 * (k * 2.3).sin()) / 28.;
        let x = 0.035 + 0.18 * (1. + (k * 2.89).cos());
        let w = 0.012 + 0.006 * k.sin();
        let streak = [
            place(x, y),
            place(x + 0.15, y - w),
            place(0.58, y + w * 0.1),
            place(0.97 - x * 0.3, y - w * 0.65),
            place(0.52, y + w * 0.45),
            place(x + 0.15, y - w * 0.3),
        ];
        c.fill_polygon(
            &streak,
            if i % 3 == 0 {
                ink.white().with_alpha(0.16)
            } else {
                dark.with_alpha(0.18)
            },
        );
    }
}

/// A round collar with a bevel, a rim light and a recessed centre.
pub(super) fn hub(c: &mut Canvas<'_>, o: Point, r: f32, ink: Tones<'_>, face: Color) {
    let d = ink.night();
    c.fill_circle(shift(o, 0., r * 0.12), r * 1.06, d.with_alpha(0.45));
    c.fill_circle(o, r, d);
    c.fill_circle(shift(o, 0., -r * 0.04), r * 0.91, ink.white().mix(d, 0.22));
    c.fill_circle(shift(o, 0., r * 0.07), r * 0.84, ink.steel(0.45));
    c.fill_circle(o, r * 0.67, face);
}

pub(super) fn screw(c: &mut Canvas<'_>, o: Point, r: f32, ink: Tones<'_>) {
    c.fill_circle(o, r, ink.night());
    c.fill_circle(
        shift(o, 0., -r * 0.08),
        r * 0.82,
        ink.white().mix(ink.night(), 0.34),
    );
    c.draw_line(
        shift(o, -r * 0.41, r * 0.41),
        shift(o, r * 0.41, -r * 0.41),
        r * 0.31,
        ink.night(),
    );
}

pub(super) fn chrome(c: &mut Canvas<'_>, a: Point, b: Point, w: f32, ink: Tones<'_>) {
    let n = ink.night();
    let light = ink.white();
    c.draw_line(
        shift(a, w * 0.32, w * 0.52),
        shift(b, w * 0.32, w * 0.52),
        w * 1.16,
        n.with_alpha(0.38),
    );
    c.draw_line(a, b, w, n.mix(light, 0.25));
    c.draw_line(a, b, w * 0.7, n.mix(light, 0.65));
    c.draw_line(
        shift(a, -w * 0.14, -w * 0.14),
        shift(b, -w * 0.14, -w * 0.14),
        w * 0.24,
        light,
    );
}

/// Stroke a smooth run as a single strip, including on the web canvas.
/// A shared normal at each sample keeps the glint continuous round bends.
pub(super) fn ribbon(c: &mut Canvas<'_>, points: &[Point], width: f32, dy: f32, color: Color) {
    let n = points.len();
    let mut strip = vec![Point::default(); n * 2];
    for (i, &o) in points.iter().enumerate() {
        let a = points[i.saturating_sub(1)];
        let b = points[(i + 1).min(n - 1)];
        let (x, y) = (a.y - b.y, b.x - a.x);
        let k = width * 0.5 / x.hypot(y).max(f32::EPSILON);
        strip[i] = shift(o, x * k, y * k + dy);
        strip[2 * n - i - 1] = shift(o, -x * k, -y * k + dy);
    }
    c.fill_polygon(&strip, color);
}
