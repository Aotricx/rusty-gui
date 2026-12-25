//! A picture in linear light with transparent parts, ready to be laid into the scene.
use rusty_gui::{Pixmap, Rect};
use std::sync::OnceLock;

/// The light of every display value.
fn lights() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| to_light(i as f32 / 255.)))
}
pub fn to_light(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Level {
    pub w: usize,
    pub h: usize,
    /// Color times coverage, and coverage.
    pub px: Vec<[f32; 4]>,
}
impl Level {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![[0.; 4]; w * h],
        }
    }
    fn at(&self, x: isize, y: isize) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.w as isize || y >= self.h as isize {
            return [0.; 4];
        }
        self.px[y as usize * self.w + x as usize]
    }
    /// The color at a place counted in pixels, with nothing outside.
    pub fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (fx, fy) = (x.floor(), y.floor());
        let (kx, ky) = (x - fx, y - fy);
        let (ix, iy) = (fx as isize, fy as isize);
        if ix < -1 || iy < -1 || ix >= self.w as isize || iy >= self.h as isize {
            return [0.; 4];
        }
        let (a, b) = (self.at(ix, iy), self.at(ix + 1, iy));
        let (c, d) = (self.at(ix, iy + 1), self.at(ix + 1, iy + 1));
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * kx;
            let low = c[i] + (d[i] - c[i]) * kx;
            top + (low - top) * ky
        })
    }
    /// Half as large, each pixel from the soft neighborhood it covers.
    fn half(&self) -> Self {
        const SOFT: [f32; 6] = [0.05, 0.15, 0.30, 0.30, 0.15, 0.05];
        let mut across = Self::new(self.w.div_ceil(2).max(1), self.h);
        for y in 0..self.h {
            for x in 0..across.w {
                let mut sum = [0.; 4];
                for (i, k) in SOFT.iter().enumerate() {
                    let p = self.at(x as isize * 2 + i as isize - 2, y as isize);
                    (0..4).for_each(|c| sum[c] += p[c] * k);
                }
                across.px[y * across.w + x] = sum;
            }
        }
        let mut out = Self::new(across.w, self.h.div_ceil(2).max(1));
        for y in 0..out.h {
            for x in 0..out.w {
                let mut sum = [0.; 4];
                for (i, k) in SOFT.iter().enumerate() {
                    let p = across.at(x as isize, y as isize * 2 + i as isize - 2);
                    (0..4).for_each(|c| sum[c] += p[c] * k);
                }
                out.px[y * out.w + x] = sum;
            }
        }
        out
    }
}

/// A part of a widget or a text at the size it is needed, and softer versions of it.
#[derive(Debug, Clone)]
pub struct Picture {
    /// The part of the logical plane it shows.
    pub view: Rect,
    pub scale: f32,
    pub levels: Vec<Level>,
}
impl Picture {
    pub fn new(map: &Pixmap, view: Rect) -> Self {
        let table = lights();
        let (w, h) = (map.width as usize, map.height as usize);
        let px = (map.data.chunks_exact(4))
            .map(|p| {
                let a = f32::from(p[3]) / 255.;
                [
                    table[p[0] as usize] * a,
                    table[p[1] as usize] * a,
                    table[p[2] as usize] * a,
                    a,
                ]
            })
            .collect();
        Self {
            view,
            scale: map.scale_factor,
            levels: vec![Level { w, h, px }],
        }
    }
    /// Makes softer versions until one is as soft as `blur` pixels.
    pub fn soften(&mut self, blur: f32) {
        while (1 << (self.levels.len() - 1)) < blur.ceil().max(1.) as usize {
            let Some(next) = self.levels.last().filter(|l| l.w > 2 && l.h > 2) else {
                return;
            };
            self.levels.push(next.half());
        }
    }
    /// The color at a logical place, `blur` pixels of the picture soft.
    pub fn sample(&self, x: f32, y: f32, blur: f32) -> [f32; 4] {
        let (x, y) = (
            (x - self.view.x) * self.scale,
            (y - self.view.y) * self.scale,
        );
        let deep = blur.max(1.).log2().min((self.levels.len() - 1) as f32);
        let (low, k) = (deep as usize, deep.fract());
        let get = |l: usize| {
            let shrink = 1. / (1 << l) as f32;
            self.levels[l].sample(x * shrink, y * shrink)
        };
        let a = get(low);
        if k < 0.01 || low + 1 >= self.levels.len() {
            return a;
        }
        let b = get(low + 1);
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
    }
}
