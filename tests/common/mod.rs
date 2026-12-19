//! Seeded random scene generation shared by the rendering-pipeline tests.
#![allow(dead_code)]

use std::sync::Arc;

use rusty_gui::scene::{
    CirclePrim, ImageData, ImagePrim, LinePrim, Quad, Scene, SceneBuilder, Shadow, TextRun,
};
use rusty_gui::{Color, CornerRadii, FontWeight, LayerId, Point, Rect};

/// In-file xorshift64* generator (no external crates).
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() >> 33) as u32 % n.max(1)
    }
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
    pub fn color(&mut self, translucent: bool) -> Color {
        let a = if translucent && self.chance(50) {
            self.below(200) as u8 + 40
        } else {
            255
        };
        Color::rgba(
            self.below(256) as u8,
            self.below(256) as u8,
            self.below(256) as u8,
            a,
        )
    }
}

pub const SCENE_W: f32 = 320.0;
pub const SCENE_H: f32 = 240.0;

fn rand_rect(rng: &mut Rng, max_w: f32, max_h: f32) -> Rect {
    let w = rng.range(4.0, max_w);
    let h = rng.range(4.0, max_h);
    Rect::new(
        rng.range(-10.0, SCENE_W - w * 0.5),
        rng.range(-10.0, SCENE_H - h * 0.5),
        w,
        h,
    )
}

/// Records one random primitive (optionally wrapped in a clip/transform) into `b`.
pub fn random_primitive(b: &mut SceneBuilder, rng: &mut Rng, images: &[Arc<ImageData>]) {
    let kind = rng.below(10);
    let clip = rng.chance(25).then(|| rand_rect(rng, 160.0, 120.0));
    let shift = rng
        .chance(25)
        .then(|| Point::new(rng.range(-8.0, 8.0), rng.range(-8.0, 8.0)));
    let draw = |b: &mut SceneBuilder, rng: &mut Rng| match kind {
        0..=3 => {
            let r = rand_rect(rng, 120.0, 80.0);
            let radius = rng.range(0.0, 10.0);
            if rng.chance(50) {
                b.quad(Quad::filled(r, CornerRadii::all(radius), rng.color(true)));
            } else {
                b.quad(Quad::new(
                    r,
                    CornerRadii::all(radius),
                    rng.color(true),
                    rng.color(false),
                    rng.range(1.0, 3.0),
                ));
            }
        }
        4 => {
            let r = rand_rect(rng, 100.0, 60.0);
            b.shadow(Shadow::custom(
                r,
                CornerRadii::all(rng.range(0.0, 8.0)),
                Point::new(rng.range(-4.0, 4.0), rng.range(0.0, 6.0)),
                rng.range(2.0, 12.0),
                rng.range(0.0, 3.0),
                Color::rgba(0, 0, 0, 90),
            ));
        }
        5 | 6 => {
            const WORDS: [&str; 5] = ["Alpha", "Save changes", "Hello, world", "gW0", "Settings"];
            b.text(TextRun::new(
                WORDS[rng.below(5) as usize],
                Point::new(
                    rng.range(0.0, SCENE_W - 40.0),
                    rng.range(0.0, SCENE_H - 20.0),
                ),
                rng.range(11.0, 22.0),
                if rng.chance(50) {
                    FontWeight::Regular
                } else {
                    FontWeight::SemiBold
                },
                rng.color(false),
            ));
        }
        7 => {
            b.line(LinePrim::new(
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                rng.range(1.0, 4.0),
                rng.color(true),
            ));
        }
        8 => {
            b.circle(CirclePrim::new(
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                rng.range(2.0, 24.0),
                rng.color(true),
            ));
        }
        _ => {
            if let Some(image) = images.get(rng.below(images.len() as u32) as usize) {
                let r = rand_rect(rng, 64.0, 48.0);
                b.image(ImagePrim::new(
                    r,
                    CornerRadii::all(rng.range(0.0, 6.0)),
                    rng.range(0.4, 1.0),
                    image.clone(),
                ));
            }
        }
    };
    let layer = if rng.chance(10) {
        LayerId::POPOVER
    } else {
        LayerId::BASE
    };
    b.with_layer(layer, |b| {
        let mut inner = |b: &mut SceneBuilder| match shift {
            Some(s) => b.with_transform(s, |b| draw(b, rng)),
            None => draw(b, rng),
        };
        match clip {
            Some(c) => b.with_clip(c, |b| inner(b)),
            None => inner(b),
        }
    });
}

pub fn random_images(rng: &mut Rng) -> Vec<Arc<ImageData>> {
    (0..3)
        .map(|_| {
            let (w, h) = (2 + rng.below(6), 2 + rng.below(6));
            let mut bytes = Vec::new();
            for _ in 0..w * h {
                let c = rng.color(true);
                bytes.extend([c.r, c.g, c.b, c.a]);
            }
            Arc::new(ImageData::new(w, h, bytes).unwrap_or_else(|| panic!("valid image")))
        })
        .collect()
}

/// A seeded random scene of `count` primitives.
pub fn random_scene(seed: u64, count: usize) -> Scene {
    let mut rng = Rng::new(seed);
    let images = random_images(&mut rng);
    let mut b = SceneBuilder::with_background(Color::rgb(240, 240, 244));
    for _ in 0..count {
        random_primitive(&mut b, &mut rng, &images);
    }
    b.finish()
}
