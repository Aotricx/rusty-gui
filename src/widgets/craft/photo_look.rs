use super::*;

/// One thing a [`PhotoLook`] changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoSetting {
    /// More or less light. 1 is two stops.
    Exposure,
    /// How far light and dark are apart.
    Contrast,
    /// Only the bright parts.
    Highlights,
    /// Only the dark parts.
    Shadows,
    /// From blue to orange.
    Warmth,
    /// From green to pink.
    Tint,
    /// How strong the colors are. −1 is black and white.
    Color,
    /// Lifts black, as on an old print.
    Fade,
    /// Darker corners, or brighter ones below 0.
    Vignette,
}
impl PhotoSetting {
    /// All of them, in the order people use them.
    pub const ALL: [Self; 9] = [
        Self::Exposure,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Warmth,
        Self::Tint,
        Self::Color,
        Self::Fade,
        Self::Vignette,
    ];
}

/// How a photo is developed: nine settings from −1 to 1 and a [`Grade`]. All of it at 0 leaves
/// the picture as it is.
///
/// ```
/// use rusty_gui::prelude::*;
/// use rusty_gui::scene::ImageData;
/// let gray = ImageData::from_solid(2, 2, Color::rgb(90, 90, 90));
/// let mut look = PhotoLook::default();
/// look.set(PhotoSetting::Exposure, 0.5);
/// assert!(look.apply(&gray).rgba()[0] > 90);
/// assert_eq!(PhotoLook::default().apply(&gray).rgba(), gray.rgba());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhotoLook {
    values: [f32; 9],
    /// The colors of the dark, the middle and the bright parts.
    pub grade: Grade,
}
impl PhotoLook {
    /// A setting, from −1 to 1.
    #[must_use]
    pub fn get(&self, what: PhotoSetting) -> f32 {
        self.values[what as usize]
    }
    /// Changes a setting.
    pub fn set(&mut self, what: PhotoSetting, value: f32) {
        self.values[what as usize] = if value.is_finite() {
            value.clamp(-1., 1.)
        } else {
            0.
        };
    }
    /// The same with one setting changed.
    #[must_use]
    pub fn with(mut self, what: PhotoSetting, value: f32) -> Self {
        self.set(what, value);
        self
    }
    /// The same with these colors for the dark, the middle and the bright parts.
    #[must_use]
    pub fn with_grade(mut self, grade: Grade) -> Self {
        self.grade = grade;
        self
    }
    /// What each of the 256 steps of red, green and blue becomes, before the strength of the
    /// colors and the corners.
    fn curves(&self) -> [[f32; 256]; 3] {
        let get = |what| self.get(what);
        let light = (get(PhotoSetting::Exposure) * 2.).exp2();
        let (warm, tint) = (get(PhotoSetting::Warmth), get(PhotoSetting::Tint));
        let gains = [
            1. + warm * 0.22 + tint * 0.1,
            1. + warm * 0.03 - tint * 0.14,
            1. - warm * 0.26 + tint * 0.1,
        ];
        let contrast = get(PhotoSetting::Contrast);
        let (high, low) = (get(PhotoSetting::Highlights), get(PhotoSetting::Shadows));
        let fade = get(PhotoSetting::Fade);
        let mut out = [[0.; 256]; 3];
        for (n, out) in out.iter_mut().enumerate() {
            for (i, out) in out.iter_mut().enumerate() {
                let v = i as f32 / 255.;
                let plain = light * gains[n];
                let mut v = if (plain - 1.).abs() < 1e-6 {
                    v
                } else {
                    // Light adds up in a straight line, not in the steps of a file. The bright
                    // end bends instead of breaking off.
                    let lin = v.powf(2.2) * plain;
                    let lin = if lin > 0.8 {
                        0.8 + 0.2 * (1. - (-(lin - 0.8) / 0.2).exp())
                    } else {
                        lin
                    };
                    lin.powf(1. / 2.2)
                };
                v += low * 0.55 * v * (1. - v).powi(3) * 1.6;
                v += high * 0.55 * (1. - v) * v.powi(3) * 1.6;
                if contrast >= 0. {
                    let bent = v * v * (3. - 2. * v);
                    v += (bent - v) * contrast * 1.4;
                } else {
                    v += (0.5 - v) * -contrast * 0.6;
                }
                v = self.grade.tone(v, n);
                v = if fade >= 0. {
                    v * (1. - fade * 0.22) + fade * 0.2
                } else {
                    v + fade * 0.2 * (1. - v)
                };
                *out = v.clamp(0., 1.);
            }
        }
        out
    }
    /// The picture developed this way, as large as it was.
    #[must_use]
    pub fn apply(&self, picture: &ImageData) -> ImageData {
        let (w, h) = (picture.width(), picture.height());
        let same = |rgba: Vec<u8>| {
            ImageData::new(w, h, rgba)
                .unwrap_or_else(|| ImageData::from_solid(1, 1, Color::rgba(0, 0, 0, 0)))
        };
        let mut rgba = picture.rgba().to_vec();
        if *self == Self::default() {
            return same(rgba);
        }
        let curves = self.curves();
        let color = self.get(PhotoSetting::Color);
        let strong = if color < 0. {
            1. + color
        } else {
            1. + color * 1.2
        };
        let corners = self.get(PhotoSetting::Vignette);
        let (ox, oy) = (w as f32 * 0.5, h as f32 * 0.5);
        let far = 1. / (ox * ox + oy * oy).max(1.);
        let row = (w as usize * 4).max(4);
        for (y, line) in rgba.chunks_exact_mut(row).enumerate() {
            let dy = (y as f32 + 0.5 - oy).powi(2);
            for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                let mut v = [0.; 3];
                for n in 0..3 {
                    v[n] = curves[n][usize::from(pixel[n])];
                }
                if strong != 1. {
                    let gray = v[0] * 0.2627 + v[1] * 0.678 + v[2] * 0.0593;
                    v = v.map(|v| gray + (v - gray) * strong);
                }
                if corners != 0. {
                    let d = ((x as f32 + 0.5 - ox).powi(2) + dy) * far;
                    let k = d * d * corners;
                    v = v.map(|v| {
                        if k > 0. {
                            v * (1. - k * 0.85)
                        } else {
                            v - (1. - v) * k * 0.7
                        }
                    });
                }
                for n in 0..3 {
                    pixel[n] = (v[n] * 255. + 0.5).clamp(0., 255.) as u8;
                }
            }
        }
        same(rgba)
    }
}

