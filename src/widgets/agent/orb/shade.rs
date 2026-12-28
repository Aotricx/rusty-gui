//! The pixels of the ball and of the light around it.
//!
//! The ball is worked out on a small square and stretched: its inside is soft, and the round edge
//! is cut by the canvas at the full resolution of the screen. On the web, skip the clear corners before
//! shading the light inside the ball.
use super::state::Colors;
use crate::{Color, scene::ImageData};
use std::sync::Arc;

/// The largest side of the small square. Bigger orbs stretch it further.
const MAX_SIDE: u32 = 256;
/// Side of the picture of the light around the ball. It is all blur.
const GLOW_SIDE: u32 = 64;

/// Pictures that take turns, so that a frame still on its way to the screen is left alone and no
/// new memory is needed.
#[derive(Debug, Default)]
pub(super) struct Reel(Vec<Arc<ImageData>>);
impl Reel {
    fn next(&mut self, side: u32, opaque: bool, paint: impl FnOnce(&mut [u8])) -> Arc<ImageData> {
        if self.0.first().is_some_and(|i| i.width() != side) {
            self.0.clear();
        }
        let free = self.0.iter_mut().position(|i| Arc::get_mut(i).is_some());
        let at = free.unwrap_or_else(|| {
            if self.0.len() >= 6 {
                self.0.remove(0);
            }
            self.0
                .push(Arc::new(ImageData::passing(side, side, opaque)));
            self.0.len() - 1
        });
        if let Some(image) = Arc::get_mut(&mut self.0[at]) {
            paint(image.repaint(opaque));
        }
        Arc::clone(&self.0[at])
    }
    /// How many pictures it holds.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// `sin` with `x` counted in turns, near enough for color.
#[inline(always)]
fn wave(x: f32) -> f32 {
    // Keep the same rounding at the boundaries of a turn.
    let up = x + 256.;
    let g = up - up.floor() - 0.5;
    let y = 16. * g * (g.abs() - 0.5);
    y + 0.225 * (y * y.abs() - y)
}
#[inline(always)]
fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}

/// Everything a frame of the ball depends on.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ball {
    /// Where each current is, in turns.
    pub phase: [f32; 6],
    /// Turn of the whole inside.
    pub spin: f32,
    pub stir: f32,
    pub flat: f32,
    /// How brightly the edge shines, `1` on a dark surface. On a light one it has to be darker
    /// than the inside instead, or the outline melts into the page.
    pub shine: f32,
    /// Low, middle and high part of the sound.
    pub sound: [f32; 3],
    pub colors: Colors,
}

/// The side of the small square for a ball `pixels` wide on the screen.
pub(super) fn side_for(pixels: f32) -> u32 {
    // Steps of eight, so that a swelling ball does not ask for a new size at every frame.
    (((pixels * 0.55 / 8.).ceil() as u32) * 8).clamp(24, MAX_SIDE)
}

/// A fold of silk: one crisp edge at zero, and a long soft fall to the other side.
#[inline(always)]
fn fold(at: f32, edge: f32, fall: f32) -> f32 {
    let q = at * if at > 0. { edge } else { fall };
    1. / (1. + q * q)
}

