//! One frame: a dark or bright room, lights, planes in it, and a shutter that stays open.
use super::{
    lens::{Camera, Pose, Way},
    motion::mix,
    picture::{Level, Picture},
};
use rusty_gui::Rect;
use std::rc::Rc;

/// Something that can be painted at any size: a widget or a text.
pub trait Subject {
    /// The logical plane, with room around what is on it.
    fn plane(&self) -> (f32, f32);
    fn paint(&mut self, view: Rect, scale: f32) -> Picture;
    /// The card it lies on, whose edge catches the light, and the radius of its corners.
    fn edge(&self) -> Option<(Rect, f32)> {
        None
    }
}

/// A light in the room, such as the orb.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    pub x: f32,
    pub y: f32,
    pub color: [f32; 3],
    pub power: f32,
    /// How far it reaches, in thousandths.
    pub reach: f32,
}

/// A second color of the room, on its way.
#[derive(Debug, Clone, Copy)]
pub struct Flood {
    pub x: f32,
    pub y: f32,
    pub far: f32,
    pub wall: [f32; 3],
    pub gives: f32,
}

type Path<T> = Box<dyn Fn(f32) -> T>;
struct Layer {
    picture: Rc<Picture>,
    middle: (f32, f32),
    pose: Path<Pose>,
    /// How much of the light in the room falls on it.
    lit: f32,
    /// It stays where it is in the picture, wherever the camera goes.
    fixed: bool,
}

/// How a frame is made: its size and how much care it gets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Format {
    pub w: usize,
    pub h: usize,
    pub fps: f32,
    /// Pixels painted for one that is shown, along a side.
    pub fine: f32,
    /// How long the shutter is open, as a part of a frame.
    pub shutter: f32,
}
impl Format {
    /// Half of the width and height in thousandths.
    pub fn room(&self) -> (f32, f32) {
        let short = self.w.min(self.h) as f32;
        (self.w as f32 / short * 500., self.h as f32 / short * 500.)
    }
    pub fn wide(&self) -> bool {
        self.w as f32 > self.h as f32 * 1.2
    }
    pub fn tall(&self) -> bool {
        self.h as f32 > self.w as f32 * 1.1
    }
}

/// Four places inside a pixel, so that every edge is smooth.
const INSIDE: [(f32, f32); 4] = [
    (-0.125, -0.375),
    (0.375, -0.125),
    (0.125, 0.375),
    (-0.375, 0.125),
];
/// The most moments one frame is made of.
const MOMENTS: usize = 32;

