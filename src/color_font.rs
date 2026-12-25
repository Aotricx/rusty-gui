//! Color emoji from the font of a Linux desktop. Noto Color Emoji holds them as pictures (`CBDT`
//! and `CBLC`) on most systems and as colored outlines (`COLR`, see `paint`) on Fedora.
//!
//! A cluster such as a flag, a skin tone or a family becomes one glyph through the ligatures of
//! the font's `GSUB` table. The picture nearest above the size asked for is made smaller.

mod paint;

use crate::image::decode_png;
use crate::scene::ImageData;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Largest font file read, in bytes.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Most rules read from one font.
const MAX_RULES: usize = 1 << 16;

/// Glyphs that follow the first one, and the glyph all of them become.
type Rule = (Vec<u16>, u16);

/// An emoji font, with its rules read out.
pub(crate) struct ColorFont {
    look: Look,
    /// Where the `cmap` subtable for all of Unicode is.
    cmap: usize,
    /// One map for each lookup of the font, in its order. The longest rule comes first.
    ligatures: Vec<HashMap<u16, Vec<Rule>>>,
}

/// What a font holds of its emoji.
enum Look {
    Pictures(Pictures),
    Outlines(Box<paint::Outlined>),
}

struct Pictures {
    data: Vec<u8>,
    cblc: usize,
    cbdt: usize,
    /// The strikes: pixels per em, and where each one's `BitmapSize` record is.
    strikes: Vec<(u8, usize)>,
}

/// One glyph at the size of its strike.
struct Picture<'a> {
    png: &'a [u8],
    ppem: f32,
    left: f32,
    /// From the baseline up to the top edge.
    top: f32,
    advance: f32,
}

/// A cluster drawn at the size asked for. Lengths are in its pixels.
pub(crate) struct Emoji {
    pub(crate) image: ImageData,
    pub(crate) left: i32,
    /// From the baseline up to the top edge.
    pub(crate) top: i32,
    pub(crate) advance: f32,
}

