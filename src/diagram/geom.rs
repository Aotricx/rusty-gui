//! Hit testing, bounds and binding geometry in scene units.

use super::rough::P;
use super::scene::{Element, ElementKind};

/// Tight box `(x0, y0, x1, y1)` of the unrotated element, without stroke margin.
pub fn local_box(e: &Element) -> (f64, f64, f64, f64) {
    if e.kind.is_linear() && !e.points.is_empty() {
        let (a, b, c, d) = e.points_bounds();
        (e.x + a, e.y + b, e.x + c, e.y + d)
    } else {
        (e.x, e.y, e.x + e.width, e.y + e.height)
    }
}

/// Rotation center of the element.
pub fn pivot(e: &Element) -> P {
    let b = local_box(e);
    ((b.0 + b.2) / 2., (b.1 + b.3) / 2.)
}

/// Rotates `p` about `c` by `a` radians (clockwise on screen).
pub fn rot(p: P, c: P, a: f64) -> P {
    let (s, co) = a.sin_cos();
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (c.0 + dx * co - dy * s, c.1 + dx * s + dy * co)
}

/// Axis-aligned box of the rotated element, without stroke margin.
pub fn raw_bounds(e: &Element) -> (f64, f64, f64, f64) {
    let (x0, y0, x1, y1) = local_box(e);
    let c = pivot(e);
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        let r = rot(p, c, e.angle);
        b = (b.0.min(r.0), b.1.min(r.1), b.2.max(r.0), b.3.max(r.1));
    }
    b
}

/// Union of the raw bounds of several elements.
pub fn union_bounds<'a>(
    items: impl IntoIterator<Item = &'a Element>,
) -> Option<(f64, f64, f64, f64)> {
    items
        .into_iter()
        .map(raw_bounds)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// Distance from `p` to the segment `a`-`b`.
pub fn seg_distance(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0. {
        0.
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0., 1.)
    };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

/// Distance from `p` to a polyline (closed when `close`).
pub fn poly_distance(p: P, pts: &[P], close: bool) -> f64 {
    let mut d = f64::MAX;
    for w in pts.windows(2) {
        d = d.min(seg_distance(p, w[0], w[1]));
    }
    if close && pts.len() > 2 {
        d = d.min(seg_distance(p, pts[pts.len() - 1], pts[0]));
    }
    if pts.len() == 1 {
        d = (p.0 - pts[0].0).hypot(p.1 - pts[0].1);
    }
    d
}

/// Point-in-polygon by ray casting.
pub fn inside_polygon(p: P, pts: &[P]) -> bool {
    let mut inside = false;
    let mut j = pts.len().wrapping_sub(1);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn is_filled(e: &Element) -> bool {
    e.background_color != "transparent" && !e.background_color.is_empty()
}

/// Outline polygon of a box-like element in its own (unrotated) frame.
pub fn outline_polygon(e: &Element) -> Vec<P> {
    let (x, y, w, h) = (e.x, e.y, e.width, e.height);
    match e.kind {
        ElementKind::Diamond => vec![
            (x + w / 2., y),
            (x + w, y + h / 2.),
            (x + w / 2., y + h),
            (x, y + h / 2.),
        ],
        ElementKind::Ellipse => (0..64)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 64.;
                (x + w / 2. + w / 2. * a.cos(), y + h / 2. + h / 2. * a.sin())
            })
            .collect(),
        _ => vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
    }
}

/// Whether the scene point `p` selects the element, with `tol` scene units of slack.
pub fn hit(e: &Element, p: P, tol: f64) -> bool {
    let local = rot(p, pivot(e), -e.angle);
    let reach = tol + e.stroke_width / 2.;
    match e.kind {
        ElementKind::Text | ElementKind::Image => {
            local.0 >= e.x - tol / 2.
                && local.0 <= e.x + e.width + tol / 2.
                && local.1 >= e.y - tol / 2.
                && local.1 <= e.y + e.height + tol / 2.
        }
        // What lies in a frame is reached through it.
        ElementKind::Frame => {
            let name = super::frame::name_box(e);
            poly_distance(local, &outline_polygon(e), true) <= reach
                || name.contains_half_open(crate::Point::new(local.0 as f32, local.1 as f32))
        }
        ElementKind::Line | ElementKind::Arrow | ElementKind::Freedraw => {
            let pts: Vec<P> = e.points.iter().map(|&(a, b)| (e.x + a, e.y + b)).collect();
            let wide = if e.kind == ElementKind::Freedraw {
                reach + 2.
            } else {
                reach
            };
            if poly_distance(local, &pts, false) <= wide {
                return true;
            }
            e.kind == ElementKind::Line
                && is_filled(e)
                && pts.len() > 2
                && inside_polygon(local, &pts)
        }
        _ => {
            let poly = outline_polygon(e);
            (is_filled(e) && inside_polygon(local, &poly))
                || poly_distance(local, &poly, true) <= reach
        }
    }
}

/// Distance from the element center along unit direction `(dx, dy)` to its outline.
pub fn boundary_distance(e: &Element, dir: P) -> f64 {
    let (w, h) = ((e.width / 2.).max(1e-6), (e.height / 2.).max(1e-6));
    let (dx, dy) = dir;
    match e.kind {
        ElementKind::Ellipse => 1. / ((dx / w).powi(2) + (dy / h).powi(2)).sqrt(),
        ElementKind::Diamond => 1. / (dx.abs() / w + dy.abs() / h),
        _ => {
            let tx = if dx.abs() < 1e-9 {
                f64::MAX
            } else {
                w / dx.abs()
            };
            let ty = if dy.abs() < 1e-9 {
                f64::MAX
            } else {
                h / dy.abs()
            };
            tx.min(ty)
        }
    }
}

/// The point on the element's outline (plus `gap`) on the line toward `toward`.
pub fn edge_point(e: &Element, toward: P, gap: f64) -> P {
    let c = pivot(e);
    let local = rot(toward, c, -e.angle);
    let (dx, dy) = (local.0 - c.0, local.1 - c.1);
    let l = dx.hypot(dy);
    if l < 1e-9 {
        return c;
    }
    let u = (dx / l, dy / l);
    let d = boundary_distance(e, u) + gap;
    rot((c.0 + u.0 * d, c.1 + u.1 * d), c, e.angle)
}

/// Whether `p` is inside or within `tol` of the element's outline.
pub fn near_shape(e: &Element, p: P, tol: f64) -> bool {
    let local = rot(p, pivot(e), -e.angle);
    let poly = outline_polygon(e);
    inside_polygon(local, &poly) || poly_distance(local, &poly, true) <= tol
}