/// How the light falls on a point of the ball, and its color there in light.
#[inline(always)]
fn inside(ball: &Ball, x: f32, y: f32, z: f32, (sin, cos): (f32, f32)) -> [f32; 3] {
    let [deep, middle, second, bright] = ball.colors;
    let [p0, p1, p2, p3, p4, p5] = ball.phase;
    let [low, mid, high] = ball.sound;
    // Glass bends what is behind it: the pattern crowds together near the edge.
    let bend = 1. / (0.45 + 0.55 * z);
    let (bx, by) = (x * bend, y * bend);
    let (u, v) = (bx * cos - by * sin, bx * sin + by * cos);
    let warp = 0.10 + 0.12 * ball.stir + 0.10 * low;
    let a = wave(0.17 * u + 0.12 * v + p0 + warp * wave(0.27 * v + p1));
    let b = wave(0.22 * v - 0.13 * u + p2 + warp * 1.2 * wave(0.21 * u + p3 + 0.10 * a));
    let c = wave(0.27 * u - 0.24 * v + p4 + (0.15 + 0.12 * mid) * b);
    // Three sheets, one behind the other.
    let back = fold(0.7 * b - 0.5 * c + 0.25, 1.6, 1.1);
    let front = fold(0.8 * a + 0.55 * c + 0.3 * wave(0.35 * v + p5), 7., 1.5);
    let over = fold(0.85 * b + 0.45 * a - 0.35, 5., 1.9);
    let power = 0.80 + 0.35 * mid + 0.15 * ball.stir;
    let crest = front * front;
    let crest = crest * crest * (0.30 + 0.35 * high + 0.12 * ball.stir);
    let top = over * over;
    let top = top * top * (0.16 + 0.25 * high);
    // The light comes from above on the left.
    let lit = unit(0.62 * z - 0.34 * x - 0.60 * y + 0.12);
    let shade = 0.60 + 0.52 * lit;
    let rim = 1. - z;
    let rim = rim * rim;
    let edge = rim * rim;
    let under = unit(0.35 + y * 0.75 + x * 0.35) * rim;
    let gloss = unit(0.80 * z - 0.33 * x - 0.50 * y);
    let gloss = gloss * gloss;
    let gloss = gloss * gloss;
    let gloss = gloss * gloss;
    let gloss = 0.30 * gloss * gloss + 0.06 * gloss;
    let calm = 0.62 + 0.38 * lit;
    let color = (1. - 0.7 * ball.flat) * (0.25 + 0.75 * ball.shine);
    let dusk = 1. - 0.55 * rim * (1. - ball.shine);
    let halo = edge * 0.22 * ball.shine;
    let front = unit(front * 0.85 * power);
    let crest = unit((crest + top) * dusk);
    let channel = |k: usize| {
        let body = deep[k] + (middle[k] - deep[k]) * back;
        let body = body + (second[k] - body) * front;
        let body = body + (middle[k] * 1.25 - body) * over * 0.5;
        let body = body * shade * dusk;
        let body = body + (bright[k] - body) * crest;
        let even = middle[k] * calm;
        let body = body + (even - body) * ball.flat;
        let body = body + (second[k] * 0.75 + middle[k] * 0.25) * under * 0.9 * color;
        body + bright[k] * (halo + gloss) * (1. - 0.55 * ball.flat)
    };
    [channel(0), channel(1), channel(2)]
}

/// Display value of light. The square root is close to the display curve, and quick.
#[inline(always)]
fn display(x: f32, grain: f32) -> f32 {
    unit(x).sqrt() * 254. + grain
}

/// Less than one step of brightness, different from pixel to pixel: it hides the edges of the
/// steps in a slow gradient.
#[inline(always)]
fn grain(x: usize, y: f32) -> f32 {
    let g = 0.067_110_56 * x as f32 + y;
    let g = 52.982_918 * (g - g.floor());
    g - g.floor()
}

const ROW: usize = MAX_SIDE as usize;