fn u8_at(d: &[u8], o: usize) -> Option<u8> {
    d.get(o).copied()
}
fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        d.get(o..o.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        d.get(o..o.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn i8_at(d: &[u8], o: usize) -> Option<f32> {
    u8_at(d, o).map(|b| f32::from(b as i8))
}
/// A 32-bit offset from `base`.
fn far(d: &[u8], base: usize, o: usize) -> Option<usize> {
    base.checked_add(u32_at(d, o)? as usize)
}
/// A 16-bit offset from `base`.
fn near(d: &[u8], base: usize, o: usize) -> Option<usize> {
    base.checked_add(u16_at(d, o)?.into())
}

impl Look {
    fn has(&self, glyph: u16) -> bool {
        match self {
            Self::Pictures(pictures) => pictures.picture(glyph, 1.).is_some(),
            Self::Outlines(outlines) => outlines.has(glyph),
        }
    }

    fn draw(&self, glyph: u16, px: f32) -> Option<Emoji> {
        match self {
            Self::Pictures(pictures) => pictures.draw(glyph, px),
            Self::Outlines(outlines) => outlines.draw(glyph, px),
        }
    }
}

impl Pictures {
    fn read(data: Vec<u8>, cblc: usize, cbdt: usize) -> Option<Self> {
        let d = &data[..];
        let strikes = (0..u32_at(d, cblc + 4)?.min(64) as usize)
            .map(|i| cblc + 8 + i * 48)
            // Color pictures have 32 bits for each pixel.
            .filter(|at| u8_at(d, at + 46) == Some(32))
            .filter_map(|at| Some((u8_at(d, at + 45).filter(|p| *p > 0)?, at)))
            .collect::<Vec<_>>();
        (!strikes.is_empty()).then_some(Self {
            data,
            cblc,
            cbdt,
            strikes,
        })
    }

    fn draw(&self, glyph: u16, px: f32) -> Option<Emoji> {
        let picture = self.picture(glyph, px)?;
        let scale = px / picture.ppem;
        let image = decode_png(picture.png).ok()?;
        let side = |pixels: u32| ((pixels as f32 * scale).round() as u32).max(1);
        Some(Emoji {
            image: resize(&image, side(image.width()), side(image.height()))?,
            left: (picture.left * scale).round() as i32,
            top: (picture.top * scale).round() as i32,
            advance: picture.advance * scale,
        })
    }

    fn picture(&self, glyph: u16, px: f32) -> Option<Picture<'_>> {
        let d = &self.data[..];
        let mut strikes: Vec<_> = self.strikes.iter().collect();
        strikes.sort_by_key(|(ppem, _)| {
            let ppem = f32::from(*ppem);
            (ppem < px, (ppem - px).abs() as u32)
        });
        strikes
            .into_iter()
            .find_map(|&(ppem, strike)| self.picture_in(d, glyph, f32::from(ppem), strike))
    }

    fn picture_in<'a>(
        &self,
        d: &'a [u8],
        glyph: u16,
        ppem: f32,
        strike: usize,
    ) -> Option<Picture<'a>> {
        let array = far(d, self.cblc, strike)?;
        let count = u32_at(d, strike + 8)?.min(u16::MAX.into()) as usize;
        let entry = (0..count).map(|i| array + i * 8).find(|&at| {
            u16_at(d, at).is_some_and(|first| first <= glyph)
                && u16_at(d, at + 2).is_some_and(|last| glyph <= last)
        })?;
        let index = usize::from(glyph - u16_at(d, entry)?);
        let sub = far(d, array, entry + 4)?;
        let (kind, form) = (u16_at(d, sub)?, u16_at(d, sub + 2)?);
        let images = far(d, self.cbdt, sub + 4)?;
        // Where the glyph is, and the measures all glyphs of the table share.
        let (at, shared) = match kind {
            1 => (far(d, images, sub + 8 + index * 4)?, None),
            2 => {
                let size = u32_at(d, sub + 8)? as usize;
                (
                    images.checked_add(size.checked_mul(index)?)?,
                    Some(sub + 12),
                )
            }
            3 => (near(d, images, sub + 8 + index * 2)?, None),
            4 => {
                let pairs = u32_at(d, sub + 8)?.min(u16::MAX.into()) as usize;
                let pair = (0..pairs)
                    .map(|i| sub + 12 + i * 4)
                    .find(|&at| u16_at(d, at) == Some(glyph))?;
                (near(d, images, pair + 2)?, None)
            }
            5 => {
                let size = u32_at(d, sub + 8)? as usize;
                let ids = u32_at(d, sub + 20)?.min(u16::MAX.into()) as usize;
                let place = (0..ids).find(|i| u16_at(d, sub + 24 + i * 2) == Some(glyph))?;
                (
                    images.checked_add(size.checked_mul(place)?)?,
                    Some(sub + 12),
                )
            }
            _ => return None,
        };
        // Height, width, left, top and advance, one byte each.
        let (measures, body) = match form {
            17 => (at, at + 5),
            18 => (at, at + 8),
            19 => (shared?, at),
            _ => return None,
        };
        let length = u32_at(d, body)? as usize;
        Some(Picture {
            png: d.get(body + 4..(body + 4).checked_add(length)?)?,
            ppem,
            left: i8_at(d, measures + 2)?,
            top: i8_at(d, measures + 3)?,
            advance: u8_at(d, measures + 4)?.into(),
        })
    }
}

impl ColorFont {
    pub(crate) fn read(data: Vec<u8>) -> Option<Self> {
        let d = &data[..];
        let table = |tag: &[u8; 4]| {
            (0..usize::from(u16_at(d, 4)?))
                .map(|i| 12 + i * 16)
                .find(|&at| d.get(at..at + 4) == Some(&tag[..]))
                .and_then(|at| far(d, 0, at + 8))
        };
        let map = table(b"cmap")?;
        let cmap = (0..usize::from(u16_at(d, map + 2)?))
            .filter_map(|i| far(d, map, map + 8 + i * 8))
            .find(|&at| u16_at(d, at) == Some(12))?;
        let ligatures = table(b"GSUB")
            .and_then(|gsub| ligatures(d, gsub))
            .unwrap_or_default();
        let look = match (table(b"CBLC"), table(b"CBDT")) {
            (Some(cblc), Some(cbdt)) => Look::Pictures(Pictures::read(data, cblc, cbdt)?),
            _ => Look::Outlines(Box::new(paint::Outlined::read(data)?)),
        };
        Some(Self {
            look,
            cmap,
            ligatures,
        })
    }

