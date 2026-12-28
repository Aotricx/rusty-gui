//! Pure-Rust sRGB color, OKLab / OKLCH perceptual color space, gamut mapping,
//! and WCAG 2.2 relative luminance & contrast ratio math.
//!
//! OKLab constants are Björn Ottosson's published perceptual color space matrices (2020).

use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
};

/// An 8-bit sRGB color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`, where `255` is fully opaque).
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    /// Pure opaque white.
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    /// Pure opaque black.
    pub const BLACK: Self = Self::rgb(0, 0, 0);

    /// Creates an opaque sRGB color.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Creates an sRGB color with an explicit alpha channel.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parses a `#rgb`, `#rrggbb`, or `#rrggbbaa` hex string.
    #[must_use]
    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.strip_prefix('#').unwrap_or(hex);
        if !s.is_ascii() {
            return None;
        }
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()?;
                let g = u8::from_str_radix(&s[1..2], 16).ok()?;
                let b = u8::from_str_radix(&s[2..3], 16).ok()?;
                Some(Self::rgb(r * 17, g * 17, b * 17))
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                let a = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }

    /// Formats the RGB channels as `#rrggbb`.
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Returns a copy with alpha multiplied by `alpha` (`0.0..=1.0`).
    #[must_use]
    pub fn with_alpha(self, alpha: f32) -> Self {
        let a = (f32::from(self.a) * alpha.clamp(0.0, 1.0)).round() as u8;
        Self { a, ..self }
    }

    /// Returns a copy with an explicit normalized opacity (`0.0..=1.0`).
    #[must_use]
    pub fn with_opacity(self, opacity: f32) -> Self {
        let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self { a, ..self }
    }

    /// Converts the sRGB channels into linear light `[0.0..=1.0]`.
    #[must_use]
    pub fn to_linear_rgb(self) -> [f32; 3] {
        [
            srgb_to_linear(f32::from(self.r) / 255.0),
            srgb_to_linear(f32::from(self.g) / 255.0),
            srgb_to_linear(f32::from(self.b) / 255.0),
        ]
    }

    /// Constructs an opaque sRGB color from linear RGB values in `[0.0..=1.0]`.
    #[must_use]
    pub fn from_linear_rgb(rgb: [f32; 3]) -> Self {
        let r = (linear_to_srgb(rgb[0].clamp(0.0, 1.0)) * 255.0).round() as u8;
        let g = (linear_to_srgb(rgb[1].clamp(0.0, 1.0)) * 255.0).round() as u8;
        let b = (linear_to_srgb(rgb[2].clamp(0.0, 1.0)) * 255.0).round() as u8;
        Self::rgb(r, g, b)
    }

    /// Linearly mixes `self` toward `other` by `t` (`0.0` = `self`, `1.0` = `other`) in sRGB.
    #[must_use]
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self::rgba(
            (f32::from(self.r) * inv + f32::from(other.r) * t).round() as u8,
            (f32::from(self.g) * inv + f32::from(other.g) * t).round() as u8,
            (f32::from(self.b) * inv + f32::from(other.b) * t).round() as u8,
            (f32::from(self.a) * inv + f32::from(other.a) * t).round() as u8,
        )
    }

    /// Composites `self` (source) over `dst` using standard Porter-Duff source-over blending.
    #[must_use]
    #[inline]
    pub fn blend_over(self, dst: Self) -> Self {
        if self.a == 255 {
            return self;
        }
        if self.a == 0 {
            return dst;
        }
        if dst.a == 255 {
            // Opaque backdrop (the common case): exact integer source-over, no divisions
            // by a float alpha. `255` is odd, so there are no rounding ties.
            let a = u32::from(self.a);
            let inv = 255 - a;
            // round(n / 255) without a division: exact for n <= 255 * 255.
            let mix = |s: u8, d: u8| {
                let t = u32::from(s) * a + u32::from(d) * inv + 128;
                ((t + (t >> 8)) >> 8) as u8
            };
            return Self::rgba(
                mix(self.r, dst.r),
                mix(self.g, dst.g),
                mix(self.b, dst.b),
                255,
            );
        }
        if dst.a == 0 {
            // Over nothing the source is the result (a layered foreground starts transparent).
            return self;
        }
        // Translucent over translucent, in integers: `total` is the result's alpha times
        // 255 * 255, so each channel is one division.
        let (sa, da) = (u32::from(self.a), u32::from(dst.a));
        let total = 255 * sa + da * (255 - sa);
        let mix = |s: u8, d: u8| -> u8 {
            let num = u32::from(s) * sa * 255 + u32::from(d) * da * (255 - sa);
            ((num + total / 2) / total).min(255) as u8
        };
        Self::rgba(
            mix(self.r, dst.r),
            mix(self.g, dst.g),
            mix(self.b, dst.b),
            ((total + 127) / 255).min(255) as u8,
        )
    }

    /// Computes WCAG 2.2 relative luminance in `[0.0..=1.0]`.
    #[must_use]
    pub fn relative_luminance(self) -> f32 {
        let [r, g, b] = self.to_linear_rgb();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Computes the WCAG 2.2 contrast ratio (`1.0..=21.0`) between two opaque colors.
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Converts this color into perceptual OKLCH space.
    #[must_use]
    pub fn to_oklch(self) -> Oklch {
        thread_local!(static SEEN: Memo<[u8; 3], Oklch> = const { Memo::new() });
        // The alpha plays no part in it.
        SEEN.with(|seen| {
            seen.of([self.r, self.g, self.b], || {
                linear_to_oklab(self.to_linear_rgb()).to_oklch()
            })
        })
    }

    /// Converts an OKLCH color into gamut-mapped sRGB, preserving lightness and hue.
    #[must_use]
    pub fn from_oklch(color: Oklch) -> Self {
        thread_local!(static SEEN: Memo<[u32; 3], Color> = const { Memo::new() });
        SEEN.with(|seen| {
            seen.of(color.bits(), || {
                let mapped = color.to_srgb_gamut();
                Self::from_linear_rgb(oklab_to_linear(mapped.to_oklab()))
            })
        })
    }
}