impl Ball {
    /// A square full of the ball's color. The canvas cuts the circle out.
    pub fn round(&self, reel: &mut Reel, side: u32) -> Arc<ImageData> {
        reel.next(side, true, |rgba| {
            let n = side as usize;
            let step = 2. / side as f32;
            let turn = (std::f32::consts::TAU * self.spin).sin_cos();
            let mut row = [[0.; ROW]; 3];
            for (j, line) in rgba.chunks_exact_mut(n * 4).enumerate() {
                let y = (j as f32 + 0.5) * step - 1.;
                let seed = 0.005_837_15 * j as f32;
                let [r, g, b] = &mut row;
                let out = r[..n].iter_mut().zip(&mut g[..n]).zip(&mut b[..n]);
                for (i, ((r, g), b)) in out.enumerate() {
                    let x = (i as f32 + 0.5) * step - 1.;
                    // The canvas cuts a circle out of this square. Leave a few
                    // texels for its filter even on the edge of the smallest ball.
                    if cfg!(target_arch = "wasm32") && x * x + y * y > (1. + 3. * step).powi(2) {
                        continue;
                    }
                    let z = (1. - x * x - y * y).max(0.).sqrt();
                    let c = inside(self, x, y, z, turn);
                    let grain = grain(i, seed);
                    *r = display(c[0], grain);
                    *g = display(c[1], grain);
                    *b = display(c[2], grain);
                }
                pack(line, &row, n);
            }
        })
    }
    /// The color at one place of the ball, in radii from its middle.
    pub fn color_at(&self, x: f32, y: f32) -> Color {
        let z = (1. - x * x - y * y).max(0.).sqrt();
        let turn = (std::f32::consts::TAU * self.spin).sin_cos();
        let [r, g, b] = inside(self, x, y, z, turn).map(|v| display(v, 0.5) as u8);
        Color::rgb(r, g, b)
    }
    /// A drop whose outline follows the sound. The square is `1.3` times as wide as the ball.
    pub fn drop(&self, reel: &mut Reel, side: u32) -> Arc<ImageData> {
        reel.next(side, false, |rgba| {
            let n = side as usize;
            let step = 2. * DROP_ROOM / side as f32;
            let turn = (std::f32::consts::TAU * self.spin).sin_cos();
            let [low, mid, high] = self.sound;
            let [p0, p1, p2, _, p4, _] = self.phase.map(|p| (std::f32::consts::TAU * p).sin_cos());
            let calm = 1. - self.flat;
            // Two, three and five waves round the edge, each with its own part of the sound.
            let w2 = (0.018 + 0.030 * self.stir + 0.075 * low) * calm;
            let w3 = (0.014 + 0.026 * self.stir + 0.070 * mid) * calm;
            let w5 = (0.004 + 0.008 * self.stir + 0.050 * high) * calm;
            let mut row = [[0.; ROW]; 4];
            for (j, line) in rgba.chunks_exact_mut(n * 4).enumerate() {
                let y = (j as f32 + 0.5) * step - DROP_ROOM;
                let seed = 0.005_837_15 * j as f32;
                let [r, g, b, a] = &mut row;
                let out = r[..n].iter_mut().zip(&mut g[..n]);
                let out = out.zip(&mut b[..n]).zip(&mut a[..n]);
                for (i, (((r, g), b), a)) in out.enumerate() {
                    let x = (i as f32 + 0.5) * step - DROP_ROOM;
                    let far = (x * x + y * y).max(1e-6).sqrt();
                    // Waves round the edge from the direction alone, without an angle.
                    let (c1, s1) = (x / far, y / far);
                    let (c2, s2) = (c1 * c1 - s1 * s1, 2. * c1 * s1);
                    let (c3, s3) = (c2 * c1 - s2 * s1, s2 * c1 + c2 * s1);
                    let (c5, s5) = (c3 * c2 - s3 * s2, s3 * c2 + c3 * s2);
                    let edge = 1.
                        + w2 * (c2 * p0.1 + s2 * p0.0) * p2.1
                        + w3 * (c3 * p1.1 + s3 * p1.0)
                        + w5 * (c5 * p4.1 + s5 * p4.0);
                    if cfg!(target_arch = "wasm32") && far - edge >= step * 0.5 {
                        *a = 0.;
                        continue;
                    }
                    let near = far / edge;
                    let (x, y) = (x / edge, y / edge);
                    let z = (1. - near * near).max(0.).sqrt();
                    let c = inside(self, x, y, z, turn);
                    let grain = grain(i, seed);
                    *r = display(c[0], grain);
                    *g = display(c[1], grain);
                    *b = display(c[2], grain);
                    *a = unit((edge - far) / step + 0.5) * 255.;
                }
                let [r, g, b, a] = &row;
                for (i, px) in line.chunks_exact_mut(4).enumerate() {
                    px.copy_from_slice(&[r[i] as u8, g[i] as u8, b[i] as u8, a[i] as u8]);
                }
            }
        })
    }
    /// Threads of light on a clear ground. The square is `1.3` times as wide as the ball.
    pub fn threads(&self, reel: &mut Reel, side: u32, detail: u32) -> Arc<ImageData> {
        reel.next(side, false, |rgba| {
            let n = side as usize;
            let step = 2. * DROP_ROOM / side as f32;
            let phase = self.phase.map(|p| (std::f32::consts::TAU * p).sin_cos());
            let [low, mid, high] = self.sound;
            let calm = 1. - 0.75 * self.flat;
            let w2 = (0.075 + 0.05 * self.stir + 0.13 * low) * calm;
            let w3 = (0.035 + 0.05 * self.stir + 0.12 * mid) * calm;
            let w5 = 0.10 * high * calm;
            let thick = 0.011 + 0.010 * (low + mid) + 1.1 / detail as f32;
            // Light threads on a dark page, dark ones on a light page.
            let [deep, _, _, bright] = self.colors;
            let colors: Colors = std::array::from_fn(|c| {
                std::array::from_fn(|m| {
                    let own = self.colors[c][m];
                    own + (deep[m] - own) * 0.45 * (1. - self.shine)
                })
            });
            let to: [f32; 3] =
                std::array::from_fn(|m| deep[m] + (bright[m] - deep[m]) * self.shine);
            let around = 0.07 + 0.13 * self.shine;
            let mut row = [[0.; ROW]; 4];
            for (j, line) in rgba.chunks_exact_mut(n * 4).enumerate() {
                let y = (j as f32 + 0.5) * step - DROP_ROOM;
                let [r, g, b, a] = &mut row;
                let out = r[..n].iter_mut().zip(&mut g[..n]);
                let out = out.zip(&mut b[..n]).zip(&mut a[..n]);
                for (i, (((r, g), b), a)) in out.enumerate() {
                    let x = (i as f32 + 0.5) * step - DROP_ROOM;
                    let far = (x * x + y * y).max(1e-6).sqrt();
                    if cfg!(target_arch = "wasm32") && far >= DROP_ROOM {
                        *a = 0.;
                        continue;
                    }
                    let (c1, s1) = (x / far, y / far);
                    let (c2, s2) = (c1 * c1 - s1 * s1, 2. * c1 * s1);
                    let (c3, s3) = (c2 * c1 - s2 * s1, s2 * c1 + c2 * s1);
                    let (c5, s5) = (c3 * c2 - s3 * s2, s3 * c2 + c3 * s2);
                    let mut sum = [0.; 3];
                    let mut light = 0.;
                    let mut dark = 1.;
                    let mut k = 0;
                    while k < 4 {
                        let (p, q) = (phase[k], phase[(k + 2) % 6]);
                        let edge = 0.80
                            + w2 * (c2 * p.1 + s2 * p.0)
                            + w3 * (c3 * q.1 - s3 * q.0)
                            + w5 * (c5 * p.0 + s5 * p.1);
                        let d = (far - edge) / thick;
                        let core = 1. / (1. + d * d);
                        let haze = 1. / (1. + 0.035 * d * d);
                        let i = unit(core + around * haze);
                        let from = colors[1 + k % 2];
                        let white = core * core * 0.45;
                        let light_at = |m: usize| (from[m] + (to[m] - from[m]) * white) * i;
                        sum[0] += light_at(0);
                        sum[1] += light_at(1);
                        sum[2] += light_at(2);
                        light += i;
                        dark *= 1. - i;
                        k += 1;
                    }
                    let fill = 0.10 * unit((0.80 - far) * 4.);
                    let edge = unit((DROP_ROOM - far) * 5.);
                    let share = 1. / light.max(1e-4);
                    *r = display(sum[0] * share, 0.5);
                    *g = display(sum[1] * share, 0.5);
                    *b = display(sum[2] * share, 0.5);
                    *a = (1. - dark * (1. - fill)) * edge * 255.;
                }
                let [r, g, b, a] = &row;
                for (i, px) in line.chunks_exact_mut(4).enumerate() {
                    px.copy_from_slice(&[r[i] as u8, g[i] as u8, b[i] as u8, a[i] as u8]);
                }
            }
        })
    }
}
fn pack(line: &mut [u8], row: &[[f32; ROW]; 3], n: usize) {
    let [r, g, b] = row;
    let out = line.chunks_exact_mut(4);
    for (px, ((r, g), b)) in out.zip(r[..n].iter().zip(&g[..n]).zip(&b[..n])) {
        px.copy_from_slice(&[*r as u8, *g as u8, *b as u8, 255]);
    }
}

