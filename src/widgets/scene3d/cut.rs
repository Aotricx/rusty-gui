//! Section once in object space. Queries, all drawing paths and the accessible
//! object list use the same retained triangles, including the section surface.
use super::*;

/// World plane. The normal points into the half-space to discard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane3d {
    point: V,
    normal: V,
}
impl Plane3d {
    /// Define a section by a point on the plane and an outward normal.
    pub fn new(point: V, normal: V) -> Result<Self, SceneError> {
        if !valid(point) || !valid(normal) || unit(normal) == [0.; 3] {
            return Err(SceneError::Coordinate);
        }
        Ok(Self {
            point,
            normal: unit(normal),
        })
    }
    /// Signed distance, positive on the discarded side.
    pub fn distance(self, p: V) -> f64 {
        dot(self.normal, sub(p, self.point))
    }
}

impl Scene3d {
    /// Active section plane, if any.
    pub fn cut(&self) -> Option<Plane3d> {
        self.plane
    }
    /// Clip all placements and close solid contours by even-odd fill.
    /// An error leaves the previous view intact.
    pub fn set_cut(&mut self, plane: Option<Plane3d>) -> Result<(), SceneError> {
        let mut sections = BTreeMap::new();
        if let Some(p) = plane {
            for (&id, &i) in &self.instances {
                if let Some(mesh) =
                    self.meshes[&i.mesh].section(i.placement, p, self.section_limit)?
                {
                    sections.insert(id, mesh);
                }
            }
        }
        self.sections = sections;
        self.plane = plane;
        self.section_error = None;
        self.reindex();
        Ok(())
    }
    /// Maximum output triangles and lines for a section of one placement.
    /// Defaults to two million. Applies when the next section is prepared.
    pub fn set_section_budget(&mut self, limit: usize) {
        self.section_limit = limit;
    }
    /// Preparation failure after changing a placement while a cut was active.
    /// A failed update hides the scene until a successful rebuild.
    pub fn section_error(&self) -> Option<SceneError> {
        self.section_error
    }
    pub(super) fn geometry(&self, id: u32) -> &Mesh3d {
        self.sections
            .get(&id)
            .unwrap_or_else(|| &self.meshes[&self.instances[&id].mesh])
    }
}

fn key(p: V) -> [u64; 3] {
    p.map(|x| if x == 0. { 0 } else { x.to_bits() })
}

type Vertex = (V, V);
fn intersection(a: Vertex, b: Vertex, da: f64, db: f64) -> Vertex {
    // Use the same direction on both sides of a shared edge.
    if da > db {
        return intersection(b, a, db, da);
    }
    if da == 0. {
        return a;
    }
    if db == 0. {
        return b;
    }
    let t = da / (da - db);
    let lerp = |x, y| add(x, mul(sub(y, x), t));
    let n = unit(lerp(a.1, b.1));
    (lerp(a.0, b.0), if n == [0.; 3] { a.1 } else { n })
}

#[derive(Default)]
struct Output {
    positions: Vec<V>,
    normals: Vec<V>,
    triangles: Vec<[u32; 3]>,
    ids: Vec<u32>,
    lines: Vec<Line3d>,
    limit: usize,
}
impl Output {
    fn face(&mut self, tri: [Vertex; 3], id: u32) -> Result<(), SceneError> {
        if self.ids.len() + self.lines.len() >= self.limit
            || self.positions.len() > u32::MAX as usize - 3
        {
            return Err(SceneError::Budget);
        }
        let i = self.positions.len() as u32;
        self.positions.extend(tri.map(|v| v.0));
        self.normals.extend(tri.map(|v| v.1));
        self.triangles.push([i, i + 1, i + 2]);
        self.ids.push(id);
        Ok(())
    }

    // Sweep contour endpoints in the plane. Consecutive crossings bound a
    // filled trapezoid. Nested loops (including through holes) alternate
    // automatically, without having to bridge them into one polygon.
    fn cap(&mut self, normal: V, mut segments: Vec<[V; 2]>) -> Result<Vec<[V; 2]>, SceneError> {
        let u = unit(cross(normal, if normal[2].abs() < 0.9 { Z } else { Y }));
        let v = cross(normal, u);
        // Peel dangling chains before pairing crossings. Two unrelated open
        // sheets must never create a pickable surface between them.
        let mut ends = BTreeMap::<_, (usize, usize)>::new();
        for (i, pair) in segments.iter().enumerate() {
            for p in pair {
                let e = ends.entry(key(*p)).or_default();
                e.0 += 1;
                e.1 ^= i;
            }
        }
        let mut loose: Vec<_> = ends.values().filter(|e| e.0 == 1).map(|e| e.1).collect();
        let mut open = vec![false; segments.len()];
        while let Some(i) = loose.pop() {
            if std::mem::replace(&mut open[i], true) {
                continue;
            }
            for p in segments[i] {
                if let Some(e) = ends.get_mut(&key(p)) {
                    e.0 -= 1;
                    e.1 ^= i;
                    if e.0 == 1 {
                        loose.push(e.1);
                    }
                }
            }
        }
        drop(ends);
        let mut dangling = open.into_iter();
        segments.retain(|_| dangling.next() == Some(false));
        // Keep the original intersections, including edges parallel to the
        // sweep. Trapezoid seams are triangulation details, never strokes.
        let mut events = Vec::new();
        for (i, [a, b]) in segments.iter().enumerate() {
            let (x, y) = (dot(*a, v), dot(*b, v));
            if x != y {
                events.push((x.min(y), true, i));
                events.push((x.max(y), false, i));
            }
        }
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut active = BTreeSet::new();
        let mut pairs = Vec::new();
        let mut work = self.limit.saturating_mul(4);
        for w in events.windows(2) {
            let (y, start, i) = w[0];
            if start {
                active.insert(i);
            } else {
                active.remove(&i);
            }
            let end = w[1].0;
            if y == end || active.len() % 2 != 0 {
                continue;
            }
            work = work.checked_sub(active.len()).ok_or(SceneError::Budget)?;
            pairs.clear();
            for &j in &active {
                let [a, b] = segments[j];
                let lo = dot(a, v);
                let hi = dot(b, v);
                let at = |h| {
                    if h == lo {
                        a
                    } else if h == hi {
                        b
                    } else {
                        add(a, mul(sub(b, a), (h - lo) / (hi - lo)))
                    }
                };
                let (p, q) = (at(y), at(end));
                pairs.push((dot(add(p, q), u), p, q));
            }
            pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for pair in pairs.chunks_exact(2) {
                let (_, a, d) = pair[0];
                let (_, b, c) = pair[1];
                if a != b {
                    self.face([a, b, c].map(|p| (p, normal)), 0)?;
                }
                if c != d {
                    self.face([a, c, d].map(|p| (p, normal)), 0)?;
                }
            }
        }
        Ok(segments)
    }
}