/// Perceptual OKLab coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    /// Perceptual lightness (`0.0..=1.0`).
    pub l: f32,
    /// Green-red axis.
    pub a: f32,
    /// Blue-yellow axis.
    pub b: f32,
}

impl Oklab {
    /// Converts OKLab coordinates into cylindrical OKLCH coordinates.
    #[must_use]
    pub fn to_oklch(self) -> Oklch {
        let c = self.a.hypot(self.b);
        let mut h = self.b.atan2(self.a).to_degrees();
        if h < 0.0 {
            h += 360.0;
        }
        Oklch {
            l: self.l,
            c,
            h: if c < 1e-4 { 0.0 } else { h },
        }
    }
}

/// Cylindrical perceptual OKLCH color coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness (`0.0..=1.0`).
    pub l: f32,
    /// Chroma (`>= 0.0`, sRGB stays under `~0.33`).
    pub c: f32,
    /// Hue angle in degrees (`0.0..360.0`).
    pub h: f32,
}

impl Oklch {
    /// Creates an OKLCH coordinate triple.
    #[must_use]
    pub fn new(l: f32, c: f32, h: f32) -> Self {
        let hue = h.rem_euclid(360.0);
        Self {
            l: l.clamp(0.0, 1.0),
            c: c.max(0.0),
            h: hue,
        }
    }

    /// Converts OKLCH to OKLab.
    #[must_use]
    pub fn to_oklab(self) -> Oklab {
        let rad = self.h.to_radians();
        Oklab {
            l: self.l,
            a: self.c * rad.cos(),
            b: self.c * rad.sin(),
        }
    }

    /// Returns `true` if this OKLCH color lies within the sRGB gamut.
    #[must_use]
    pub fn in_srgb_gamut(self) -> bool {
        const EPS: f32 = 1e-5;
        let rgb = oklab_to_linear(self.to_oklab());
        rgb.iter().all(|&v| (-EPS..=1.0 + EPS).contains(&v))
    }

    /// Binary-searches chroma downward at fixed lightness and hue until the color fits in sRGB.
    ///
    /// Keeping `l` and `h` fixed guarantees that 12-step theme scales never shift hue or step spacing
    /// near the edge of the sRGB gamut.
    #[must_use]
    pub fn to_srgb_gamut(self) -> Self {
        thread_local!(static SEEN: Memo<[u32; 3], Oklch> = const { Memo::new() });
        SEEN.with(|seen| seen.of(self.bits(), || self.fitted()))
    }
    fn bits(self) -> [u32; 3] {
        [self.l, self.c, self.h].map(f32::to_bits)
    }
    fn fitted(self) -> Self {
        let l = self.l.clamp(0.0, 1.0);
        if l <= 0.0 {
            return Self::new(0.0, 0.0, self.h);
        }
        if l >= 1.0 {
            return Self::new(1.0, 0.0, self.h);
        }
        let candidate = Self::new(l, self.c, self.h);
        if candidate.in_srgb_gamut() {
            return candidate;
        }
        let mut lo = 0.0_f32;
        let mut hi = candidate.c;
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            if Self::new(l, mid, self.h).in_srgb_gamut() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Self::new(l, lo, self.h)
    }
}

/// The last answers of a slow calculation. A widget that draws itself asks for the same few colors
/// in every frame, and the way from one space to another costs more than all the rest of a frame.
struct Memo<K, V>([Cell<Option<(K, V)>>; 256]);
impl<K: Copy + PartialEq + Hash, V: Copy> Memo<K, V> {
    const fn new() -> Self {
        Self([const { Cell::new(None) }; 256])
    }
    fn of(&self, key: K, work: impl FnOnce() -> V) -> V {
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        let slot = &self.0[hash.finish() as usize % self.0.len()];
        if let Some((_, value)) = slot.get().filter(|(known, _)| *known == key) {
            return value;
        }
        let value = work();
        slot.set(Some((key, value)));
        value
    }
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn linear_to_oklab([r, g, b]: [f32; 3]) -> Oklab {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    Oklab {
        l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    }
}

fn oklab_to_linear(lab: Oklab) -> [f32; 3] {
    let l = (lab.l + 0.396_337_78 * lab.a + 0.215_803_76 * lab.b).powi(3);
    let m = (lab.l - 0.105_561_346 * lab.a - 0.063_854_17 * lab.b).powi(3);
    let s = (lab.l - 0.089_484_18 * lab.a - 1.291_485_5 * lab.b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}