/// Half the width of the square around a drop, in radii of the ball.
pub(super) const DROP_ROOM: f32 = 1.3;

/// The light around the ball: `reach` is the half width of the picture in radii of the ball.
/// `open` takes light out of the middle, for a ball that can be looked through.
#[allow(clippy::too_many_arguments)]
pub(super) fn glow(
    reel: &mut Reel,
    colors: &Colors,
    strength: f32,
    reach: f32,
    sound: [f32; 3],
    spin: f32,
    open: f32,
) -> Arc<ImageData> {
    reel.next(GLOW_SIDE, false, |rgba| {
        let step = 2. * reach / GLOW_SIDE as f32;
        let (sin, cos) = (std::f32::consts::TAU * spin).sin_cos();
        let room = (reach - 0.9).max(0.05);
        let [low, mid, high] = sound;
        for (j, line) in rgba.chunks_exact_mut(GLOW_SIDE as usize * 4).enumerate() {
            let y = (j as f32 + 0.5) * step - reach;
            for (i, px) in line.chunks_exact_mut(4).enumerate() {
                let x = (i as f32 + 0.5) * step - reach;
                let far = (x * x + y * y).max(1e-6).sqrt();
                let (c1, s1) = ((x * cos + y * sin) / far, (y * cos - x * sin) / far);
                let (c2, s2) = (c1 * c1 - s1 * s1, 2. * c1 * s1);
                let c3 = c2 * c1 - s2 * s1;
                // Lower notes push the light out in two lobes, higher ones in three.
                let lobes = 1. + 0.22 * low * c2 + 0.20 * mid * c3 + 0.10 * high * s2;
                let fade = unit(1. - (far - 0.9) / (room * lobes));
                if cfg!(target_arch = "wasm32") && fade == 0. {
                    px[3] = 0;
                    continue;
                }
                let a = unit(strength * fade * fade * (0.35 + 0.65 * fade));
                let inner = unit(1.1 - far);
                let a = a * (1. - open * (0.35 + inner));
                let side = unit(0.5 + 0.5 * far * c1);
                let [_, middle, second, _] = colors;
                let channel =
                    |k: usize| display(middle[k] + (second[k] - middle[k]) * side, 0.5) as u8;
                px.copy_from_slice(&[channel(0), channel(1), channel(2), (a * 255. + 0.5) as u8]);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_follows_the_sine() {
        for i in -400..400 {
            let x = i as f32 * 0.013;
            let true_sine = (std::f32::consts::TAU * x).sin();
            assert!((wave(x) - true_sine).abs() < 0.002, "{x}");
        }
    }

    #[test]
    fn pictures_take_turns_without_new_memory() {
        let ball = Ball {
            phase: [0.; 6],
            spin: 0.,
            stir: 0.5,
            flat: 0.,
            shine: 1.,
            sound: [0.; 3],
            colors: [[0.2; 3], [0.4; 3], [0.6; 3], [0.9; 3]],
        };
        let mut reel = Reel::default();
        let mut shown = ball.round(&mut reel, 64);
        for _ in 0..20 {
            let next = ball.round(&mut reel, 64);
            assert_ne!(next.texture_id(), shown.texture_id());
            shown = next;
        }
        assert_eq!(reel.len(), 2);
        assert_eq!(shown.width(), 64);
    }
}