    fn data(&self) -> &[u8] {
        match &self.look {
            Look::Pictures(pictures) => &pictures.data,
            Look::Outlines(outlines) => outlines.data(),
        }
    }

    /// The glyph of one character. 0 stands for none.
    fn glyph(&self, ch: char) -> u16 {
        crate::ttf::lookup_cmap_format12(self.data(), self.cmap, ch.into()).unwrap_or(0)
    }

    /// The glyphs of a cluster, joined by the rules of the font. `None` when it has not all.
    fn glyphs(&self, cluster: &str) -> Option<Vec<u16>> {
        let mut glyphs = Vec::new();
        for ch in cluster.chars().filter(|c| *c != '\u{fe0f}') {
            glyphs.push(Some(self.glyph(ch)).filter(|g| *g != 0)?);
        }
        for lookup in &self.ligatures {
            let mut at = 0;
            while at < glyphs.len() {
                let rule = lookup.get(&glyphs[at]).and_then(|rules| {
                    rules
                        .iter()
                        .find(|(rest, _)| glyphs[at + 1..].starts_with(rest))
                });
                if let Some((rest, whole)) = rule {
                    glyphs.splice(at..=at + rest.len(), [*whole]);
                }
                at += 1;
            }
        }
        // Parts that do not join stand side by side, without the joiner.
        let joiner = self.glyph('\u{200d}');
        glyphs.retain(|g| *g != joiner);
        (!glyphs.is_empty()).then_some(glyphs)
    }

    /// Whether the font has pictures for all of `cluster`.
    pub(crate) fn has(&self, cluster: &str) -> bool {
        self.glyphs(cluster)
            .is_some_and(|glyphs| glyphs.iter().all(|g| self.look.has(*g)))
    }

    /// Draws `cluster` at `px` pixels per em.
    pub(crate) fn draw(&self, cluster: &str, px: f32) -> Option<Emoji> {
        if !(px.is_finite() && px > 0. && px <= 2048.) {
            return None;
        }
        let mut parts = Vec::new();
        let (mut pen, mut left, mut top) = (0f32, i32::MAX, i32::MIN);
        let (mut right, mut bottom) = (i32::MIN, i32::MAX);
        for glyph in self.glyphs(cluster)? {
            let part = self.look.draw(glyph, px)?;
            let (image, x, y) = (part.image, pen.round() as i32 + part.left, part.top);
            left = left.min(x);
            top = top.max(y);
            right = right.max(x + image.width() as i32);
            bottom = bottom.min(y - image.height() as i32);
            pen += part.advance;
            parts.push((x, y, image));
        }
        let image = match parts.len() {
            1 => parts.pop()?.2,
            _ => {
                let (width, height) = ((right - left) as usize, (top - bottom) as usize);
                let mut out = vec![0; width.checked_mul(height)?.checked_mul(4)?];
                for (x, y, image) in &parts {
                    let (x, y) = ((x - left) as usize, (top - y) as usize);
                    let row = image.width() as usize * 4;
                    for (i, line) in image.rgba().chunks_exact(row).enumerate() {
                        let at = ((y + i) * width + x) * 4;
                        out[at..at + row].copy_from_slice(line);
                    }
                }
                ImageData::new(width as u32, height as u32, out)?
            }
        };
        Some(Emoji {
            image,
            left,
            top,
            advance: pen,
        })
    }
}

