//! Synchronous, borrowed uploads to the portable host. No GPU state owns geometry.
use super::*;
use render::Style;
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn rg_scene3d(view: u32, op: u32, key: u32, ptr: *const f32, len: usize) -> u32;
}
impl Scene3d {
    fn call(&self, op: u32, key: u32, data: &[f32]) -> u32 {
        // SAFETY: the host only reads this slice synchronously and never calls back into Wasm.
        unsafe { rg_scene3d(self.id.raw() as u32, op, key, data.as_ptr(), data.len()) }
    }
    pub(super) fn device_current(&self) -> bool {
        self.call(0, 0, &[]) != 0
    }
    pub(super) fn web(&self, s: &Style) -> Option<ImageData> {
        let bounds = s.map.bounds(self.tree.bounds()?);
        let center = bounds.center()[2];
        let depth = s.depth_range(bounds);
        let mut args = vec![
            s.w as f32,
            s.h as f32,
            s.width as f32,
            s.dash as f32,
            (s.pixel / depth) as f32,
        ];
        for c in s.colors {
            args.extend([c.r, c.g, c.b].map(|v| f32::from(v) / 255.))
        }
        args.extend(s.light.map(|v| v as f32));
        for line in &s.grid {
            args.extend(line.iter().flatten().map(|&v| v as f32))
        }
        if self.call(1, 0, &args) == 0 {
            return None;
        }
        for instance in self.draw_order(s) {
            let i = &self.instances[&instance];
            let mesh = self.geometry(instance);
            let Some(b) = mesh.tree.bounds() else {
                continue;
            };
            let mut m = s.map.after(i.placement);
            if !m.bounds(b).overlaps(Bounds {
                lo: [0.; 3],
                hi: [s.w as f64, s.h as f64, 0.],
            }) {
                continue;
            }
            let origin = b.center();
            let key = mesh.generation.raw() as u32;
            if self.call(2, key, &[]) == 0 {
                // A bounded staging block is reusable even after a large scene
                // is closed. Wasm linear memory cannot shrink after a full copy.
                let mut v = Vec::with_capacity(21 * 4096);
                if self.call(
                    7,
                    key,
                    &[
                        f32::from_bits(mesh.triangles.len() as u32),
                        f32::from_bits(mesh.stroke_count() as u32),
                        f32::from_bits(mesh.contour.len() as u32),
                    ],
                ) == 0
                {
                    return None;
                }
                for (tri, &id) in mesh.triangles.iter().zip(&mesh.ids) {
                    if v.len() >= 4096 * 21 {
                        if self.call(8, key, &v) == 0 {
                            return None;
                        }
                        v.clear();
                    }
                    for &idx in tri {
                        let k = idx as usize;
                        v.extend(sub(mesh.positions[k], origin).map(|x| x as f32));
                        v.extend(mesh.normals[k].map(|x| x as f32));
                        v.push(f32::from_bits(id));
                    }
                }
                if self.call(8, key, &v) == 0 {
                    return None;
                }
                v.clear();
                for (ends, line) in mesh.strokes() {
                    if v.len() >= 4096 * 21 {
                        if self.call(9, key, &v) == 0 {
                            return None;
                        }
                        v.clear();
                    }
                    for p in ends {
                        v.extend(sub(p, origin).map(|x| x as f32))
                    }
                    // The host skips the ID slot of each leading contour segment.
                    v.push(line.map_or(0., |l| f32::from_bits(l.id)));
                }
                if self.call(3, key, &v) == 0 {
                    return None;
                }
            }
            args.clear();
            m.offset = m.point(origin);
            m.offset[2] = (m.offset[2] - center) / depth;
            m.rows[2] = mul(m.rows[2], 1. / depth);
            for j in 0..3 {
                args.extend(m.rows[j].map(|v| v as f32));
                args.push(m.offset[j] as f32)
            }
            args.extend(
                i.placement
                    .normals()
                    .rows
                    .into_iter()
                    .flatten()
                    .map(|v| v as f32),
            );
            if !args.iter().all(|x| x.is_finite()) {
                return None;
            }
            args.push(if !self.edges {
                0.
            } else if self.hidden {
                2.
            } else {
                1.
            });
            args.push((mesh.cap_start * 3) as f32);
            args.push(self.state(Target3d {
                instance,
                kind: Kind3d::Cap,
                id: 0,
            }) as f32);
            args.push(self.material(instance) as u8 as f32);
            let c = self.colors.get(&instance).copied().unwrap_or(s.colors[1]);
            args.extend([c.r, c.g, c.b].map(|v| f32::from(v) / 255.));
            for target in self
                .hover
                .iter()
                .chain(&self.selected)
                .filter(|t| t.instance == instance && t.kind != Kind3d::Cap)
            {
                args.extend([
                    target.kind as u8 as f32,
                    f32::from_bits(target.id),
                    self.state(*target) as f32,
                ])
            }
            if self.call(4, key, &args) == 0 {
                return None;
            }
        }
        let id = self.call(5, 0, &[]);
        (id != 0).then(|| ImageData::hosted(s.w, s.h, id))
    }
}
impl Drop for Scene3d {
    fn drop(&mut self) {
        self.call(6, 0, &[]);
    }
}