/// `picture` with no side longer than `most`, each new pixel the mean of those it stands for.
pub(super) fn smaller(picture: &Arc<ImageData>, most: u32) -> Arc<ImageData> {
    let (w, h) = (picture.width(), picture.height());
    let step = w.max(h).div_ceil(most.max(1));
    if step <= 1 {
        return picture.clone();
    }
    let from = picture.rgba();
    let (nw, nh) = ((w / step).max(1), (h / step).max(1));
    paint_pixels(nw, nh, |x, y| {
        let mut sum = [0_u32; 4];
        let mut count = 0;
        for dy in 0..step.min(h) {
            for dx in 0..step.min(w) {
                let (x, y) = ((x * step + dx).min(w - 1), (y * step + dy).min(h - 1));
                let at = (y as usize * w as usize + x as usize) * 4;
                for (sum, v) in sum.iter_mut().zip(&from[at..at + 4]) {
                    *sum += u32::from(*v);
                }
                count += 1;
            }
        }
        sum.map(|v| (v / count) as u8)
    })
}
/// The color between four pixels. Outside it is that of the edge.
pub(super) fn between(picture: &ImageData, x: f32, y: f32) -> [u8; 4] {
    let (w, h) = (picture.width() as i32, picture.height() as i32);
    let (x, y) = (x - 0.5, y - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    let rgba = picture.rgba();
    let at = |x: i32, y: i32| {
        let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
        let at = (y as usize * w as usize + x as usize) * 4;
        &rgba[at..at + 4]
    };
    let (a, b, c, d) = (at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1));
    std::array::from_fn(|i| {
        let mix = |a: u8, b: u8, k: f32| f32::from(a) + (f32::from(b) - f32::from(a)) * k;
        let (top, low) = (mix(a[i], b[i], fx), mix(c[i], d[i], fx));
        (top + (low - top) * fy + 0.5) as u8
    })
}