/// The ligature rules of every lookup of a `GSUB` table.
fn ligatures(d: &[u8], gsub: usize) -> Option<Vec<HashMap<u16, Vec<Rule>>>> {
    let list = near(d, gsub, gsub + 8)?;
    let mut budget = MAX_RULES;
    let mut lookups = Vec::new();
    for i in 0..usize::from(u16_at(d, list)?) {
        let lookup = near(d, list, list + 2 + i * 2)?;
        let kind = u16_at(d, lookup)?;
        let mut rules = HashMap::<u16, Vec<Rule>>::new();
        for j in 0..usize::from(u16_at(d, lookup + 4)?) {
            let mut sub = near(d, lookup, lookup + 6 + j * 2)?;
            // An extension names the kind and place of the real subtable.
            let kind = if kind == 7 {
                let real = u16_at(d, sub + 2)?;
                sub = far(d, sub, sub + 4)?;
                real
            } else {
                kind
            };
            if kind != 4 || u16_at(d, sub) != Some(1) {
                continue;
            }
            let firsts = coverage(d, near(d, sub, sub + 2)?)?;
            for (k, first) in firsts.into_iter().enumerate() {
                let Some(set) = near(d, sub, sub + 6 + k * 2) else {
                    break;
                };
                for l in 0..usize::from(u16_at(d, set)?) {
                    budget = budget.checked_sub(1)?;
                    let rule = near(d, set, set + 2 + l * 2)?;
                    let parts = usize::from(u16_at(d, rule + 2)?);
                    let rest = (1..parts.min(64))
                        .map(|m| u16_at(d, rule + 2 + m * 2))
                        .collect::<Option<Vec<_>>>()?;
                    rules
                        .entry(first)
                        .or_default()
                        .push((rest, u16_at(d, rule)?));
                }
            }
        }
        for rules in rules.values_mut() {
            rules.sort_by_key(|(rest, _)| std::cmp::Reverse(rest.len()));
        }
        if !rules.is_empty() {
            lookups.push(rules);
        }
    }
    Some(lookups)
}

/// The glyphs of a coverage table, in its order.
fn coverage(d: &[u8], at: usize) -> Option<Vec<u16>> {
    let count = usize::from(u16_at(d, at + 2)?);
    match u16_at(d, at)? {
        1 => (0..count).map(|i| u16_at(d, at + 4 + i * 2)).collect(),
        2 => {
            let mut glyphs = Vec::new();
            for i in 0..count {
                let range = at + 4 + i * 6;
                glyphs.extend(u16_at(d, range)?..=u16_at(d, range + 2)?);
                if glyphs.len() > usize::from(u16::MAX) + 1 {
                    return None;
                }
            }
            Some(glyphs)
        }
        _ => None,
    }
}

/// For each of `to` pixels, the first of `from` pixels that counts and how much each one does.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.);
    (0..to)
        .map(|i| {
            let center = (i as f32 + 0.5) * ratio;
            let first = (center - reach).floor().max(0.) as usize;
            let last = ((center + reach).ceil() as usize).clamp(first + 1, from);
            let mut parts: Vec<f32> = (first..last)
                .map(|at| (1. - ((at as f32 + 0.5 - center) / reach).abs()).max(0.))
                .collect();
            let sum: f32 = parts.iter().sum();
            parts
                .iter_mut()
                .for_each(|part| *part /= sum.max(f32::EPSILON));
            (first, parts)
        })
        .collect()
}

/// The image at another size, smoothed. Colors count by how much of them shows.
fn resize(image: &ImageData, width: u32, height: u32) -> Option<ImageData> {
    let (from_w, from_h) = (image.width() as usize, image.height() as usize);
    let (to_w, to_h) = (width as usize, height as usize);
    if (from_w, from_h) == (to_w, to_h) {
        return Some(image.clone());
    }
    let mut across = vec![[0f32; 4]; to_w.checked_mul(from_h)?];
    let columns = weights(from_w, to_w);
    for (line, out) in image
        .rgba()
        .chunks_exact(from_w * 4)
        .zip(across.chunks_exact_mut(to_w))
    {
        for (out, (first, parts)) in out.iter_mut().zip(&columns) {
            for (pixel, part) in line[first * 4..].chunks_exact(4).zip(parts) {
                let alpha = f32::from(pixel[3]) * part;
                for channel in 0..3 {
                    out[channel] += f32::from(pixel[channel]) * alpha;
                }
                out[3] += alpha;
            }
        }
    }
    let mut out = Vec::with_capacity(to_w.checked_mul(to_h)?.checked_mul(4)?);
    for (first, parts) in weights(from_h, to_h) {
        for x in 0..to_w {
            let mut sum = [0f32; 4];
            for (row, part) in parts.iter().enumerate() {
                let pixel = across[(first + row) * to_w + x];
                for channel in 0..4 {
                    sum[channel] += pixel[channel] * part;
                }
            }
            let shown = sum[3].max(f32::EPSILON);
            for color in &sum[..3] {
                out.push((color / shown).round().clamp(0., 255.) as u8);
            }
            out.push(sum[3].round().clamp(0., 255.) as u8);
        }
    }
    ImageData::new(width, height, out)
}

