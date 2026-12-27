//! Arrows that run level and upright only, and find their way around the shapes they join.

use super::super::geom::raw_bounds;
use super::super::rough::P;
use super::super::scene::{Binding, Element, ElementKind};
use super::{DiagramState, set_linear_points};
use crate::ipc::JsonValue;

/// How far an arrow goes away from a shape before it turns.
const CLEAR: f64 = 32.;
/// What a turn costs, as a length. Few turns are better than a short way.
const TURN: f64 = 60.;

type Box4 = (f64, f64, f64, f64);

/// Left, up, right and down.
const WAYS: [P; 4] = [(-1., 0.), (0., -1.), (1., 0.), (0., 1.)];

/// One end of the way: where it is, the side it leaves the shape by, and the shape.
#[derive(Clone, Copy, Debug)]
pub(super) struct End {
    pub at: P,
    pub side: Option<usize>,
    pub shape: Option<Box4>,
}

fn axis(
    ends: [&End; 2],
    pick: fn(P) -> f64,
    low: fn(Box4) -> f64,
    high: fn(Box4) -> f64,
) -> Vec<f64> {
    let mut out: Vec<f64> = ends.iter().map(|e| pick(e.at)).collect();
    out.push((out[0] + out[1]) / 2.);
    let shapes: Vec<Box4> = ends.iter().filter_map(|e| e.shape).collect();
    if let [a, b] = shapes[..] {
        // Half way between two shapes there is the most room.
        for (left, right) in [(a, b), (b, a)] {
            if high(left) < low(right) {
                out.push((high(left) + low(right)) / 2.);
            }
        }
    }
    let mut clear = CLEAR;
    if let [a, b] = shapes[..] {
        for (left, right) in [(a, b), (b, a)] {
            let gap = low(right) - high(left);
            if gap > 0. {
                clear = clear.min((gap / 2.).max(6.));
            }
        }
    }
    for s in &shapes {
        out.extend([low(*s) - clear, high(*s) + clear]);
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    out
}

/// Whether the level or upright part from `a` to `b` runs through `s`.
fn crosses(a: P, b: P, s: Box4) -> bool {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    x1 > s.0 + 0.5 && x0 < s.2 - 0.5 && y1 > s.1 + 0.5 && y0 < s.3 - 0.5
}

/// The corners of the way from one end to the other, both included.
pub(super) fn route(from: End, to: End) -> Vec<P> {
    let xs = axis([&from, &to], |p| p.0, |s| s.0, |s| s.2);
    let ys = axis([&from, &to], |p| p.1, |s| s.1, |s| s.3);
    let middle = ((from.at.0 + to.at.0) / 2., (from.at.1 + to.at.1) / 2.);
    let index = |list: &[f64], v: f64| {
        list.iter()
            .position(|x| (x - v).abs() < 0.011)
            .unwrap_or_default()
    };
    let (w, h) = (xs.len(), ys.len());
    let start = (index(&xs, from.at.0), index(&ys, from.at.1));
    let goal = (index(&xs, to.at.0), index(&ys, to.at.1));
    let slot = |x: usize, y: usize, d: usize| (y * w + x) * 4 + d;
    let mut cost = vec![f64::MAX; w * h * 4];
    let mut back = vec![usize::MAX; w * h * 4];
    let mut done = vec![false; w * h * 4];
    // Which way the arrow may leave, and by which it may arrive.
    for d in 0..4 {
        if from.side.is_none_or(|s| s == d) {
            cost[slot(start.0, start.1, d)] = 0.;
        }
    }
    let arrives = |d: usize| to.side.is_none_or(|s| (s + 2) % 4 == d);
    let mut last = None;
    // A dozen lines each way at most: looking through all of them is quick enough.
    while let Some(at) = (0..cost.len())
        .filter(|&i| !done[i] && cost[i] < f64::MAX)
        .min_by(|&a, &b| cost[a].total_cmp(&cost[b]))
    {
        done[at] = true;
        let (x, y, d) = ((at / 4) % w, at / 4 / w, at % 4);
        if (x, y) == goal && arrives(d) {
            last = Some(at);
            break;
        }
        for (next, way) in WAYS.iter().enumerate() {
            let moving = back[at] != usize::MAX;
            if next == (d + 2) % 4 || (!moving && next != d) {
                continue;
            }
            let (nx, ny) = (x as f64 + way.0, y as f64 + way.1);
            if nx < 0. || ny < 0. || nx >= w as f64 || ny >= h as f64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            let (a, b) = ((xs[x], ys[y]), (xs[nx], ys[ny]));
            if [from.shape, to.shape]
                .iter()
                .flatten()
                .any(|s| crosses(a, b, *s))
            {
                continue;
            }
            let mut c = cost[at] + (a.0 - b.0).abs() + (a.1 - b.1).abs();
            if next != d {
                // Of equal ways the one that turns in the middle looks best.
                let off = if way.0 == 0. {
                    a.0 - middle.0
                } else {
                    a.1 - middle.1
                };
                c += TURN + off.abs() * 0.01;
            }
            let i = slot(nx, ny, next);
            if c < cost[i] {
                cost[i] = c;
                back[i] = at;
            }
        }
    }
    let mut out = Vec::new();
    while let Some(i) = last {
        out.push((xs[(i / 4) % w], ys[i / 4 / w]));
        last = Some(back[i]).filter(|&b| b != usize::MAX);
    }
    out.reverse();
    if out.len() < 2 {
        // Shapes on top of each other leave no way around: one corner joins the ends.
        out = vec![from.at, (to.at.0, from.at.1), to.at];
    }
    out.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 0.01);
    let mut i = 1;
    while i + 1 < out.len() {
        let (a, b, c) = (out[i - 1], out[i], out[i + 1]);
        let level = (a.1 - b.1).abs() < 0.01 && (b.1 - c.1).abs() < 0.01;
        let upright = (a.0 - b.0).abs() < 0.01 && (b.0 - c.0).abs() < 0.01;
        if level || upright {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    if out.len() == 1 {
        out.push(to.at);
    }
    out
}

fn fixed(e: &Element) -> impl Iterator<Item = usize> + '_ {
    e.extras
        .iter()
        .find(|(key, _)| key == "fixedSegments")
        .and_then(|(_, v)| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("index")?.as_f64().map(|i| i as usize))
        .filter(|&i| i >= 2 && i < e.points.len().saturating_sub(1))
}

// Excalidraw stores the end index and both relative points of each run the person moved.
pub(super) fn fix(e: &mut Element, index: Option<usize>) {
    use JsonValue::{Array, Number, Object};
    let point = |(x, y)| Array(vec![Number(x), Number(y)]);
    let mut indices = fixed(e).chain(index).collect::<Vec<_>>();
    indices.sort_unstable();
    indices.dedup();
    let rows = indices
        .into_iter()
        .map(|i| {
            Object(vec![
                ("index".into(), Number(i as f64)),
                ("start".into(), point(e.points[i - 1])),
                ("end".into(), point(e.points[i])),
            ])
        })
        .collect();
    e.extras.retain(|(key, _)| key != "fixedSegments");
    e.extras.push(("fixedSegments".into(), Array(rows)));
}

/// Where on the box of a shape an arrow holds on, each 0 to 1, as Excalidraw stores it.
fn held(b: &Binding) -> Option<P> {
    let (_, JsonValue::Array(v)) = b.extras.iter().find(|(k, _)| k == "fixedPoint")? else {
        return None;
    };
    Some((v.first()?.as_f64()?, v.get(1)?.as_f64()?))
}

/// The side of the shape a place on its box belongs to.
fn side_of(p: P) -> usize {
    let (x, y) = (p.0 - 0.5, p.1 - 0.5);
    match (x.abs() >= y.abs(), x >= 0., y >= 0.) {
        (true, false, _) => 0,
        (false, _, false) => 1,
        (true, true, _) => 2,
        (false, _, true) => 3,
    }
}

impl DiagramState {
    /// Remembers where on the shape the elbow arrow `id` holds on, after it was bound at `p`.
    pub(super) fn hold(&mut self, id: &str, is_end: bool, p: P) {
        let Some(shape) = self
            .scene
            .element(id)
            .filter(|e| e.elbowed)
            .and_then(|a| {
                if is_end {
                    a.end_binding.as_ref()
                } else {
                    a.start_binding.as_ref()
                }
            })
            .and_then(|b| self.scene.element(&b.element_id))
        else {
            return;
        };
        let s = raw_bounds(shape);
        let part = |v: f64, low: f64, high: f64| (v - low) / (high - low).max(1e-6);
        let side = side_of((part(p.0, s.0, s.2), part(p.1, s.1, s.3)));
        // Near the middle of a side is meant to be the middle. A round shape or a diamond meets
        // its box nowhere else.
        let straight = matches!(
            shape.kind,
            ElementKind::Rectangle | ElementKind::Image | ElementKind::Text
        );
        let along = |v: f64| {
            if !straight || (v - 0.5).abs() < 0.15 {
                0.5
            } else {
                v.clamp(0.1, 0.9)
            }
        };
        let at = match side {
            0 => (0., along(part(p.1, s.1, s.3))),
            1 => (along(part(p.0, s.0, s.2)), 0.),
            2 => (1., along(part(p.1, s.1, s.3))),
            _ => (along(part(p.0, s.0, s.2)), 1.),
        };
        let Some(e) = self.scene.element_mut(id) else {
            return;
        };
        let binding = if is_end {
            &mut e.end_binding
        } else {
            &mut e.start_binding
        };
        if let Some(b) = binding {
            b.extras.retain(|(k, _)| k != "fixedPoint" && k != "mode");
            let point = vec![JsonValue::Number(at.0), JsonValue::Number(at.1)];
            b.extras
                .push(("fixedPoint".into(), JsonValue::Array(point)));
        }
    }

    fn elbow_end(&self, e: &Element, binding: Option<&Binding>, at: P) -> End {
        let bound = binding.and_then(|b| Some((b, self.scene.element(&b.element_id)?)));
        let Some((b, shape)) = bound.filter(|(_, s)| !s.is_deleted) else {
            return End {
                at,
                side: None,
                shape: None,
            };
        };
        let s = raw_bounds(shape);
        let part = |v: f64, low: f64, high: f64| (v - low) / (high - low).max(1e-6);
        let p = held(b).unwrap_or((part(at.0, s.0, s.2), part(at.1, s.1, s.3)));
        let gap = b.gap.clamp(1., 12.) + e.stroke_width / 2.;
        let (x, y) = (
            s.0 + (s.2 - s.0) * p.0.clamp(0., 1.),
            s.1 + (s.3 - s.1) * p.1.clamp(0., 1.),
        );
        let side = side_of(p);
        let at = match side {
            0 => (s.0 - gap, y),
            1 => (x, s.1 - gap),
            2 => (s.2 + gap, y),
            _ => (x, s.3 + gap),
        };
        End {
            at,
            side: Some(side),
            shape: Some(s),
        }
    }

    /// Lets the elbow arrow `id` find its way anew. Other elements stay as they are.
    pub(super) fn reroute(&mut self, id: &str) {
        let Some(e) = self.scene.element(id).filter(|e| e.elbowed) else {
            return;
        };
        let (Some(&a), Some(&b)) = (e.points.first(), e.points.last()) else {
            return;
        };
        let from = self.elbow_end(e, e.start_binding.as_ref(), (e.x + a.0, e.y + a.1));
        let to = self.elbow_end(e, e.end_binding.as_ref(), (e.x + b.0, e.y + b.1));
        if (from.at.0 - to.at.0).hypot(from.at.1 - to.at.1) < 0.5 {
            return;
        }
        let pinned = fixed(e).next().is_some();
        let way = if pinned {
            let mut path: Vec<_> = e.points.iter().map(|p| (e.x + p.0, e.y + p.1)).collect();
            let last = path.len() - 1;
            for (tip, next, at) in [(0, 1, from.at), (last, last - 1, to.at)] {
                if path[tip].0 == path[next].0 {
                    path[next].0 = at.0;
                } else {
                    path[next].1 = at.1;
                }
                path[tip] = at;
            }
            path
        } else {
            route(from, to)
        };
        if let Some(e) = self.scene.element_mut(id) {
            e.angle = 0.;
            set_linear_points(e, &way);
            if pinned {
                fix(e, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(x: f64, y: f64) -> End {
        End {
            at: (x, y),
            side: None,
            shape: None,
        }
    }

    #[test]
    fn a_way_turns_in_the_middle_and_goes_around_the_shapes_it_joins() {
        let straight = route(free(0., 0.), free(100., 0.));
        assert_eq!(straight, [(0., 0.), (100., 0.)]);
        // From the right side of one shape to the left side of the next one, lower down.
        let a = End {
            at: (104., 50.),
            side: Some(2),
            shape: Some((0., 0., 100., 100.)),
        };
        let b = End {
            at: (296., 250.),
            side: Some(0),
            shape: Some((300., 200., 400., 300.)),
        };
        assert_eq!(
            route(a, b),
            [(104., 50.), (200., 50.), (200., 250.), (296., 250.)]
        );
        // From the left side to a shape at the right: it goes around its own shape.
        let left = End {
            at: (-4., 50.),
            side: Some(0),
            ..a
        };
        let way = route(left, b);
        assert!(
            way.len() > 3 && way[1].0 < -4. && way[1].1 == 50.,
            "{way:?}"
        );
        for w in way.windows(2) {
            assert!(w[0].0 == w[1].0 || w[0].1 == w[1].1, "{way:?}");
            assert!(!crosses(w[0], w[1], (0., 0., 100., 100.)), "{way:?}");
            assert!(!crosses(w[0], w[1], (300., 200., 400., 300.)), "{way:?}");
        }
    }
}