impl Mesh3d {
    pub(super) fn face_kind(&self, k: usize) -> Kind3d {
        if k >= self.cap_start {
            Kind3d::Cap
        } else {
            Kind3d::Face
        }
    }
    fn section(
        &self,
        t: Transform3d,
        plane: Plane3d,
        limit: usize,
    ) -> Result<Option<Mesh3d>, SceneError> {
        let Some(b) = self.tree.bounds() else {
            return Ok(None);
        };
        let n = std::array::from_fn(|j| dot(t.rows.map(|r| r[j]), plane.normal));
        let dist = |p| plane.distance(t.point(p));
        let span = dot(n.map(f64::abs), mul(sub(b.hi, b.lo), 0.5));
        if dist(b.center()) + span <= 0. {
            return Ok(None);
        }
        let mut out = Output {
            limit,
            ..Default::default()
        };
        let mut segments = Vec::new();
        let mut on_plane = BTreeMap::new();
        for &line in &self.lines {
            let mut l = line;
            let [a, b] = l.ends.map(dist);
            if a > 0. && b > 0. {
                continue;
            }
            if a > 0. || b > 0. {
                let j = usize::from(b > 0.);
                l.ends[j] = intersection((l.ends[0], X), (l.ends[1], X), a, b).0;
                l.snap[j] = false;
                if l.ends[0] == l.ends[1] {
                    continue;
                }
            }
            if out.lines.len() >= limit {
                return Err(SceneError::Budget);
            }
            out.lines.push(l);
        }
        for (tri, &id) in self.triangles.iter().zip(&self.ids) {
            let vertices = tri.map(|i| (self.positions[i as usize], self.normals[i as usize]));
            let ds = vertices.map(|v| dist(v.0));
            if ds.iter().all(|&d| d <= 0.) {
                out.face(vertices, id)?;
                continue;
            }
            if ds.iter().all(|&d| d > 0.) {
                continue;
            }
            let mut poly = [vertices[0]; 4];
            let mut count = 0;
            let mut cut = [[0.; 3]; 2];
            let mut crossings = 0;
            for j in 0..3 {
                let k = (j + 1) % 3;
                if ds[j] <= 0. {
                    poly[count] = vertices[j];
                    count += 1;
                }
                if (ds[j] > 0.) != (ds[k] > 0.) {
                    let q = intersection(vertices[j], vertices[k], ds[j], ds[k]);
                    cut[crossings] = q.0;
                    crossings += 1;
                    if ds[j] != 0. && ds[k] != 0. {
                        poly[count] = q;
                        count += 1;
                    }
                }
            }
            if cut[0] != cut[1] {
                if count == 2 {
                    // The plane contains a whole mesh edge. Two discarded
                    // neighbours only touch the plane, so their strokes cancel.
                    let mut edge = cut.map(key);
                    edge.sort_unstable();
                    if on_plane.remove(&edge).is_none() {
                        on_plane.insert(edge, cut);
                    }
                } else {
                    segments.push(cut);
                }
            }
            for j in 2..count {
                out.face([poly[0], poly[j - 1], poly[j]], id)?;
            }
        }
        let cap_start = out.ids.len();
        segments.extend(on_plane.into_values());
        let contour = out.cap(unit(n), segments)?;
        let remaining = limit.checked_sub(contour.len()).ok_or(SceneError::Budget)?;
        let mut mesh = Self::with_budget(
            out.positions,
            out.normals,
            out.triangles,
            out.ids,
            out.lines,
            remaining,
        )?;
        mesh.cap_start = cap_start;
        if cap_start < mesh.ids.len() {
            mesh.contour = contour;
            if !mesh.ids[..cap_start].contains(&0) {
                mesh.objects.remove(&(Kind3d::Face, 0));
            }
            mesh.objects.insert((Kind3d::Cap, 0));
        }
        Ok(Some(mesh))
    }
}