pub struct Stage {
    pub format: Format,
    pub now: f32,
    pub camera: Path<Camera>,
    /// The color of the room in light, and how much light it gives back.
    pub wall: [f32; 3],
    pub gives: f32,
    /// Another color of the room that spreads from a point: x and y in thousandths of the frame,
    /// how far it has come, the color, and how much light it gives back.
    pub flood: Option<Flood>,
    pub lights: Vec<Light>,
    /// Glow around everything bright.
    pub bloom: f32,
    /// Darker corners.
    pub corners: f32,
    /// 1 shows the picture, 0 is black.
    pub shown: f32,
    layers: Vec<Layer>,
}
impl Stage {
    pub fn new(format: Format, now: f32) -> Self {
        Self {
            format,
            now,
            camera: Box::new(|_| Camera::default()),
            wall: [0.0030, 0.0032, 0.0042],
            gives: 0.035,
            flood: None,
            lights: Vec::new(),
            bloom: 0.05,
            corners: 0.25,
            shown: 1.,
            layers: Vec::new(),
        }
    }
    fn frame(&self) -> (f32, f32) {
        (self.format.w as f32, self.format.h as f32)
    }
    fn open(&self) -> f32 {
        self.format.shutter / self.format.fps
    }
    fn way(&self, layer: &Layer, t: f32) -> (Way, f32) {
        let pose = (layer.pose)(t);
        let camera = self.sees(layer.fixed, t);
        (
            Way::new(&pose, layer.middle, &camera, self.frame()),
            pose.seen,
        )
    }
    fn sees(&self, fixed: bool, t: f32) -> Camera {
        if fixed {
            Camera::default()
        } else {
            (self.camera)(t)
        }
    }
    /// Lays `subject` into the room, painted at the size the camera sees it.
    pub fn show(
        &mut self,
        subject: &mut dyn Subject,
        lit: f32,
        pose: impl Fn(f32) -> Pose + 'static,
    ) {
        self.put(subject, lit, false, pose);
    }
    /// Lays `subject` onto the picture, where no camera moves it.
    pub fn show_fixed(&mut self, subject: &mut dyn Subject, pose: impl Fn(f32) -> Pose + 'static) {
        self.put(subject, 0., true, pose);
    }
    fn put(
        &mut self,
        subject: &mut dyn Subject,
        lit: f32,
        fixed: bool,
        pose: impl Fn(f32) -> Pose + 'static,
    ) {
        let (w, h) = subject.plane();
        let middle = (w * 0.5, h * 0.5);
        let mid = pose(self.now);
        if mid.seen <= 0.002 || mid.size <= 1e-4 {
            return;
        }
        let camera = self.sees(fixed, self.now);
        let way = Way::new(&mid, middle, &camera, self.frame());
        let Some(view) = self.seen_part(&way, (w, h)) else {
            return;
        };
        // The nearest corner says how fine it has to be.
        let corners = [
            (view.x, view.y),
            (view.right(), view.y),
            (view.x, view.bottom()),
            (view.right(), view.bottom()),
        ];
        let near = corners.iter().map(|c| way.growth(c.0, c.1));
        let scale = (near.fold(0., f32::max) * self.format.fine).clamp(0.05, 40.);
        let most = 4600. / view.width.max(view.height).max(1.);
        let mut picture = subject.paint(view, scale.min(most.max(1.)));
        if let Some((card, radius)) = subject.edge() {
            self.catch_light(&mut picture, &way, &camera, card, radius);
        }
        let blur = (corners.iter())
            .map(|c| self.soft(&camera, way.depth(c.0, c.1)))
            .fold(0., f32::max);
        if blur > 0.4 {
            picture.soften(blur * picture.scale / way.growth(middle.0, middle.1).max(1e-3));
        }
        self.layers.push(Layer {
            picture: Rc::new(picture),
            middle,
            pose: Box::new(pose),
            lit,
            fixed,
        });
    }
    /// Blur in pixels at a depth.
    fn soft(&self, camera: &Camera, depth: f32) -> f32 {
        let unit = self.format.w.min(self.format.h) as f32 / 1000.;
        let focus = 1. + camera.focus / super::lens::FAR;
        camera.open * unit * ((depth - focus) / depth.max(0.05)).abs()
    }
    /// The part of a plane the frame shows, with room for what moves in while the shutter is open.
    fn seen_part(&self, way: &Way, plane: (f32, f32)) -> Option<Rect> {
        let (fw, fh) = self.frame();
        let room = 0.08 * fw.max(fh);
        let whole = Rect::new(0., 0., plane.0, plane.1);
        let mut low = (f32::MAX, f32::MAX);
        let mut high = (f32::MIN, f32::MIN);
        for i in 0..=6 {
            for j in 0..=6 {
                let at = |i: usize, long: f32| -room + (long + 2. * room) * i as f32 / 6.;
                let (x, y) = way.here(at(i, fw), at(j, fh));
                if way.depth(x, y) < 0.05 {
                    return Some(whole);
                }
                low = (low.0.min(x), low.1.min(y));
                high = (high.0.max(x), high.1.max(y));
            }
        }
        Rect::new(low.0, low.1, high.0 - low.0, high.1 - low.1).intersection(&whole)
    }
    /// The edge of a card shines where it faces a light.
    fn catch_light(&self, p: &mut Picture, way: &Way, camera: &Camera, card: Rect, radius: f32) {
        let view = p.view;
        let scale = p.scale;
        let Some(level) = p.levels.first_mut() else {
            return;
        };
        let lights: Vec<_> = (self.lights.iter())
            .map(|l| {
                let at = Way::new(&Pose::at(l.x, l.y, 1.), (0., 0.), camera, self.frame());
                let (x, y) = at.there(0., 0.);
                let reach = l.reach * way.to[2][2].max(0.1) / camera.zoom;
                (way.here(x, y), l, reach)
            })
            .collect();
        let mid = card.center();
        let half = (card.width * 0.5 - radius, card.height * 0.5 - radius);
        let wide = (1.1 / scale).max(0.55);
        for y in 0..level.h {
            let ly = view.y + (y as f32 + 0.5) / scale;
            let dy = ly - mid.y;
            for x in 0..level.w {
                let lx = view.x + (x as f32 + 0.5) / scale;
                let dx = lx - mid.x;
                let (qx, qy) = (dx.abs() - half.0, dy.abs() - half.1);
                let out = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - radius;
                let on = 1. - (out + wide).abs() / wide;
                if on <= 0. {
                    continue;
                }
                let (nx, ny) = if qx > 0. && qy > 0. {
                    let long = qx.hypot(qy);
                    (qx / long * dx.signum(), qy / long * dy.signum())
                } else if qx > qy {
                    (dx.signum(), 0.)
                } else {
                    (0., dy.signum())
                };
                let px = &mut level.px[y * level.w + x];
                for ((ax, ay), l, reach) in &lights {
                    let (tx, ty) = (ax - lx, ay - ly);
                    let far = tx.hypot(ty).max(1e-3);
                    let faces = (nx * tx / far + ny * ty / far).max(0.);
                    // `reach` is in thousandths and a plane in logical pixels.
                    let size = way.growth(mid.x, mid.y).max(1e-3)
                        / (self.format.w.min(self.format.h) as f32 / 1000.);
                    let fall = 1. / (1. + (far * size / reach).powi(2));
                    let k = on * faces * fall * l.power * 0.75 * px[3];
                    (0..3).for_each(|i| px[i] += l.color[i] * k);
                }
            }
        }
    }
    /// How much light falls where, a small picture for the whole frame.
    fn light_map(&self) -> Level {
        let camera = (self.camera)(self.now);
        let (w, h) = (self.format.w / 8 + 2, self.format.h / 8 + 2);
        let mut map = Level::new(w, h);
        let unit = self.format.w.min(self.format.h) as f32 / 1000.;
        for l in &self.lights {
            let at = Way::new(&Pose::at(l.x, l.y, 1.), (0., 0.), &camera, self.frame());
            let (cx, cy) = at.there(0., 0.);
            let reach = l.reach * unit * camera.zoom.sqrt();
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (x as f32 * 8. - 4. - cx, y as f32 * 8. - 4. - cy);
                    let q = (dx * dx + dy * dy) / (reach * reach);
                    let k = l.power / (1. + q).powf(1.35);
                    let px = &mut map.px[y * w + x];
                    (0..3).for_each(|i| px[i] += l.color[i] * k);
                }
            }
        }
        map
    }
    /// Makes the frame: display values, three bytes a pixel.
    pub fn render(&self) -> Vec<u8> {
        let (w, h) = (self.format.w, self.format.h);
        let small = self.light_map();
        let mut light = vec![[0_f32; 3]; w * h];
        let mut base = vec![[0_f32; 3]; w * h];
        let unit = w.min(h) as f32 / 1000.;
        for y in 0..h {
            for x in 0..w {
                let s = small.sample(x as f32 / 8. + 1., y as f32 / 8. + 1.);
                let i = y * w + x;
                let (mut wall, mut gives, mut lit) = (self.wall, self.gives, 1.);
                if let Some(f) = self.flood {
                    let (dx, dy) = (
                        (x as f32 - w as f32 * 0.5) / unit - f.x,
                        (y as f32 - h as f32 * 0.5) / unit - f.y,
                    );
                    let k = ((f.far - dx.hypot(dy)) / 260.).clamp(0., 1.);
                    let k = k * k * (3. - 2. * k);
                    wall = std::array::from_fn(|c| mix(wall[c], f.wall[c], k));
                    gives = mix(gives, f.gives, k);
                    lit = 1. - 0.85 * k;
                }
                (0..3).for_each(|c| {
                    light[i][c] = s[c] * lit;
                    base[i][c] = wall[c] + s[c] * gives;
                });
            }
        }
        let from = self.now - self.open() * 0.5;
        let moves: Vec<f32> = self.layers.iter().map(|l| self.travel(l)).collect();
        let still = moves.iter().take_while(|m| **m < 0.25).count();
        for layer in &self.layers[..still] {
            let (way, seen) = self.way(layer, self.now);
            self.lay(&mut base, &light, layer, &way, seen, &INSIDE);
        }
        let mut sum = if still == self.layers.len() {
            base
        } else {
            let far = moves[still..].iter().fold(0_f32, |m, v| m.max(*v));
            let count = ((far * 0.7).ceil() as usize).clamp(6, MOMENTS);
            let mut sum = vec![[0_f32; 3]; w * h];
            let share = 1. / count as f32;
            let mut one = base.clone();
            for m in 0..count {
                one.copy_from_slice(&base);
                let t = from + self.open() * (m as f32 + 0.5) / count as f32;
                // Another place inside the pixel at every moment smooths the edges.
                let inside = [(
                    ((m * 7 + 3) % count) as f32 * share + 0.5 * share - 0.5,
                    (m as f32 + 0.5) * share - 0.5,
                )];
                for (layer, moved) in self.layers[still..].iter().zip(&moves[still..]) {
                    let (way, seen) = self.way(layer, t);
                    let _ = moved;
                    self.lay(&mut one, &light, layer, &way, seen, &inside);
                }
                for (s, o) in sum.iter_mut().zip(&one) {
                    (0..3).for_each(|c| s[c] += o[c] * share);
                }
            }
            sum
        };
        self.glow(&mut sum);
        self.develop(&sum)
    }
    /// How many pixels a layer moves while the shutter is open.
    fn travel(&self, layer: &Layer) -> f32 {
        let half = self.open() * 0.5;
        let (a, seen_a) = self.way(layer, self.now - half);
        let (b, seen_b) = self.way(layer, self.now + half);
        let v = layer.picture.view;
        let (fw, fh) = self.frame();
        let mut most = (seen_a - seen_b).abs() * 8.;
        for i in 0..=2 {
            for j in 0..=2 {
                let (x, y) = (
                    v.x + v.width * i as f32 / 2.,
                    v.y + v.height * j as f32 / 2.,
                );
                let (p, q) = (a.there(x, y), b.there(x, y));
                let near = |v: f32, long: f32| v > -0.6 * long && v < 1.6 * long;
                if near(p.0, fw) && near(p.1, fh) {
                    most = most.max((p.0 - q.0).hypot(p.1 - q.1));
                }
            }
        }
        most
    }
    /// Lays one plane over the picture so far.
    fn lay(
        &self,
        out: &mut [[f32; 3]],
        light: &[[f32; 3]],
        layer: &Layer,
        way: &Way,
        seen: f32,
        inside: &[(f32, f32)],
    ) {
        let v = layer.picture.view;
        let (w, h) = (self.format.w, self.format.h);
        let ends = [
            (v.x, v.y),
            (v.right(), v.y),
            (v.x, v.bottom()),
            (v.right(), v.bottom()),
        ];
        let behind = ends.iter().any(|p| way.depth(p.0, p.1) < 0.05);
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
        if !behind {
            let at = ends.map(|p| way.there(p.0, p.1));
            let min = |f: fn(&(f32, f32)) -> f32| at.iter().map(f).fold(f32::MAX, f32::min);
            let max = |f: fn(&(f32, f32)) -> f32| at.iter().map(f).fold(f32::MIN, f32::max);
            x0 = (min(|p| p.0) - 1.).clamp(0., w as f32) as usize;
            y0 = (min(|p| p.1) - 1.).clamp(0., h as f32) as usize;
            x1 = (max(|p| p.0) + 2.).clamp(0., w as f32) as usize;
            y1 = (max(|p| p.1) + 2.).clamp(0., h as f32) as usize;
        }
        let camera = self.sees(layer.fixed, self.now);
        let mid = way.growth(layer.middle.0, layer.middle.1).max(1e-3);
        let soft = layer.picture.levels.len() > 1;
        let share = seen / inside.len() as f32;
        for y in y0..y1 {
            for x in x0..x1 {
                let mut c = [0_f32; 4];
                for (ix, iy) in inside {
                    let at = (x as f32 + 0.5 + ix, y as f32 + 0.5 + iy);
                    let (lx, ly) = way.here(at.0, at.1);
                    if lx < v.x - 2. || ly < v.y - 2. || lx > v.right() + 2. || ly > v.bottom() + 2.
                    {
                        continue;
                    }
                    let blur = if soft {
                        self.soft(&camera, way.depth(lx, ly)) * layer.picture.scale / mid
                    } else {
                        0.
                    };
                    let s = layer.picture.sample(lx, ly, blur);
                    (0..4).for_each(|i| c[i] += s[i]);
                }
                if c[3] <= 0. {
                    continue;
                }
                let i = y * w + x;
                let a = c[3] * share;
                (0..3).for_each(|k| {
                    let shine = light[i][k] * layer.lit;
                    let own = c[k] * share * (1. + shine * 0.9) + a * shine * 0.022;
                    out[i][k] = own + out[i][k] * (1. - a);
                });
            }
        }
    }
    /// Bright parts light up what is around them, as in a lens.
    fn glow(&self, sum: &mut [[f32; 3]]) {
        if self.bloom <= 0. {
            return;
        }
        let (w, h) = (self.format.w, self.format.h);
        let (sw, sh) = (w / 4, h / 4);
        let mut small = Level::new(sw, sh);
        for y in 0..sh {
            for x in 0..sw {
                let mut c = [0.; 4];
                for j in 0..4 {
                    for i in 0..4 {
                        let p = sum[(y * 4 + j) * w + x * 4 + i];
                        (0..3).for_each(|k| c[k] += p[k] / 16.);
                    }
                }
                let top = c[0].max(c[1]).max(c[2]);
                let k = ((top - 0.25) / 0.5).clamp(0., 1.);
                small.px[y * sw + x] = c.map(|v| v * k);
            }
        }
        let mut p = Picture {
            view: Rect::new(0., 0., sw as f32, sh as f32),
            scale: 1.,
            levels: vec![small],
        };
        p.soften(64.);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = ((x as f32 + 0.5) / 4., (y as f32 + 0.5) / 4.);
                let px = &mut sum[y * w + x];
                for blur in [4., 12., 40.] {
                    let g = p.sample(sx, sy, blur);
                    (0..3).for_each(|k| px[k] += g[k] * self.bloom);
                }
            }
        }
    }
    /// From light to display values, with a soft end instead of a hard one and no bands.
    fn develop(&self, sum: &[[f32; 3]]) -> Vec<u8> {
        let (w, h) = (self.format.w, self.format.h);
        let mut out = Vec::with_capacity(w * h * 3);
        let mut seed = (self.now * self.format.fps).round() as u32 ^ 0x9e37_79b9;
        for y in 0..h {
            for x in 0..w {
                let p = sum[y * w + x];
                let (dx, dy) = (x as f32 / w as f32 * 2. - 1., y as f32 / h as f32 * 2. - 1.);
                let edge = 1. - self.corners * ((dx * dx + dy * dy) * 0.5).powf(1.6);
                let k = edge * self.shown;
                let top = p[0].max(p[1]).max(p[2]) * k;
                // Above 0.8 it bends toward white and loses a little color, as film does.
                let (bend, white) = if top > 0.8 {
                    let to = 0.8 + 0.2 * (1. - (-(top - 0.8) / 0.2).exp());
                    (to / top, ((top - 1.) * 0.35).clamp(0., 0.6))
                } else {
                    (1., 0.)
                };
                for v in p {
                    let v = mix(v * k * bend, (top * bend).min(1.), white);
                    let v = if v <= 0.003_130_8 {
                        v * 12.92
                    } else {
                        1.055 * v.powf(1. / 2.4) - 0.055
                    };
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let a = (seed >> 16) as f32 / 65_536.;
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let b = (seed >> 16) as f32 / 65_536.;
                    out.push((v * 255. + 0.5 + (a + b - 1.) * 0.75).clamp(0., 255.) as u8);
                }
            }
        }
        out
    }
}
