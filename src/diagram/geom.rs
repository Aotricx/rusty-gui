//! Element geometry: bounds, rotation, hit testing and selection boxes.
use super::scene::{Element, Kind};

/// Axis-aligned box `(x, y, width, height)` of the unrotated element; polylines use their points.
pub fn bbox(e: &Element) -> (f64, f64, f64, f64) {
    if e.kind.is_linear() && !e.points.is_empty() {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in &e.points {
            x0 = x0.min(p.0);
            y0 = y0.min(p.1);
            x1 = x1.max(p.0);
            y1 = y1.max(p.1);
        }
        return (e.x + x0, e.y + y0, x1 - x0, y1 - y0);
    }
    let (x, w) = if e.width < 0. { (e.x + e.width, -e.width) } else { (e.x, e.width) };
    let (y, h) = if e.height < 0. { (e.y + e.height, -e.height) } else { (e.y, e.height) };
    (x, y, w, h)
}

/// Centre of the unrotated box, the pivot of the element's rotation.
pub fn center(e: &Element) -> (f64, f64) {
    let (x, y, w, h) = bbox(e);
    (x + w / 2., y + h / 2.)
}

/// Rotates `p` about `c` by `angle` radians.
pub fn rotate(p: (f64, f64), c: (f64, f64), angle: f64) -> (f64, f64) {
    let (s, co) = angle.sin_cos();
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (c.0 + dx * co - dy * s, c.1 + dx * s + dy * co)
}

/// The four corners of the rotated box.
pub fn corners(e: &Element) -> [(f64, f64); 4] {
    let (x, y, w, h) = bbox(e);
    let c = (x + w / 2., y + h / 2.);
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| rotate(p, c, e.angle))
}

/// Axis-aligned box `(x0, y0, x1, y1)` around the rotated element.
pub fn rotated_bounds(e: &Element) -> (f64, f64, f64, f64) {
    let c = corners(e);
    c.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, p| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1)))
}

/// Union of the rotated bounds of `elements`.
pub fn union_bounds<'a>(elements: impl IntoIterator<Item = &'a Element>) -> Option<(f64, f64, f64, f64)> {
    elements.into_iter().map(rotated_bounds).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0. { 0. } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0., 1.) };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn outline(e: &Element) -> Vec<(f64, f64)> {
    let (x, y, w, h) = bbox(e);
    match e.kind {
        Kind::Diamond => vec![(x + w / 2., y), (x + w, y + h / 2.), (x + w / 2., y + h), (x, y + h / 2.)],
        Kind::Ellipse => (0..48).map(|i| {
            let a = f64::from(i) / 48. * std::f64::consts::TAU;
            (x + w / 2. + w / 2. * a.cos(), y + h / 2. + h / 2. * a.sin())
        }).collect(),
        _ => vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
    }
}

fn inside(poly: &[(f64, f64)], p: (f64, f64)) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
        j = i;
    }
    c
}

/// Whether scene point `p` hits `e`, within `tolerance` of its stroke (or anywhere inside a filled shape).
pub fn hit(e: &Element, p: (f64, f64), tolerance: f64) -> bool {
    let c = center(e);
    let p = rotate(p, c, -e.angle);
    match &e.kind {
        Kind::Text | Kind::Image | Kind::Other(_) => {
            let (x, y, w, h) = bbox(e);
            p.0 >= x - tolerance && p.0 <= x + w + tolerance && p.1 >= y - tolerance && p.1 <= y + h + tolerance
        }
        Kind::Arrow | Kind::Line | Kind::Freedraw => {
            let pts: Vec<(f64, f64)> = e.points.iter().map(|q| (e.x + q.0, e.y + q.1)).collect();
            let tol = tolerance.max(e.stroke_width / 2.);
            if pts.len() == 1 {
                return seg_dist(p, pts[0], pts[0]) <= tol;
            }
            pts.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= tol)
        }
        _ => {
            let poly = outline(e);
            let filled = e.background_color != "transparent";
            if filled && inside(&poly, p) {
                return true;
            }
            let tol = tolerance.max(e.stroke_width / 2.);
            let n = poly.len();
            (0..n).any(|i| seg_dist(p, poly[i], poly[(i + 1) % n]) <= tol)
        }
    }
}

/// Whether the rotated box of `e` lies inside the rectangle `(x0, y0, x1, y1)`.
pub fn contained_in(e: &Element, r: (f64, f64, f64, f64)) -> bool {
    let b = rotated_bounds(e);
    b.0 >= r.0 && b.1 >= r.1 && b.2 <= r.2 && b.3 <= r.3
}