/// Whether a cluster asks for a color picture: by its characters or by a variation selector.
fn colorful(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if cluster.contains('\u{fe0e}') {
        return false;
    }
    cluster.contains('\u{fe0f}')
        || matches!(first as u32,
            0x1f000..=0x1faff
            // Characters of the first plane that are pictures by themselves.
            | 0x231a..=0x231b | 0x23e9..=0x23ec | 0x23f0 | 0x23f3 | 0x25fd..=0x25fe
            | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267f | 0x2693 | 0x26a1 | 0x26aa..=0x26ab
            | 0x26bd..=0x26be | 0x26c4..=0x26c5 | 0x26ce | 0x26d4 | 0x26ea | 0x26f2..=0x26f3
            | 0x26f5 | 0x26fa | 0x26fd | 0x2705 | 0x270a..=0x270b | 0x2728 | 0x274c | 0x274e
            | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27b0 | 0x27bf | 0x2b1b..=0x2b1c
            | 0x2b50 | 0x2b55)
}

/// The installed picture font. The usual places come before a look through all fonts.
fn installed() -> Option<&'static ColorFont> {
    static FONT: OnceLock<Option<ColorFont>> = OnceLock::new();
    FONT.get_or_init(|| {
        let usual = [
            "/usr/share/fonts/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/google-noto-color-emoji-fonts/NotoColorEmoji.ttf",
            "/usr/share/fonts/google-noto-color-emoji-fonts/Noto-COLRv1.ttf",
        ];
        usual
            .iter()
            .find_map(|path| open(Path::new(path)))
            .or_else(|| {
                crate::font_fallback::system_font_files()
                    .iter()
                    .filter(|path| may_hold_emoji(path))
                    .find_map(|path| open(path))
            })
    })
    .as_ref()
}

/// Whether the names say so, of the file or of its folder: Fedora's font is `Noto-COLRv1.ttf`.
fn may_hold_emoji(path: &Path) -> bool {
    path.iter()
        .rev()
        .take(2)
        .any(|name| name.to_string_lossy().to_lowercase().contains("emoji"))
}

fn open(path: &Path) -> Option<ColorFont> {
    let usable = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE);
    ColorFont::read(usable.then(|| std::fs::read(path).ok()).flatten()?)
}

/// Whether the installed picture font draws `cluster`.
pub(crate) fn draws(cluster: &str) -> bool {
    colorful(cluster) && installed().is_some_and(|font| font.has(cluster))
}

