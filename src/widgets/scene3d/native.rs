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
            for (ends, _) in m.strokes() {
                let [a, b] = ends.map(|v| sub(v, self.origin));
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
        let depth = s.depth_range(bounds);
        let mut u = [[0.; 4]; 20];
        u[0] = [s.w as f32, s.h as f32, s.width as f32, s.dash as f32];
        let [x, y, z] = s.light;
        u[1] = [x, y, z, s.pixel / depth].map(|x| x as f32);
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
            let c = self.colors.get(&id).copied().unwrap_or(s.colors[1]);
            u[3] = [c.r, c.g, c.b, 255].map(|v| f32::from(v) / 255.);
            let faces = mesh.ids.len().checked_mul(3)?;
            let lines = mesh.stroke_count();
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
                flags.resize(faces + mesh.contour.len(), 0);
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
        #[cfg(target_os = "macos")]
        let picture =
            crate::platform::metal3d::render(&frame).map(|image| (Backend3d::Metal, image));
        #[cfg(any(target_os = "linux", windows))]
        let picture = crate::platform::gl_scene::scene3d::render(&frame)
            .map(|image| (Backend3d::OpenGl, image));
        picture
    }
}

#[cfg(any(target_os = "linux", windows))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::HeadlessHost;
    #[test]
    fn offscreen_scene3d_depth_and_change_patterns_match_software() -> Result<(), SceneError> {
        crate::platform::gl_scene::allow_test_renderer();
        let mut s = Scene3d::new("Section");
        let p = vec![[-1., -1., -1.], [1., -1., -1.], [0., 1., -1.], [0., 0., 1.]];
        let mesh = Mesh3d::new(
            p,
            vec![[0., 0., 1.]; 4],
            vec![[0, 1, 2], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
            vec![0, 1, 2, 3],
            vec![Line3d::new(4, [-1., 0., -0.5], [1., 0., -0.5])],
        )?;
        s.set_mesh(1, mesh);
        s.set_color(1, Some(Color::rgb(235, 82, 37)));
        s.set_grid(true);
        s.set_edges(true, true);
        let t = Theme::default_light();
        let mut h = HeadlessHost::new(s, t.clone(), 320, 240, 2., false);
        h.layout();
        for mode in 0..4 {
            let s = &mut h.widget;
            match mode {
                1 => s.set_cut(Some(Plane3d::new([0.; 3], Z)?))?,
                2 => s.set_material(1, Material3d::Removed)?,
                3 => {
                    s.set_material(1, Material3d::Added)?;
                    s.select([Target3d {
                        instance: 1,
                        kind: Kind3d::Cap,
                        id: 0,
                    }]);
                }
                _ => {}
            }
            let Some((backend, picture)) = s.render_offscreen(&t, 2.) else {
                return Err(SceneError::Missing);
            };
            if backend == Backend3d::Software
                && mode == 0
                && !crate::platform::gl_scene::scene3d::available()
            {
                eprintln!("OpenGL 3.3 unavailable");
                return Ok(());
            }
            assert_eq!(backend, Backend3d::OpenGl);
            let cpu = s.render_software(&t, 2.).ok_or(SceneError::Budget)?;
            let error = cpu
                .rgba()
                .iter()
                .zip(picture.rgba())
                .map(|(a, b)| f64::from(a.abs_diff(*b)))
                .sum::<f64>()
                / cpu.rgba().len() as f64;
            eprintln!("Mode {mode} difference {error}");
            assert!(error < 3.);
        }
        Ok(())
    }
}
