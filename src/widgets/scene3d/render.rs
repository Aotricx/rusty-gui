use super::*;
use pick::edge;
pub(super) struct Frame {
    width: u32,
    height: u32,
    palette: Palette,
    dash: f32,
    device: bool,
    image: Arc<ImageData>,
}
pub(super) struct Style {
    pub w: u32,
    pub h: u32,
    pub map: Transform3d,
    pub colors: [Color; 11],
    pub light: V,
    /// Length in the scene under one pixel of the image.
    pub pixel: f64,
    pub width: f64,
    pub dash: f64,
    pub grid: Vec<[V; 2]>,
}
impl Style {
    /// How far a surface gives way to the lines on it: as much as it drops under half the width of
    /// a line. Without this a line inside a tilted surface sinks into it. With more, lines behind
    /// the surface shine through. `lean` is the normal in the axes of the image. The shaders hold
    /// the same formula.
    fn give(&self, lean: V) -> f64 {
        let slope = self.pixel * lean[0].hypot(lean[1]) / lean[2].abs().max(1e-12);
        self.pixel * self.reach() * slope.min(8.)
    }
    fn reach(&self) -> f64 {
        0.5 * self.width + 0.25
    }
    /// Half of the depth that a device needs for the scene and for what its surfaces give way.
    pub fn depth_range(&self, scene: Bounds) -> f64 {
        (scene.hi[2] - scene.lo[2]) * 0.51 + self.pixel * (8. * self.reach() + 1.)
    }
}
impl Scene3d {
    // Draw opaque instances first. A preview contributes its nearest surface
    // once, so back walls and internal tessellation never darken the preview.
    pub(super) fn draw_order(&self, s: &Style) -> Vec<u32> {
        let mut order: Vec<_> = self.instances.keys().copied().collect();
        if !self.materials.is_empty() {
            let depth = |k: u32| {
                if self.material(k) == Material3d::Solid {
                    return f64::INFINITY;
                }
                let m = s.map.after(self.instances[&k].placement);
                self.geometry(k)
                    .tree
                    .bounds()
                    .map_or(0., |b| m.point(b.center())[2])
            };
            order.sort_by(|a, b| depth(*b).total_cmp(&depth(*a)));
        }
        order
    }
    pub(super) fn state(&self, t: Target3d) -> usize {
        if self.selected.contains(&t) {
            2
        } else if self.hover == Some(t) {
            1
        } else {
            0
        }
    }
    fn style(&self, t: &Theme, w: u32, h: u32) -> Style {
        let p = t.palette;
        let map = self.camera.map(Rect::new(0., 0., w as f32, h as f32));
        let [right, up, n] = self.camera.axes;
        let light = unit(add(add(mul(right, -0.35), mul(up, 0.6)), n));
        let scale = f64::from(h) / f64::from(self.rect.height);
        let mut grid = vec![];
        if self.grid {
            let step = 10f64.powf((self.camera.height / 15.).log10().ceil());
            let [x, y, _] = self.camera.target;
            let span = self.camera.height * f64::from(w.max(h)) / f64::from(h);
            let step = step.max(10f64.powf((span / 80.).log10().ceil()));
            let count = (span / step).ceil() as i32;
            for i in -count..=count {
                let a = ((x / step).round() + f64::from(i)) * step;
                let b = ((y / step).round() + f64::from(i)) * step;
                grid.push([[a, y - span, 0.], [a, y + span, 0.]].map(|v| map.point(v)));
                grid.push([[x - span, b, 0.], [x + span, b, 0.]].map(|v| map.point(v)));
            }
        }
        Style {
            w,
            h,
            map,
            light,
            pixel: self.camera.height / f64::from(h),
            width: f64::from(t.border_width()) * scale,
            dash: f64::from(t.spacing.s1_5) * scale,
            grid,
            colors: [
                p.surface_sunken,
                p.muted.mix(p.surface, 0.08),
                p.muted.mix(p.accent_ink, 0.45),
                p.accent,
                p.text,
                p.accent_ink,
                p.accent,
                p.border_subtle,
                p.muted,
                p.success,
                p.danger,
            ],
        }
    }
    fn dimensions(&self, scale: f32) -> (u32, u32) {
        let r = self.rect;
        let scale = scale.min((self.pixel_limit as f32 / (r.width * r.height)).sqrt());
        let w = ((r.width * scale).floor().max(1.) as u32)
            .min(self.pixel_limit.min(u32::MAX as usize) as u32);
        let h = ((r.height * scale).floor().max(1.) as u32)
            .min((self.pixel_limit / w as usize).min(u32::MAX as usize) as u32);

        (w, h)
    }
    /// Draw the current laid-out viewport on the CPU at a pixel scale.
    pub fn render_software(&self, theme: &Theme, scale: f32) -> Option<ImageData> {
        self.offscreen(theme, scale, false).map(|(_, img)| img)
    }
    /// Try the native device and report the actual backend, including a
    /// software fallback. Read pixels with ImageData::rgba when needed.
    pub fn render_offscreen(&self, theme: &Theme, scale: f32) -> Option<(Backend3d, ImageData)> {
        self.offscreen(theme, scale, true)
    }
    fn offscreen(&self, theme: &Theme, scale: f32, device: bool) -> Option<(Backend3d, ImageData)> {
        if !scale.is_finite() || scale <= 0. || self.rect.is_empty() || self.section_error.is_some()
        {
            return None;
        }
        let (w, h) = self.dimensions(scale);
        let s = self.style(theme, w, h);
        self.device_frame(&s, device)
            .or_else(|| self.software(&s).map(|i| (Backend3d::Software, i)))
    }
    fn device_frame(&self, s: &Style, device: bool) -> Option<(Backend3d, ImageData)> {
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        if device {
            return self.native(s);
        }
        let _ = (s, device);
        None
    }
    pub(super) fn draw(&self, c: &mut Canvas<'_>, theme: &Theme) {
        let r = self.rect;
        if self.section_error.is_some() {
            c.fill_rect(r, theme.palette.surface);
            super::super::label(
                c,
                r,
                "Could not prepare section",
                theme.type_scale.copy,
                theme.palette.text,
                true,
            );
            return;
        }
        let (w, h) = self.dimensions(c.scale_factor());
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        let device = native::active();
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        let device = c.is_recording();
        let mut cache = self.cache.borrow_mut();
        #[cfg(target_arch = "wasm32")]
        if !self.device_current() {
            cache.take();
        }
        if !cache.as_ref().is_some_and(|f| {
            f.device == device
                && f.width == w
                && f.height == h
                && f.palette == theme.palette
                && f.dash == theme.spacing.s1_5
        }) {
            let s = self.style(theme, w, h);
            #[cfg(target_arch = "wasm32")]
            let gpu = if c.is_recording() { self.web(&s) } else { None };
            #[cfg(not(target_arch = "wasm32"))]
            let gpu = self.device_frame(&s, device).map(|(_, image)| image);
            let Some(image) = gpu.or_else(|| self.software(&s)) else {
                c.fill_rect(r, theme.palette.surface);
                super::super::label(
                    c,
                    r,
                    "Scene exceeds drawing budget",
                    theme.type_scale.copy,
                    theme.palette.text,
                    true,
                );
                return;
            };
            *cache = Some(Frame {
                width: w,
                height: h,
                palette: theme.palette,
                dash: theme.spacing.s1_5,
                device,
                image: Arc::new(image),
            });
        }
        if let Some(f) = cache.as_ref() {
            c.draw_shared_image(&f.image, r, r, CornerRadii::ZERO, 1.)
        }
    }
    fn software(&self, s: &Style) -> Option<ImageData> {
        let len = (s.w as usize).checked_mul(s.h as usize)?;
        if len > self.pixel_limit || len > isize::MAX as usize / 8 {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len * 4).ok()?;
        let mut depths = Vec::new();
        depths.try_reserve_exact(len).ok()?;
        depths.resize(len, f64::INFINITY);
        let bg = s.colors[0];
        pixels.extend([bg.r, bg.g, bg.b, 255].into_iter().cycle().take(len * 4));
        let mut raster = Raster {
            s,
            pixels,
            base: Vec::new(),
            fill: None,
            material: Material3d::Solid,
            depths,
            work: 0,
            limit: self.work_limit,
        };
        for &line in &s.grid {
            raster.line(line, 0, true, false)?
        }
        for instance in self.draw_order(s) {
            let i = &self.instances[&instance];
            let mesh = self.geometry(instance);
            let m = s.map.after(i.placement);
            let Some(bounds) = mesh.tree.bounds() else {
                continue;
            };
            if !m.bounds(bounds).overlaps(Bounds {
                lo: [0.; 3],
                hi: [s.w as f64, s.h as f64, 0.],
            }) {
                continue;
            }
            raster.fill = self.colors.get(&instance).copied();
            raster.material = self.material(instance);
            if raster.material != Material3d::Solid {
                raster.base.clear();
                raster.base.try_reserve_exact(raster.pixels.len()).ok()?;
                raster.base.extend_from_slice(&raster.pixels);
            }
            let normal = i.placement.normals();
            let mut vertices = Vec::new();
            vertices.try_reserve_exact(mesh.positions.len()).ok()?;
            vertices.extend(mesh.positions.iter().zip(&mesh.normals).map(|(&v, &n)| {
                let mut p = m.point(v);
                p[2] += s.give(m.linear(n));
                (p, dot(unit(normal.linear(n)), s.light).max(0.))
            }));
            let mut last = None;
            for (k, (t, &id)) in mesh.triangles.iter().zip(&mesh.ids).enumerate() {
                let kind = mesh.face_kind(k);
                let state = match last {
                    Some((prev, state)) if prev == (kind, id) => state,
                    _ => self.state(Target3d { instance, kind, id }),
                };
                last = Some(((kind, id), state));
                let a = t.map(|k| vertices[k as usize]);
                raster.face(a.map(|v| v.0), a.map(|v| v.1), state, kind == Kind3d::Cap)?;
            }
        }
        if self.edges {
            for &dashes in if self.hidden {
                &[true, false][..]
            } else {
                &[false][..]
            } {
                for (&instance, i) in &self.instances {
                    let mesh = self.geometry(instance);
                    if mesh.stroke_count() == 0 {
                        continue;
                    }
                    let m = s.map.after(i.placement);
                    for (ends, line) in mesh.strokes() {
                        let state = line.map_or(0, |l| {
                            self.state(Target3d {
                                instance,
                                kind: l.kind(),
                                id: l.id,
                            })
                        });
                        raster.line(ends.map(|v| m.point(v)), state, false, dashes)?;
                    }
                }
            }
        }
        ImageData::new(s.w, s.h, raster.pixels)
    }
}
struct Raster<'a> {
    s: &'a Style,
    pixels: Vec<u8>,
    base: Vec<u8>,
    fill: Option<Color>,
    material: Material3d,
    depths: Vec<f64>,
    work: u64,
    limit: u64,
}
impl Raster<'_> {
    // x - y projected onto the unit diagonal gives true perpendicular distance.
    // A 6 px theme dash gives a 7.5 px pitch and 0.6 px strokes. Fade the
    // outer device pixel so the lines keep the same weight at fractional scale.
    fn hatch(&mut self, i: usize, diagonal: f64, plain: bool) {
        let s = self.s;
        let pitch = s.dash * 1.25;
        let phase = (diagonal * std::f64::consts::FRAC_1_SQRT_2 / pitch + 0.5).rem_euclid(1.);
        let distance = (phase - 0.5).abs() * pitch;
        let coverage = (0.5 + 0.04 * pitch - distance).clamp(0., 1.);
        let bg = s.colors[0];
        let text = s.colors[4];
        let pixel = &mut self.pixels[i * 4..i * 4 + 3];
        for ((v, a), b) in pixel
            .iter_mut()
            .zip([bg.r, bg.g, bg.b])
            .zip([text.r, text.g, text.b])
        {
            let light = f64::from(a.max(b));
            let dark = f64::from(a.min(b));
            let fill = if plain {
                light + 0.09 * (dark - light)
            } else {
                f64::from(*v)
            };
            *v = (fill + 0.72 * coverage * (dark - fill) + 0.5) as u8;
        }
    }

    fn put(&mut self, i: usize, c: Color, f: f64) {
        let out = &mut self.pixels[i * 4..i * 4 + 3];
        for (v, x) in out.iter_mut().zip([c.r, c.g, c.b]) {
            *v = (f64::from(x) * f + 0.5) as u8
        }
    }
    fn face(&mut self, tri: [V; 3], light: V, state: usize, cap: bool) -> Option<()> {
        let [a, b, c] = tri;
        let area = edge(sub(b, a), sub(c, a));
        if area == 0. {
            return Some(());
        }
        let s = self.s;
        let x0 = a[0].min(b[0]).min(c[0]).max(0.) as usize;
        let y0 = a[1].min(b[1]).min(c[1]).max(0.) as usize;
        let x1 = a[0].max(b[0]).max(c[0]).ceil().min(s.w as f64) as usize;
        let y1 = a[1].max(b[1]).max(c[1]).ceil().min(s.h as f64) as usize;
        if x0 >= x1 || y0 >= y1 {
            return Some(());
        }
        self.work += ((x1 - x0) * (y1 - y0)) as u64;
        if self.work > self.limit {
            return None;
        }
        // Affine barycentrics. Recompute the row origin to avoid accumulating
        // error across rows, and advance by a constant per column.
        let dx = [
            (b[1] - c[1]) / area,
            (c[1] - a[1]) / area,
            (a[1] - b[1]) / area,
        ];
        let depths = tri.map(|v| v[2]);
        for y in y0..y1 {
            let origin = [x0 as f64 + 0.5, y as f64 + 0.5, 0.];
            let u = edge(sub(b, origin), sub(c, origin)) / area;
            let v = edge(sub(c, origin), sub(a, origin)) / area;
            let mut next = [u, v, 1. - u - v];
            for x in x0..x1 {
                let w = next;
                next = add(w, dx);
                if w[0] < -1e-10 || w[1] < -1e-10 || w[2] < -1e-10 {
                    continue;
                }
                let i = y * s.w as usize + x;
                let z = dot(w, depths);
                if z < self.depths[i] {
                    self.depths[i] = z;
                    let mut f = 0.65 + 0.52 * dot(light, w);
                    if state == 2 && ((x as f64 + y as f64 + 1.) / s.dash).fract() < 0.18 {
                        f *= 0.77
                    }
                    let preview = self.material != Material3d::Solid;
                    let removed = self.material == Material3d::Removed;
                    let sign = |a: usize| (((a as f64 + 0.5) / s.dash).rem_euclid(5.) - 2.5).abs();
                    let mark = preview
                        && ((sign(x) < 0.82 && sign(y) < 0.16)
                            || (!removed && sign(y) < 0.82 && sign(x) < 0.16));
                    if mark || (removed && ((x + y + 1) as f64 / s.dash).fract() < 0.21) {
                        self.put(i, s.colors[4], 1.);
                    } else {
                        let index = if preview && state == 0 {
                            9 + usize::from(removed)
                        } else {
                            1 + state
                        };
                        let plain_cap = cap && !preview && state == 0;
                        if !plain_cap {
                            self.put(
                                i,
                                if index == 1 {
                                    self.fill.unwrap_or(s.colors[1])
                                } else {
                                    s.colors[index]
                                },
                                f,
                            );
                        }
                        if cap {
                            self.hatch(i, x as f64 - y as f64, plain_cap);
                        }
                    }
                    if preview {
                        let alpha = if mark { 1. } else { 0.55 };
                        for j in i * 4..i * 4 + 3 {
                            self.pixels[j] = (alpha * f64::from(self.pixels[j])
                                + (1. - alpha) * f64::from(self.base[j])
                                + 0.5) as u8;
                        }
                    }
                }
            }
        }
        Some(())
    }
    // Walk the major axis so diagonal edges cost length, not bounding-box area.
    fn line(&mut self, [a, b]: [V; 2], state: usize, grid: bool, hidden: bool) -> Option<()> {
        let s = self.s;
        let d = sub(b, a);
        let len = d[0].hypot(d[1]);
        let r = if len == 0. && !grid {
            s.width * (3. + state as f64)
        } else {
            s.width * (0.5 + 0.4 * state as f64)
        };
        let u = usize::from(d[1].abs() > d[0].abs());
        let v = 1 - u;
        let size = [s.w as f64, s.h as f64];
        let start = (a[u].min(b[u]) - r) as usize;
        let end = (a[u].max(b[u]) + r).ceil().min(size[u]) as usize;
        self.work += end.saturating_sub(start) as u64;
        if self.work > self.limit {
            return None;
        }
        for j in start..end {
            let x = j as f64 + 0.5;
            let center = a[v]
                + if len > 0. {
                    (x - a[u]) / d[u] * d[v]
                } else {
                    0.
                };
            for k in (center - r * 1.5) as usize..(center + r * 1.5).ceil().min(size[v]) as usize {
                let y = k as f64 + 0.5;
                let t = if len == 0. {
                    if a[2] < b[2] { 0. } else { 1. }
                } else {
                    (((x - a[u]) * d[u] + (y - a[v]) * d[v]) / (len * len)).clamp(0., 1.)
                };
                let dx = x - a[u] - t * d[u];
                let dy = y - a[v] - t * d[v];
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let i = if u == 0 {
                    k * s.w as usize + j
                } else {
                    j * s.w as usize + k
                };
                let behind = a[2] + t * d[2] > self.depths[i] + 0.1 * s.pixel;
                if behind != hidden || (behind && (len * t / s.dash).floor() as usize % 2 == 1) {
                    continue;
                }
                let color = if grid {
                    7
                } else if behind {
                    8
                } else {
                    4 + state
                };
                self.put(i, s.colors[color], 1.)
            }
        }
        Some(())
    }
}
