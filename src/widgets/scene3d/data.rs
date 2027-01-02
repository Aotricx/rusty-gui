use super::*;
/// Failure preparing a mesh or placement.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum SceneError {
    /// Inconsistent normal or ID count.
    Length,
    /// Out of range vertex.
    Index,
    /// Nonfinite, outside ±1e30, or zero normal.
    Coordinate,
    /// Singular or unusable placement.
    Transform,
    /// No such definition.
    Missing,
    /// Preparation limit exceeded.
    Budget,
}
impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid 3D geometry ({self:?})")
    }
}
impl std::error::Error for SceneError {}
/// A segment. Coincident ends draw a point.
#[derive(Clone, Copy, Debug)]
pub struct Line3d {
    /// Stable ID.
    pub id: u32,
    /// Local positions.
    pub ends: [[f64; 3]; 2],
    /// Disable snapping at interior polyline samples.
    pub snap: [bool; 2],
}
impl Line3d {
    /// Segment with two snap points.
    pub fn new(id: u32, a: [f64; 3], b: [f64; 3]) -> Self {
        Self {
            id,
            ends: [a, b],
            snap: [true; 2],
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub lo: V,
    pub hi: V,
}
impl Bounds {
    pub fn point(p: V) -> Self {
        Self { lo: p, hi: p }
    }
    pub fn join(self, b: Self) -> Self {
        Self {
            lo: std::array::from_fn(|i| self.lo[i].min(b.lo[i])),
            hi: std::array::from_fn(|i| self.hi[i].max(b.hi[i])),
        }
    }
    pub fn center(self) -> V {
        mul(add(self.lo, self.hi), 0.5)
    }
    pub fn overlaps(self, b: Self) -> bool {
        (0..2).all(|i| self.lo[i] <= b.hi[i] && self.hi[i] >= b.lo[i])
    }
}
struct Node {
    bounds: Bounds,
    start: usize,
    end: usize,
    skip: usize,
    first_primitive: u32,
}
#[derive(Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    order: Vec<u32>,
}
impl Tree {
    // Sort small keys once, then join exact child bounds bottom up. The key
    // quantizes only the order, never the coordinates used for rejection.
    fn build(ids: impl Iterator<Item = u32> + Clone, bounds: impl Fn(u32) -> Bounds) -> Self {
        let Some(b) = ids.clone().map(&bounds).reduce(Bounds::join) else {
            return Self::default();
        };
        fn spread(mut x: u32) -> u32 {
            x = (x | x << 16) & 0x030000ff;
            x = (x | x << 8) & 0x0300f00f;
            x = (x | x << 4) & 0x030c30c3;
            (x | x << 2) & 0x09249249
        }
        let scale = sub(b.hi, b.lo).map(|d| if d > 0. { 1023. / d } else { 0. });
        let mut keys: Vec<_> = ids
            .map(|id| {
                let p = sub(bounds(id).center(), b.lo);
                let [x, y, z] =
                    std::array::from_fn(|i| spread(((p[i] * scale[i]) as u32).min(1023)));
                (u64::from(x | y << 1 | z << 2) << 32) | u64::from(id)
            })
            .collect();
        keys.sort_unstable();
        let order = keys.iter().map(|&k| k as u32).collect::<Vec<_>>();
        let mut tree = Self {
            nodes: Vec::with_capacity(order.len().div_ceil(8) * 2),
            order,
        };
        fn split(
            tree: &mut Tree,
            keys: &[u64],
            start: usize,
            bounds: &impl Fn(u32) -> Bounds,
        ) -> usize {
            let i = tree.nodes.len();
            let first = keys[0] as u32;
            tree.nodes.push(Node {
                bounds: Bounds::point([0.; 3]),
                start,
                end: start,
                skip: i + 1,
                first_primitive: first,
            });
            if keys.len() <= 8 {
                let n = &mut tree.nodes[i];
                n.bounds = bounds(first);
                for &k in &keys[1..] {
                    n.bounds = n.bounds.join(bounds(k as u32));
                    n.first_primitive = n.first_primitive.min(k as u32);
                }
                n.end = start + keys.len();
            } else {
                let diff = (keys[0] ^ keys[keys.len() - 1]) >> 32;
                let mid = if diff == 0 {
                    keys.len() / 2
                } else {
                    let bit = 1u64 << (95 - diff.leading_zeros());
                    keys.partition_point(|k| k & bit == 0)
                };
                let l = split(tree, &keys[..mid], start, bounds);
                let r = split(tree, &keys[mid..], start + mid, bounds);
                tree.nodes[i].bounds = tree.nodes[l].bounds.join(tree.nodes[r].bounds);
                tree.nodes[i].first_primitive = tree.nodes[l]
                    .first_primitive
                    .min(tree.nodes[r].first_primitive);
                tree.nodes[i].skip = tree.nodes.len();
            }
            i
        }
        split(&mut tree, &keys, 0, &bounds);
        tree
    }
    pub fn bounds(&self) -> Option<Bounds> {
        self.nodes.first().map(|n| n.bounds)
    }
    // Preorder escape offsets skip a whole subtree on a miss.
    pub fn visit(&self, map: Transform3d, area: Bounds, before: u64, mut f: impl FnMut(u32)) {
        let mut i = 0;
        while let Some(n) = self.nodes.get(i) {
            if u64::from(n.first_primitive) >= before || !map.bounds(n.bounds).overlaps(area) {
                i = n.skip;
                continue;
            }
            for &k in &self.order[n.start..n.end] {
                if u64::from(k) < before {
                    f(k)
                }
            }
            i += 1;
        }
    }
}
/// Immutable geometry with a local hierarchy. Can be prepared off the event thread.
pub struct Mesh3d {
    pub(super) positions: Vec<V>,
    pub(super) normals: Vec<V>,
    pub(super) triangles: Vec<[u32; 3]>,
    pub(super) cap_start: usize,
    pub(super) ids: Vec<u32>,
    pub(super) lines: Vec<Line3d>,
    // Draw-only section boundary. Never part of the pick tree or object list.
    pub(super) contour: Vec<[V; 2]>,
    pub(super) tree: Tree,
    pub(super) objects: BTreeSet<(Kind3d, u32)>,
    #[cfg(target_arch = "wasm32")]
    pub(super) generation: WidgetId,
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub(super) life: Arc<()>,
}
impl Mesh3d {
    // Draw the contour first so coincident explicit edges keep their selection tint.
    pub(super) fn strokes(&self) -> impl Iterator<Item = ([V; 2], Option<&Line3d>)> {
        self.contour
            .iter()
            .map(|&ends| (ends, None))
            .chain(self.lines.iter().map(|line| (line.ends, Some(line))))
    }
    pub(super) fn stroke_count(&self) -> usize {
        self.contour.len() + self.lines.len()
    }

