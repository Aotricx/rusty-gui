//! Common native batches, relative positions and draw order. Only the window
//! paint scope and explicit offscreen calls can opt into device drawing.
use super::*;
use render::Style;
use std::cell::Cell;
thread_local! {static LIVE:Cell<bool>=const{Cell::new(false)};}
pub(crate) struct Scope(bool);
impl Drop for Scope {
    fn drop(&mut self) {
        LIVE.set(self.0);
    }
}
pub(crate) fn window(enabled: bool) -> Scope {
    Scope(LIVE.replace(enabled))
}
pub(super) fn active() -> bool {
    LIVE.get()
}

pub(crate) type Uniforms = [[f32; 4]; 20];
pub(crate) struct Batch<'a> {
    pub mesh: Option<&'a Mesh3d>,
    pub grid: &'a [[V; 2]],
    pub origin: V,
    pub uniforms: Uniforms,
    pub flags: Vec<u8>,
    pub faces: usize,
    pub lines: usize,
    pub preview: bool,
}
impl Batch<'_> {
    pub fn key(&self) -> Option<&Arc<()>> {
        self.mesh.map(|m| &m.life)
    }
    pub fn vertices(&self) -> Option<Vec<[f32; 6]>> {
        let mut data = Vec::new();
        data.try_reserve_exact(self.faces + self.lines).ok()?;
        let pair = |[x, y, z]: V, [a, b, c]: V| [x, y, z, a, b, c].map(|x| x as f32);
        if let Some(m) = self.mesh {
            for &k in m.triangles.iter().flatten() {
                let k = k as usize;
                data.push(pair(sub(m.positions[k], self.origin), m.normals[k]));
            }
            for l in &m.lines {
                let [a, b] = l.ends.map(|v| sub(v, self.origin));
                data.push(pair(a, b));
            }
        } else {
            for &[a, b] in self.grid {
                data.push(pair(a, b));
            }
        }
        data.iter().flatten().all(|x| x.is_finite()).then_some(data)
    }
}
pub(crate) struct Frame<'a> {
    pub size: (u32, u32),
    pub background: Color,
    pub batches: Vec<Batch<'a>>,
    pub hidden: bool,
    pub edges: bool,
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum Pass {
    Grid,
    Surface,
    Depth,
    Blend,
    Hidden,
    Edge,
}
impl Pass {
    pub fn code(self) -> f32 {
        match self {
            Self::Grid => 1.,
            Self::Edge => 2.,
            Self::Hidden => 3.,
            _ => 0.,
        }
    }
    pub fn line(self) -> bool {
        self.code() != 0.
    }
}
impl Frame<'_> {
    pub fn draw(&self, mut draw: impl FnMut(usize, Pass) -> Option<()>) -> Option<()> {
        for (j, b) in self.batches.iter().enumerate() {
            if b.mesh.is_none() {
                draw(j, Pass::Grid)?
            } else if b.faces != 0 {
                if b.preview {
                    draw(j, Pass::Depth)?;
                    draw(j, Pass::Blend)?;
                } else {
                    draw(j, Pass::Surface)?;
                }
            }
        }
        if self.edges {
            for pass in [Pass::Hidden, Pass::Edge] {
                if !self.hidden && pass == Pass::Hidden {
                    continue;
                }
                for (j, b) in self.batches.iter().enumerate() {
                    if b.mesh.is_some() && b.lines != 0 {
                        draw(j, pass)?;
                    }
                }
            }
        }
        Some(())
    }
}
impl Scene3d {
    pub(super) fn native(&self, s: &Style) -> Option<(Backend3d, ImageData)> {
        let bounds = s.map.bounds(self.tree.bounds()?);
        let center = bounds.center()[2];
        let depth = ((bounds.hi[2] - bounds.lo[2]) * 0.51).max(s.bias * 4.);
        let mut u = [[0.; 4]; 20];
        u[0] = [s.w as f32, s.h as f32, s.width as f32, s.dash as f32];
        let [x, y, z] = s.light;
        u[1] = [x, y, z, s.bias / depth].map(|x| x as f32);
        for (slot, c) in u[2..].iter_mut().zip(s.colors) {
            *slot = [c.r, c.g, c.b, 255].map(|x| f32::from(x) / 255.);
        }
        let mut batches = vec![];
        if !s.grid.is_empty() {
            batches.push(Batch {
                mesh: None,
                grid: &s.grid,
                uniforms: u,
                origin: [0.; 3],
                flags: vec![],
                faces: 0,
                lines: s.grid.len(),
                preview: false,
            });
        }
        for id in self.draw_order(s) {
            let mesh = self.geometry(id);
            let Some(b) = mesh.tree.bounds() else {
                continue;
            };
            let t = self.instances[&id].placement;
            let mut m = s.map.after(t);
            if !m.bounds(b).overlaps(Bounds {
                lo: [0.; 3],
                hi: [s.w as f64, s.h as f64, 0.],
            }) {
                continue;
            }
            let origin = b.center();
            m.offset = m.point(origin);
            m.offset[2] = (m.offset[2] - center) / depth;
            m.rows[2] = mul(m.rows[2], 1. / depth);
            for (j, [x, y, z]) in m.rows.into_iter().enumerate() {
                u[13 + j] = [x, y, z, m.offset[j]].map(|x| x as f32);
                let [a, b, c] = t.normals().rows[j];
                u[16 + j] = [a, b, c, 0.].map(|x| x as f32);
            }
            let material = self.material(id);
            let faces = mesh.ids.len().checked_mul(3)?;
            let lines = mesh.lines.len();
            let mut flags = vec![];
            if self
                .hover
                .iter()
                .chain(&self.selected)
                .any(|t| t.instance == id)
            {
                flags.try_reserve_exact(faces + lines).ok()?;
                for (k, &key) in mesh.ids.iter().enumerate() {
                    flags.extend(
                        [self.state(Target3d {
                            instance: id,
                            kind: mesh.face_kind(k),
                            id: key,
                        }) as u8; 3],
                    );
                }
                for l in &mesh.lines {
                    flags.push(self.state(Target3d {
                        instance: id,
                        kind: l.kind(),
                        id: l.id,
                    }) as u8);
                }
            }
            u[19] = [
                0.,
                material as u8 as f32,
                (mesh.cap_start * 3) as f32,
                if flags.is_empty() { 0. } else { 1. },
            ];
            if !u.iter().flatten().all(|x| x.is_finite()) {
                return None;
            }
            batches.push(Batch {
                mesh: Some(mesh),
                grid: &[],
                origin,
                uniforms: u,
                flags,
                faces,
                lines,
                preview: material != Material3d::Solid,
            });
        }
        let frame = Frame {
            size: (s.w, s.h),
            background: s.colors[0],
            batches,
            hidden: self.hidden,
            edges: self.edges,
        };
        crate::platform::metal3d::render(&frame).map(|image| (Backend3d::Metal, image))
    }
}
