use super::*;
/// Primitive type in snap priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind3d {
    /// Explicit point or endpoint snap.
    Point,
    /// Line segment.
    Edge,
    /// Triangle group.
    Face,
    /// Section surface. One per clipped solid placement, ID zero.
    Cap,
}
/// Stable object identity. IDs may repeat across instances and kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target3d {
    /// Instance key.
    pub instance: u32,
    /// Object type.
    pub kind: Kind3d,
    /// Caller supplied ID.
    pub id: u32,
}
/// Result of a screen-space query.
#[derive(Clone, Copy, Debug)]
pub struct Pick3d {
    /// The owning object, including for endpoint snaps.
    pub target: Target3d,
    /// What the pointer snapped to.
    pub kind: Kind3d,
    /// World intersection.
    pub point: [f64; 3],
    /// Interpolated world normal, zero for lines and points.
    pub normal: [f64; 3],
    /// Signed world depth from the target plane.
    pub depth: f64,
    /// Logical snap distance.
    pub distance: f64,
    /// In front of opaque geometry.
    pub visible: bool,
}
/// Projected anchor in window coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Projection3d {
    /// Logical pixels.
    pub screen: Point,
    /// Signed distance behind the target plane.
    pub depth: f64,
    /// Inside the viewport and unoccluded.
    pub visible: bool,
}
pub(super) fn edge(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub(super) fn weights([a, b, c]: [V; 3], p: V) -> Option<V> {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(p, a));
    let d = edge(u, v);
    if d == 0. {
        return None;
    }
    let (s, t) = (edge(w, v) / d, edge(u, w) / d);
    let q = [1. - s - t, s, t];
    q.iter().all(|&x| x >= -1e-10).then_some(q)
}
fn blend([a, b, c]: [V; 3], w: V) -> V {
    add(add(mul(a, w[0]), mul(b, w[1])), mul(c, w[2]))
}
pub(super) fn pixel(p: Point) -> V {
    [p.x.into(), p.y.into(), 0.]
}
fn segment(a: V, b: V, area: Bounds) -> bool {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d == 0. {
            if a[i] < area.lo[i] || a[i] > area.hi[i] {
                return false;
            }
        } else {
            let u = (area.lo[i] - a[i]) / d;
            let v = (area.hi[i] - a[i]) / d;
            lo = lo.max(u.min(v));
            hi = hi.min(u.max(v))
        }
    }
    lo <= hi
}
impl Scene3d {
    fn query(
        &self,
        area: Bounds,
        faces_only: bool,
        mut f: impl FnMut(u32, &Mesh3d, Transform3d, Transform3d, usize),
    ) {
        let map = self.camera.map(self.rect);
        self.tree.visit(map, area, u64::MAX, |instance| {
            let i = self.instances[&instance];
            let mesh = self.geometry(instance);
            let m = map.after(i.placement);
            mesh.tree.visit(
                m,
                area,
                if faces_only {
                    mesh.ids.len() as u64
                } else {
                    u64::MAX
                },
                |k| f(instance, mesh, i.placement, m, k as usize),
            );
        })
    }
    fn front(&self, p: V) -> f64 {
        let mut closest = f64::INFINITY;
        self.query(Bounds::point(p), true, |instance, mesh, _, m, k| {
            if self.material(instance) != Material3d::Solid {
                return;
            }
            if let Some(t) = mesh.triangles.get(k) {
                let tri = t.map(|i| m.point(mesh.positions[i as usize]));
                if let Some(w) = weights(tri, p) {
                    closest = closest.min(dot(w, tri.map(|v| v[2])))
                }
            }
        });
        closest
    }
    fn exposed(&self, p: V) -> bool {
        p[2] <= self.front(p) + self.camera.height * 1e-7
    }
    /// Project without reading pixels from the graphics device.
    pub fn project(&self, point: [f64; 3]) -> Projection3d {
        let p = self.camera.map(self.rect).point(point);
        let screen = Point::new(p[0] as f32, p[1] as f32);
        Projection3d {
            screen,
            depth: p[2],
            visible: self.plane.is_none_or(|p| p.distance(point) <= 0.)
                && self.rect.contains_half_open(screen)
                && self.exposed(p),
        }
    }
    /// Visible points and edges within 6 logical pixels (12 for touch), then
    /// faces. Obscured objects follow in depth order. One result per target.
    pub fn pick(&self, pos: Point, touch: bool) -> Vec<Pick3d> {
        let mut hits = Vec::new();
        if !self.rect.contains_half_open(pos) {
            return hits;
        }
        let p = pixel(pos);
        let radius = if touch { 12. } else { 6. };
        self.query(
            Bounds {
                lo: sub(p, [radius; 3]),
                hi: add(p, [radius; 3]),
            },
            !self.edges,
            |instance, mesh, t, m, k| {
                if let Some(tri) = mesh.triangles.get(k) {
                    let a = tri.map(|i| mesh.positions[i as usize]);
                    let projected = a.map(|v| m.point(v));
                    if let Some(w) = weights(projected, p) {
                        let normal = unit(
                            t.normals()
                                .linear(blend(tri.map(|i| mesh.normals[i as usize]), w)),
                        );
                        hits.push(Pick3d {
                            target: Target3d {
                                instance,
                                kind: mesh.face_kind(k),
                                id: mesh.ids[k],
                            },
                            kind: mesh.face_kind(k),
                            point: t.point(blend(a, w)),
                            normal,
                            depth: dot(projected.map(|v| v[2]), w),
                            distance: 0.,
                            visible: false,
                        });
                    }
                } else if self.edges {
                    let line = mesh.lines[k - mesh.ids.len()];
                    let [a, b] = line.ends.map(|v| m.point(v));
                    let d = sub(b, a);
                    let l = d[0] * d[0] + d[1] * d[1];
                    let s = if l > 0. {
                        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0., 1.)
                    } else if a[2] < b[2] {
                        0.
                    } else {
                        1.
                    };
                    for (u, kind, enabled) in [
                        (0., Kind3d::Point, line.snap[0]),
                        (1., Kind3d::Point, line.snap[1]),
                        (s, line.kind(), true),
                    ] {
                        let q = add(a, mul(d, u));
                        let distance = (p[0] - q[0]).hypot(p[1] - q[1]);
                        if enabled && distance <= radius {
                            hits.push(Pick3d {
                                target: Target3d {
                                    instance,
                                    kind: line.kind(),
                                    id: line.id,
                                },
                                kind,
                                point: t.point(add(
                                    line.ends[0],
                                    mul(sub(line.ends[1], line.ends[0]), u),
                                )),
                                normal: [0.; 3],
                                depth: q[2],
                                distance,
                                visible: false,
                            })
                        }
                    }
                }
            },
        );
        let nearest = hits
            .iter()
            .filter(|h| {
                h.kind >= Kind3d::Face && self.material(h.target.instance) == Material3d::Solid
            })
            .map(|h| h.depth)
            .fold(f64::INFINITY, f64::min);
        for h in &mut hits {
            h.visible = if h.kind >= Kind3d::Face {
                h.depth <= nearest + self.camera.height * 1e-7
            } else {
                self.project(h.point).visible
            }
        }
        hits.sort_by(|a, b| {
            b.visible
                .cmp(&a.visible)
                .then_with(|| {
                    if a.visible {
                        a.kind.cmp(&b.kind).then(a.distance.total_cmp(&b.distance))
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then(a.depth.total_cmp(&b.depth))
                .then(a.target.cmp(&b.target))
        });
        let mut seen = BTreeSet::new();
        hits.retain(|h| seen.insert(h.target));
        hits
    }
    /// Through selection. Crossing accepts intersections, a window must
    /// contain every primitive sharing the target ID.
    pub fn region(&self, r: Rect, crossing: bool) -> BTreeSet<Target3d> {
        let mut set = BTreeSet::new();
        let mut outside = BTreeSet::new();
        if r.is_empty() {
            return set;
        }
        let area = Bounds {
            lo: [r.x.into(), r.y.into(), 0.],
            hi: [r.right().into(), r.bottom().into(), 0.],
        };
        let query = if crossing {
            area
        } else {
            Bounds {
                lo: [f64::NEG_INFINITY; 3],
                hi: [f64::INFINITY; 3],
            }
        };
        self.query(query, !self.edges, |instance, mesh, _, m, k| {
            let (kind, id, tri) = if let Some(t) = mesh.triangles.get(k) {
                (
                    mesh.face_kind(k),
                    mesh.ids[k],
                    t.map(|i| m.point(mesh.positions[i as usize])),
                )
            } else if self.edges {
                let l = mesh.lines[k - mesh.ids.len()];
                let [a, b] = l.ends.map(|p| m.point(p));
                (l.kind(), l.id, [a, b, a])
            } else {
                return;
            };
            let key = Target3d { instance, kind, id };
            let [a, b, c] = tri;
            if tri.iter().all(|&p| area.overlaps(Bounds::point(p)))
                || crossing
                    && (segment(a, b, area)
                        || segment(b, c, area)
                        || segment(c, a, area)
                        || weights(tri, area.lo).is_some())
            {
                set.insert(key);
            } else {
                outside.insert(key);
            }
        });
        if !crossing {
            set.retain(|k| !outside.contains(k))
        }
        set
    }
}