    /// Validate up to one million triangles and segments combined.
    pub fn new(
        positions: Vec<V>,
        normals: Vec<V>,
        triangles: Vec<[u32; 3]>,
        ids: Vec<u32>,
        lines: Vec<Line3d>,
    ) -> Result<Self, SceneError> {
        Self::with_budget(positions, normals, triangles, ids, lines, 1_000_000)
    }
    /// Set a preparation budget in primitives with up to three vertices per primitive.
    pub fn with_budget(
        positions: Vec<V>,
        mut normals: Vec<V>,
        triangles: Vec<[u32; 3]>,
        ids: Vec<u32>,
        lines: Vec<Line3d>,
        limit: usize,
    ) -> Result<Self, SceneError> {
        if positions.len() != normals.len() || triangles.len() != ids.len() {
            return Err(SceneError::Length);
        }
        let count = triangles.len().saturating_add(lines.len());
        if count > limit.min(u32::MAX as usize) || positions.len() > limit.saturating_mul(3) {
            return Err(SceneError::Budget);
        }
        if positions.iter().any(|&p| !valid(p))
            || lines.iter().any(|l| !l.ends.into_iter().all(valid))
        {
            return Err(SceneError::Coordinate);
        }
        for n in &mut normals {
            if !valid(*n) {
                return Err(SceneError::Coordinate);
            }
            *n = unit(*n);
            if *n == [0.; 3] {
                return Err(SceneError::Coordinate);
            }
        }
        if triangles
            .iter()
            .flatten()
            .any(|&i| i as usize >= positions.len())
        {
            return Err(SceneError::Index);
        }
        let mut objects = BTreeSet::new();
        let mut prev = None;
        for o in ids
            .iter()
            .map(|&id| (Kind3d::Face, id))
            .chain(lines.iter().map(|l| (l.kind(), l.id)))
        {
            if prev != Some(o) {
                objects.insert(o);
                prev = Some(o);
            }
        }
        let tree = Tree::build(0..count as u32, |k| {
            if let Some(t) = triangles.get(k as usize) {
                let [a, b, c] = t.map(|i| Bounds::point(positions[i as usize]));
                a.join(b).join(c)
            } else {
                let l = lines[k as usize - triangles.len()];
                Bounds::point(l.ends[0]).join(Bounds::point(l.ends[1]))
            }
        });
        Ok(Self {
            positions,
            normals,
            triangles,
            cap_start: ids.len(),
            ids,
            lines,
            contour: Vec::new(),
            objects,
            tree,
            #[cfg(target_arch = "wasm32")]
            generation: WidgetId::next(),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            life: Arc::new(()),
        })
    }
}
impl Line3d {
    pub(super) fn kind(self) -> Kind3d {
        if self.ends[0] == self.ends[1] {
            Kind3d::Point
        } else {
            Kind3d::Edge
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Instance {
    pub mesh: u32,
    pub placement: Transform3d,
}
impl Scene3d {
    /// Replace one definition. First install creates a same-key identity instance if free.
    pub fn set_mesh(&mut self, key: u32, mesh: Mesh3d) {
        if self.meshes.insert(key, mesh).is_none() {
            self.instances.entry(key).or_insert(Instance {
                mesh: key,
                placement: Transform3d::default(),
            });
        }
        self.rebuild();
    }
    /// Install or reposition one instance.
    pub fn set_instance(
        &mut self,
        key: u32,
        mesh: u32,
        placement: Transform3d,
    ) -> Result<(), SceneError> {
        if !self.meshes.contains_key(&mesh) {
            return Err(SceneError::Missing);
        }
        self.instances.insert(key, Instance { mesh, placement });
        self.rebuild();
        Ok(())
    }
    /// Remove a placement only.
    pub fn remove_instance(&mut self, key: u32) {
        self.instances.remove(&key);
        self.rebuild()
    }
    /// Remove a definition and all its placements.
    pub fn remove_mesh(&mut self, key: u32) {
        self.instances.retain(|_, i| i.mesh != key);
        self.meshes.remove(&key);
        self.rebuild()
    }
    fn rebuild(&mut self) {
        self.colors.retain(|id, _| self.instances.contains_key(id));
        self.materials
            .retain(|id, _| self.instances.contains_key(id));
        if let Err(e) = self.set_cut(self.plane) {
            self.section_error = Some(e);
            self.sections.clear();
            self.tree = Tree::default();
            self.selected.clear();
            self.hover = None;
            self.last_pick = None;
            self.invalidate();
        }
    }
    pub(super) fn reindex(&mut self) {
        self.tree = Tree::build(
            self.instances
                .keys()
                .copied()
                .filter(|&k| self.geometry(k).tree.bounds().is_some()),
            |k| {
                self.instances[&k].placement.bounds(
                    self.geometry(k)
                        .tree
                        .bounds()
                        .unwrap_or(Bounds::point([0.; 3])),
                )
            },
        );
        let mut selection = std::mem::take(&mut self.selected);
        selection.retain(|t| self.exists(*t));
        self.selected = selection;
        self.last_pick = None;
        self.hover = None;
        self.drag = None;
        self.invalidate();
    }
    pub(super) fn exists(&self, t: Target3d) -> bool {
        self.section_error.is_none()
            && self.instances.contains_key(&t.instance)
            && self.geometry(t.instance).objects.contains(&(t.kind, t.id))
    }
    /// Selectable objects in stable instance, kind and ID order.
    pub fn objects(&self) -> impl DoubleEndedIterator<Item = Target3d> + '_ {
        self.instances
            .keys()
            .filter(|_| self.section_error.is_none())
            .flat_map(|&instance| {
                self.geometry(instance)
                    .objects
                    .iter()
                    .map(move |&(kind, id)| Target3d { instance, kind, id })
            })
    }
}