/// `cluster` from the installed picture font.
pub(crate) fn draw(cluster: &str, px: f32) -> Option<Emoji> {
    installed()?.draw(cluster, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    fn long(value: usize) -> [u8; 4] {
        (value as u32).to_be_bytes()
    }

    /// A font of 10 pixels per em. The letters A to C are glyphs 1 to 3, each a square of 8
    /// pixels, red, green and blue. A followed by B is glyph 3.
    fn font() -> Vec<u8> {
        let mut cmap = words(&[0, 1, 3, 10]);
        cmap.extend(long(12));
        cmap.extend(words(&[12, 0]));
        cmap.extend([long(28), long(0), long(1)].concat());
        cmap.extend([long(65), long(67), long(1)].concat());

        let gsub = [
            &[1, 0, 0, 0, 10][..],
            &[1, 4],
            &[4, 0, 1, 8],
            &[1, 8, 1, 14],
            &[1, 1, 1],
            &[1, 4],
            &[3, 2, 2],
        ]
        .concat();

        let (mut cbdt, mut offsets) = (long(0x0003_0000).to_vec(), Vec::new());
        for color in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
            offsets.extend(long(cbdt.len() - 4));
            let png = crate::png::encode_png(8, 8, &color.repeat(64));
            cbdt.extend([8, 8, 1, 7, 10]);
            cbdt.extend(long(png.len()));
            cbdt.extend(png);
        }
        offsets.extend(long(cbdt.len() - 4));

        let mut cblc = [
            long(0x0003_0000),
            long(1),
            long(56),
            long(0),
            long(1),
            long(0),
        ]
        .concat();
        cblc.extend([0; 24]);
        cblc.extend(words(&[1, 3]));
        cblc.extend([10, 10, 32, 1]);
        cblc.extend(words(&[1, 3]));
        cblc.extend(long(8));
        cblc.extend(words(&[1, 17]));
        cblc.extend(long(4));
        cblc.extend(offsets);

        let tables = [
            (b"CBDT", cbdt),
            (b"CBLC", cblc),
            (b"GSUB", words(&gsub)),
            (b"cmap", cmap),
        ];
        let mut out = words(&[0, 1, tables.len() as u16, 0, 0, 0]);
        let mut at = out.len() + tables.len() * 16;
        for (tag, table) in &tables {
            out.extend(*tag);
            out.extend([long(0), long(at), long(table.len())].concat());
            at += table.len();
        }
        for (_, table) in tables {
            out.extend(table);
        }
        out
    }

    #[test]
    fn pictures_come_at_the_size_asked_for_and_join() {
        let font = ColorFont::read(font()).expect("font");
        let red = font.draw("A", 5.).expect("picture");
        assert_eq!((red.image.width(), red.image.height()), (4, 4));
        assert_eq!((red.left, red.top, red.advance), (1, 4, 5.));
        assert_eq!(red.image.rgba()[..4], [255, 0, 0, 255]);
        // Two letters with a rule of their own are one picture.
        let blue = font.draw("AB", 10.).expect("picture");
        assert_eq!((blue.image.width(), blue.advance), (8, 10.));
        assert_eq!(blue.image.rgba()[..4], [0, 0, 255, 255]);
        // Others stand side by side.
        let both = font.draw("BA", 10.).expect("picture");
        assert_eq!((both.image.width(), both.advance), (18, 20.));
        assert!(!font.has("D"));
    }

    #[test]
    fn a_damaged_picture_font_is_harmless() {
        let whole = font();
        for cut in (0..whole.len()).step_by(3) {
            if let Some(font) = ColorFont::read(whole[..cut].to_vec()) {
                let _ = font.draw("AB", 12.);
            }
            let mut wrong = whole.clone();
            wrong[cut] ^= 0xff;
            if let Some(font) = ColorFont::read(wrong) {
                let _ = font.draw("AB", 12.);
            }
        }
    }

    #[test]
    fn an_emoji_font_is_found_by_its_name_or_that_of_its_folder() {
        for (path, is) in [
            ("/usr/share/fonts/noto/NotoColorEmoji.ttf", true),
            (
                "/home/me/.fonts/noto-color-emoji-fonts/Noto-COLRv1.ttf",
                true,
            ),
            ("/usr/share/fonts/noto/NotoSans-Regular.ttf", false),
        ] {
            assert_eq!(may_hold_emoji(Path::new(path)), is, "{path}");
        }
    }

    #[test]
    fn only_emoji_are_drawn_in_color() {
        for text in [
            "\u{1f600}",
            "\u{2705}",
            "\u{2764}\u{fe0f}",
            "\u{1f1eb}\u{1f1f7}",
        ] {
            assert!(colorful(text), "{text}");
        }
        for text in ["a", "\u{2764}", "\u{1f600}\u{fe0e}", "\u{4e16}", ""] {
            assert!(!colorful(text), "{text}");
        }
    }
}
