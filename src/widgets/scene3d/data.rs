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
    pub fn build(mut items: Vec<(Bounds, u32)>) -> Self {
        fn split(tree: &mut Tree, items: &mut [(Bounds, u32)]) {
            let Some(b) = items.iter().map(|p| p.0).reduce(Bounds::join) else {
                return;
            };
            let i = tree.nodes.len();
            tree.nodes.push(Node {
                bounds: b,
                start: tree.order.len(),
                end: tree.order.len(),
                skip: i + 1,
                first_primitive: items.iter().map(|x| x.1).min().unwrap_or(u32::MAX),
            });
            if items.len() <= 8 {
                tree.order.extend(items.iter().map(|v| v.1));
                tree.nodes[i].end = tree.order.len();
            } else {
                let d = sub(b.hi, b.lo);
                let axis = if d[0] >= d[1].max(d[2]) {
                    0
                } else if d[1] > d[2] {
                    1
                } else {
                    2
                };
                let mid = items.len() / 2;
                items.select_nth_unstable_by(mid, |a, b| {
                    a.0.center()[axis].total_cmp(&b.0.center()[axis])
                });
                let (l, r) = items.split_at_mut(mid);
                split(tree, l);
                split(tree, r);
                tree.nodes[i].skip = tree.nodes.len();
            }
        }
        let mut tree = Self::default();
        split(&mut tree, &mut items);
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
    pub(super) tree: Tree,
    pub(super) objects: BTreeSet<(Kind3d, u32)>,
    #[cfg(target_arch = "wasm32")]
    pub(super) generation: WidgetId,
}
impl Mesh3d {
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
        let mut items = Vec::new();
        items
            .try_reserve_exact(count)
            .map_err(|_| SceneError::Budget)?;
        let mut objects = BTreeSet::new();
        for (i, t) in triangles.iter().enumerate() {
            let [a, b, c] = t.map(|k| Bounds::point(positions[k as usize]));
            items.push((a.join(b).join(c), i as u32));
            objects.insert((Kind3d::Face, ids[i]));
        }
        for (i, l) in lines.iter().enumerate() {
            items.push((
                Bounds::point(l.ends[0]).join(Bounds::point(l.ends[1])),
                (triangles.len() + i) as u32,
            ));
            objects.insert((l.kind(), l.id));
        }
        Ok(Self {
            positions,
            normals,
            triangles,
            cap_start: ids.len(),
            ids,
            lines,
            objects,
            tree: Tree::build(items),
            #[cfg(target_arch = "wasm32")]
            generation: WidgetId::next(),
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
                .iter()
                .filter_map(|(&k, i)| {
                    Some((i.placement.bounds(self.geometry(k).tree.bounds()?), k))
                })
                .collect(),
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
