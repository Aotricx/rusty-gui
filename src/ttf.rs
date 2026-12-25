//! Pure-Rust, zero-dependency TrueType (`.ttf` / `.ttc`) font parser and analytical
//! anti-aliased scanline rasterizer.
//!
//! Files with PostScript outlines (`.otf`, and most Chinese, Japanese and Korean fonts) are drawn from
//! their `CFF ` or `CFF2` table. Supports `head`, `hhea`, `hmtx`, `maxp`, `loca` (16-bit & 32-bit), `glyf` (simple &
//! compound glyphs), `cmap` (formats 4 & 12), and `kern` (pairs, in both layouts). `GPOS` pairs and
//! the designs of variable fonts are read on request. Outlines are flattened
//! adaptively from quadratic Bézier curves and rasterized using exact signed scanline area
//! coverage for crisp, FreeType-grade anti-aliasing at any logical size and HiDPI scale.

use crate::cff::{Outlines, Step};
use crate::font::file::FontFile;
use crate::pairs::Pairs;
use crate::shaping::{Glyph, Letter, Plan, Tables};
use crate::text::arabic::Script;
use crate::variation::Variation;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Components one compound glyph may expand to, over all nesting levels.
const MAX_COMPONENTS: usize = 256;
/// Largest glyph bitmap side and area rasterized; anything bigger is left blank.
const MAX_RASTER_SIDE: f32 = 8192.;
const MAX_RASTER_AREA: f32 = (1 << 24) as f32;
/// Kerning pairs read from one font.
const MAX_KERN_PAIRS: usize = 1 << 18;

/// A straight piece of an outline, from one point to another.
type Line = (f32, f32, f32, f32);

/// A single rasterized anti-aliased glyph bitmap in physical pixels.
#[derive(Debug, Clone)]
pub struct RasterGlyph {
    /// Width of the coverage bitmap in physical pixels.
    pub width: u32,
    /// Height of the coverage bitmap in physical pixels.
    pub height: u32,
    /// Horizontal bearing from pen origin to left edge of bitmap (physical pixels).
    pub offset_x: i32,
    /// Vertical offset from baseline (positive downward) to top edge of bitmap (physical pixels).
    pub offset_y: i32,
    /// Horizontal pen advance in physical pixels.
    pub advance: f32,
    /// Row-major coverage mask (`0..=255`), length `width * height`.
    pub coverage: Vec<u8>,
}

/// Parsed TrueType face referencing owned font file bytes.
pub struct TrueTypeFont {
    /// Shared by the faces of one collection file.
    data: Arc<FontFile>,
    units_per_em: u16,
    ascent: i16,
    descent: i16,
    line_gap: i16,
    index_to_loc_format: i16,
    num_hmetrics: u16,
    num_glyphs: u16,
    hmtx_off: usize,
    loca_off: usize,
    glyf_off: usize,
    cmap: Option<(u16, usize)>,
    /// Height of a lowercase letter without strokes above it, 0 when the file does not say.
    x_height: i16,
    kern_pairs: HashMap<(u16, u16), i16>,
    /// Where this face begins in its file.
    sfnt_off: usize,
    /// The design of a variable font that is drawn, when it is not the default one.
    variation: Option<Variation>,
    /// PostScript outlines, which a file has instead of `glyf` and `loca`.
    outlines: Option<Arc<Outlines>>,
    /// Pairs of the `GPOS` table, once [`Self::with_pairs`] has looked for them.
    pairs: Option<Pairs>,
    /// The lookups of each script, once a word of it was shaped.
    plans: [OnceLock<Plan>; Script::COUNT],
}

impl TrueTypeFont {
    /// Parses a `.ttf` file or the specified face index (`face_index`) inside a `.ttc` collection.
    #[must_use]
    pub fn from_bytes(data: Vec<u8>, face_index: usize) -> Option<Self> {
        Self::from_file(data.into(), face_index)
    }

    /// Parses the face `face_index` of a font file.
    pub(crate) fn from_file(data: FontFile, face_index: usize) -> Option<Self> {
        Self::read(Arc::new(data), face_index, false)
    }

    /// A font out of a document, which leaves out what the document says itself: the characters
    /// of its glyphs and how wide they are.
    pub(crate) fn embedded(data: Vec<u8>) -> Option<Self> {
        Self::read(Arc::new(data.into()), 0, true)
    }

    fn read(data: Arc<FontFile>, face_index: usize, part: bool) -> Option<Self> {
        let sfnt_off = if data.len() >= 12 && &data[0..4] == b"ttcf" {
            let num_fonts = read_u32(&data, 8)? as usize;
            if face_index >= num_fonts {
                return None;
            }
            read_u32(&data, 12 + face_index * 4)? as usize
        } else {
            0
        };

        let num_tables = read_u16(&data, sfnt_off + 4)? as usize;
        let mut tables: HashMap<[u8; 4], (usize, usize)> = HashMap::with_capacity(num_tables);
        for i in 0..num_tables {
            let rec = sfnt_off + 12 + i * 16;
            if rec + 16 > data.len() {
                return None;
            }
            let tag = [data[rec], data[rec + 1], data[rec + 2], data[rec + 3]];
            let offset = read_u32(&data, rec + 8)? as usize;
            let length = read_u32(&data, rec + 12)? as usize;
            if offset + length <= data.len() {
                tables.insert(tag, (offset, length));
            }
        }

        let (head_off, _) = *tables.get(b"head")?;
        // Behind the end there is nothing to read.
        let missing = part.then_some((data.len(), 0));
        let needed = |tag: &[u8; 4]| tables.get(tag).copied().or(missing);
        let (hhea_off, _) = needed(b"hhea")?;
        let (hmtx_off, _) = needed(b"hmtx")?;
        let (maxp_off, _) = *tables.get(b"maxp")?;
        let place = |tag: &[u8; 4]| tables.get(tag).map(|(at, _)| *at);
        let (loca_off, glyf_off, outlines) = match (place(b"loca"), place(b"glyf")) {
            (Some(loca), Some(glyf)) => (loca, glyf, None),
            _ => {
                let table = place(b"CFF ").or_else(|| place(b"CFF2"))?;
                (0, 0, Some(Arc::new(Outlines::new(&data, table)?)))
            }
        };
        let (cmap_off, _) = needed(b"cmap")?;

        let units_per_em = read_u16(&data, head_off + 18)?;
        if !(16..=16384).contains(&units_per_em) {
            return None;
        }
        let index_to_loc_format = read_i16(&data, head_off + 50)?;

        let of_lines = |at: usize| read_i16(&data, hhea_off + at).or(part.then_some(0));
        let (ascent, descent, line_gap) = (of_lines(4)?, of_lines(6)?, of_lines(8)?);
        let num_hmetrics = read_u16(&data, hhea_off + 34).or(part.then_some(0))?;
        let num_glyphs = read_u16(&data, maxp_off + 4)?;

        let x_height = tables
            .get(b"OS/2")
            .filter(|(off, _)| read_u16(&data, *off).is_some_and(|version| version >= 2))
            .and_then(|(off, _)| read_i16(&data, off + 86))
            .unwrap_or(0);
        let mut kern_pairs = HashMap::new();
        if let Some(&(kern_off, _)) = tables.get(b"kern") {
            parse_kern_table(&data, kern_off, &mut kern_pairs);
        }

        Some(Self {
            units_per_em,
            ascent,
            descent,
            line_gap,
            index_to_loc_format,
            num_hmetrics,
            num_glyphs,
            hmtx_off,
            loca_off,
            glyf_off,
            cmap: Self::select_cmap(&data, cmap_off),
            x_height,
            kern_pairs,
            sfnt_off,
            variation: None,
            outlines,
            pairs: None,
            plans: Default::default(),
            data,
        })
    }

    /// Kerns with the pairs of the `GPOS` table when the font has no `kern` table.
    pub(crate) fn with_pairs(mut self) -> Self {
        if self.kern_pairs.is_empty() {
            self.pairs = self
                .table(b"GPOS")
                .and_then(|gpos| Pairs::new(&self.data, gpos, self.table(b"GDEF")));
        }
        self
    }

    /// The file, and where a table begins in it.
    pub(crate) fn table_at(&self, tag: &[u8; 4]) -> Option<(&[u8], usize)> {
        Some((&self.data, self.table(tag)?))
    }
    /// How many glyphs the font has.
    pub(crate) fn glyphs(&self) -> u16 {
        self.num_glyphs
    }
    /// The outline of a glyph in font units, with `y` pointing up.
    pub(crate) fn outline(&self, glyph: u16) -> Vec<Step> {
        if let Some(outlines) = &self.outlines {
            return outlines.draw(&self.data, glyph, self.variation.as_ref());
        }
        let mut contours = Vec::new();
        let whole = [1., 0., 0., 1., 0., 0.];
        self.collect_contours(glyph, whole, 0, &mut { MAX_COMPONENTS }, &mut contours);
        let mut steps = Vec::new();
        for contour in &contours {
            let count = contour.len();
            let middle = |a: OutlinePoint, b: OutlinePoint| ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let Some(first) = contour
                .iter()
                .position(|p| p.on_curve)
                .or((count > 0).then_some(0))
            else {
                continue;
            };
            // Without a point on the curve it begins halfway between two that pull.
            let point = |n: usize| contour[(first + n) % count];
            let start = if point(0).on_curve {
                (point(0).x, point(0).y)
            } else {
                middle(point(count - 1), point(0))
            };
            steps.push(Step::Move(start.0, start.1));
            let mut at = start;
            let mut n = usize::from(point(0).on_curve);
            while n < count {
                let p = point(n);
                n += 1;
                if p.on_curve {
                    steps.push(Step::Line(p.x, p.y));
                    at = (p.x, p.y);
                    continue;
                }
                let end = if n == count {
                    start
                } else if point(n).on_curve {
                    n += 1;
                    (point(n - 1).x, point(n - 1).y)
                } else {
                    middle(p, point(n))
                };
                let pull = |from: f32, by: f32| from + (by - from) * 2. / 3.;
                steps.push(Step::Curve([
                    pull(at.0, p.x),
                    pull(at.1, p.y),
                    pull(end.0, p.x),
                    pull(end.1, p.y),
                    end.0,
                    end.1,
                ]));
                at = end;
            }
        }
        steps
    }

    fn table(&self, tag: &[u8; 4]) -> Option<usize> {
        let count = usize::from(read_u16(&self.data, self.sfnt_off + 4)?);
        let record = (0..count)
            .map(|n| self.sfnt_off + 12 + n * 16)
            .find(|&r| self.data.get(r..r + 4) == Some(tag.as_slice()))?;
        Some(read_u32(&self.data, record + 8)? as usize)
    }

    /// The PostScript name, which is what the system knows the face by. Not for the system's own
    /// hidden fonts, whose names begin with a dot.
    #[cfg(target_os = "macos")]
    pub(crate) fn name(&self) -> Option<String> {
        let data = &*self.data;
        let table = self.table(b"name")?;
        let text = table + usize::from(read_u16(data, table + 4)?);
        for n in 0..usize::from(read_u16(data, table + 2)?) {
            let record = table + 6 + n * 12;
            if read_u16(data, record + 6)? != 6 {
                continue;
            }
            let start = text + usize::from(read_u16(data, record + 10)?);
            let bytes = data.get(start..start + usize::from(read_u16(data, record + 8)?))?;
            let name: String = bytes
                .iter()
                .filter(|b| **b != 0)
                .map(|b| char::from(*b))
                .collect();
            let fits = (1..64).contains(&name.len()) && !name.starts_with('.');
            return (fits && name.bytes().all(|b| b.is_ascii_graphic())).then_some(name);
        }
        None
    }

    /// Room the font asks for after every letter at a size, in pixels (Apple's `trak` table).
    pub(crate) fn tracking(&self, size: f32) -> f32 {
        self.tracking_of(size).unwrap_or(0.)
    }
    fn tracking_of(&self, size: f32) -> Option<f32> {
        let data = &*self.data;
        let trak = self.table(b"trak")?;
        let list = trak + usize::from(read_u16(data, trak + 6)?);
        let tracks = usize::from(read_u16(data, list)?);
        let sizes = usize::from(read_u16(data, list + 2)?);
        let steps = trak + read_u32(data, list + 4)? as usize;
        // The normal track is number zero.
        let normal = (0..tracks)
            .map(|n| list + 8 + n * 8)
            .find(|&at| read_u32(data, at) == Some(0))?;
        let values = trak + usize::from(read_u16(data, normal + 6)?);
        let step = |n: usize| {
            let at = read_u32(data, steps + n * 4)? as i32 as f32 / 65536.;
            Some((at, f32::from(read_i16(data, values + n * 2)?)))
        };
        let mut before = step(0)?;
        let mut room = before.1;
        for n in 1..sizes {
            if size <= before.0 {
                break;
            }
            let next = step(n)?;
            let part = ((size - before.0) / (next.0 - before.0).max(0.01)).min(1.);
            room = before.1 + (next.1 - before.1) * part;
            before = next;
        }
        Some(room * size / f32::from(self.units_per_em.max(1)))
    }

    /// The same face in another design, such as `[(*b"wght", 700.)]`. Nothing when the font is
    /// not variable. The file is shared, not read again.
    pub(crate) fn varied(&self, axes: &[([u8; 4], f32)]) -> Option<Self> {
        let data = &self.data;
        let variation = Variation::new(data, |tag| self.table(tag), axes)?;
        Some(Self {
            data: Arc::clone(data),
            kern_pairs: self.kern_pairs.clone(),
            variation: Some(variation),
            outlines: self.outlines.clone(),
            pairs: self.pairs.clone(),
            plans: self.plans.clone(),
            ..*self
        })
    }

    /// The design of a variable font with letters of the usual weight. Some begin with a thin one.
    pub(crate) fn regular(self) -> Self {
        let usual = self.varied(&[(*b"wght", 400.)]);
        let moved = usual.filter(|f| f.variation.as_ref().is_some_and(|v| !v.is_default()));
        moved.unwrap_or(self)
    }

    /// Units per em from the `head` table.
    #[must_use]
    pub const fn units_per_em(&self) -> f32 {
        self.units_per_em as f32
    }

    /// Ascender height in pixels at `px_size`.
    #[must_use]
    pub fn ascent_px(&self, px_size: f32) -> f32 {
        (f32::from(self.ascent) / self.units_per_em()) * px_size
    }

    /// Descender depth (typically negative) in pixels at `px_size`.
    #[must_use]
    pub fn descent_px(&self, px_size: f32) -> f32 {
        (f32::from(self.descent) / self.units_per_em()) * px_size
    }

    /// Space the face asks for between lines, in pixels at `px_size`.
    #[must_use]
    pub fn line_gap_px(&self, px_size: f32) -> f32 {
        (f32::from(self.line_gap) / self.units_per_em()) * px_size
    }

    /// Height of a lowercase letter such as `x`, in pixels at `px_size`.
    #[must_use]
    pub fn x_height_px(&self, px_size: f32) -> f32 {
        if self.x_height > 0 {
            f32::from(self.x_height) / self.units_per_em() * px_size
        } else {
            px_size * 0.5
        }
    }

    /// Natural line height in pixels at `px_size`.
    #[must_use]
    pub fn line_height_px(&self, px_size: f32) -> f32 {
        let raw = (f32::from(self.ascent) - f32::from(self.descent) + f32::from(self.line_gap))
            / self.units_per_em()
            * px_size;
        raw.max(px_size * 1.2)
    }

    /// Maps a Unicode scalar value to a TrueType glyph index via `cmap` (format 12 or 4).
    #[must_use]
    pub fn glyph_index(&self, ch: char) -> u16 {
        let cp = ch as u32;
        let Some((fmt, sub_off)) = self.cmap else {
            return 0;
        };
        let gid = match fmt {
            12 => lookup_cmap_format12(&self.data, sub_off, cp).unwrap_or(0),
            4 if cp <= 0xFFFF => lookup_cmap_format4(&self.data, sub_off, cp as u16).unwrap_or(0),
            _ => 0,
        };
        if gid < self.num_glyphs { gid } else { 0 }
    }

    fn select_cmap(data: &[u8], cmap_off: usize) -> Option<(u16, usize)> {
        let num_subtables = read_u16(data, cmap_off + 2)?;

        let mut best_subtable: Option<(u16, usize)> = None;
        for i in 0..(num_subtables as usize) {
            let rec = cmap_off + 4 + i * 8;
            let Some(pid) = read_u16(data, rec) else {
                continue;
            };
            let Some(eid) = read_u16(data, rec + 2) else {
                continue;
            };
            let Some(sub_rel) = read_u32(data, rec + 4) else {
                continue;
            };
            let sub_off = cmap_off + sub_rel as usize;
            let Some(fmt) = read_u16(data, sub_off) else {
                continue;
            };
            if (pid == 3 && eid == 10 && fmt == 12) || (pid == 0 && fmt == 12) {
                best_subtable = Some((12, sub_off));
                break;
            }
            if ((pid == 3 && eid == 1) || pid == 0) && fmt == 4 {
                best_subtable = Some((4, sub_off));
            }
        }

        best_subtable
    }

    /// The glyph drawing `ch`, when this face has one with an outline (whitespace needs none).
    pub(crate) fn drawable(&self, ch: char) -> Option<u16> {
        let id = self.glyph_index(ch);
        (id != 0 && (ch.is_whitespace() || self.has_outline(id))).then_some(id)
    }

    /// Returns horizontal advance width in pixels for `glyph_id` at `px_size`.
    #[must_use]
    pub fn advance_px(&self, glyph_id: u16, px_size: f32) -> f32 {
        let scale = px_size / self.units_per_em();
        let idx = usize::from(glyph_id);
        let num_h = usize::from(self.num_hmetrics);
        let adv = if num_h == 0 {
            0
        } else if idx < num_h {
            read_u16(&self.data, self.hmtx_off + idx * 4).unwrap_or(0)
        } else {
            read_u16(&self.data, self.hmtx_off + (num_h - 1) * 4).unwrap_or(0)
        };
        let vary = |v: &Variation| v.advance(&self.data, glyph_id);
        (f32::from(adv) + self.variation.as_ref().map_or(0., vary)).max(0.) * scale
    }

    /// Returns horizontal kerning adjustment in pixels between two glyphs at `px_size`.
    #[must_use]
    pub fn kerning_px(&self, left: u16, right: u16, px_size: f32) -> f32 {
        let units = if let Some(pairs) = &self.pairs {
            pairs.between(&self.data, self.variation.as_ref(), left, right)
        } else {
            f32::from(self.kern_pairs.get(&(left, right)).copied().unwrap_or(0))
        };
        units / self.units_per_em() * px_size
    }

    /// Rasterizes `glyph_id` at physical pixel size `px_size` with optional synthetic emboldening
    /// (`extra_weight_px >= 0.0`) for Medium / SemiBold weights on single-file variable fonts.
    #[must_use]
    pub fn rasterize(&self, glyph_id: u16, px_size: f32, extra_weight_px: f32) -> RasterGlyph {
        let advance = self.advance_px(glyph_id, px_size);
        let contours = self.contours(glyph_id, px_size / self.units_per_em());
        rasterize_contours(contours, advance, extra_weight_px)
    }

    /// Several glyphs at their distances from the pen, in pixels with up positive, as one
    /// picture: letters that join have no seams between them.
    pub(crate) fn rasterize_word(
        &self,
        glyphs: &[(u16, f32, f32)],
        px_size: f32,
        extra_weight_px: f32,
    ) -> RasterGlyph {
        let scale = px_size / self.units_per_em();
        let mut contours = Vec::new();
        for &(id, x, y) in glyphs {
            for mut contour in self.contours(id, scale) {
                for line in &mut contour {
                    *line = (line.0 + x, line.1 - y, line.2 + x, line.3 - y);
                }
                contours.push(contour);
            }
        }
        rasterize_contours(contours, 0., extra_weight_px)
    }

    fn contours(&self, glyph_id: u16, scale: f32) -> Vec<Vec<Line>> {
        let mut contours = Vec::new();
        if let Some(outlines) = &self.outlines {
            let steps = outlines.draw(&self.data, glyph_id, self.variation.as_ref());
            contours.push(flatten_steps(&steps, scale));
        } else {
            let mut components = MAX_COMPONENTS;
            let mut points = Vec::new();
            self.collect_contours(
                glyph_id,
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                0,
                &mut components,
                &mut points,
            );
            let drawn = points.iter().filter(|c| !c.is_empty());
            contours.extend(drawn.map(|c| flatten_contour(c, scale)));
        }
        contours
    }

    /// The letters of a word as glyphs in the order they are read, in font units.
    pub(crate) fn shape(&self, letters: &[Letter], script: Script, rtl: bool) -> Vec<Glyph> {
        let tables = Tables {
            data: &self.data,
            gsub: self.table(b"GSUB"),
            gpos: self.table(b"GPOS"),
            gdef: self.table(b"GDEF"),
            design: self.variation.as_ref(),
        };
        let plan = self.plans[script as usize].get_or_init(|| tables.plan(script));
        tables.shape(
            plan,
            letters,
            rtl,
            |c| self.glyph_index(c),
            |id| self.advance_px(id, self.units_per_em()),
            |id| {
                let (at, _) = self
                    .glyph_data_range(id)
                    .filter(|_| self.outlines.is_none())?;
                let edge = |field| read_i16(&self.data, at + field).map(f32::from);
                Some((edge(2)? + edge(6)?) * 0.5)
            },
        )
    }

    /// `true` when `glyph_id` has outline data (empty glyphs such as spaces,
    /// and bitmap-only emoji glyphs, have none).
    #[must_use]
    pub fn has_outline(&self, glyph_id: u16) -> bool {
        if let Some(outlines) = &self.outlines {
            return outlines.has(&self.data, glyph_id);
        }
        self.glyph_data_range(glyph_id).is_some()
    }

    fn glyph_data_range(&self, glyph_id: u16) -> Option<(usize, usize)> {
        if glyph_id >= self.num_glyphs {
            return None;
        }
        let idx = usize::from(glyph_id);
        let (off0, off1) = if self.index_to_loc_format == 0 {
            let a = usize::from(read_u16(&self.data, self.loca_off + idx * 2)?) * 2;
            let b = usize::from(read_u16(&self.data, self.loca_off + (idx + 1) * 2)?) * 2;
            (a, b)
        } else {
            let a = read_u32(&self.data, self.loca_off + idx * 4)? as usize;
            let b = read_u32(&self.data, self.loca_off + (idx + 1) * 4)? as usize;
            (a, b)
        };
        if off1 <= off0 {
            return None;
        }
        let start = self.glyf_off + off0;
        let end = self.glyf_off + off1;
        if end <= self.data.len() {
            Some((start, end))
        } else {
            None
        }
    }

    fn collect_contours(
        &self,
        glyph_id: u16,
        transform: [f32; 6],
        depth: u8,
        components: &mut usize,
        out: &mut Vec<Vec<OutlinePoint>>,
    ) {
        if depth > 6 {
            return;
        }
        let Some((start, end)) = self.glyph_data_range(glyph_id) else {
            return;
        };
        let Some(num_contours) = read_i16(&self.data, start) else {
            return;
        };
        if num_contours > 0 {
            parse_simple_glyph(
                &self.data[start..end],
                num_contours as usize,
                transform,
                |ends, xs, ys| {
                    if let Some(v) = &self.variation {
                        v.outline(&self.data, glyph_id, ends, xs, ys);
                    }
                },
                out,
            );
        } else if num_contours < 0 {
            self.parse_compound_glyph(glyph_id, start..end, transform, depth, components, out);
        }
    }

    fn parse_compound_glyph(
        &self,
        glyph_id: u16,
        bytes: std::ops::Range<usize>,
        parent: [f32; 6],
        depth: u8,
        components: &mut usize,
        out: &mut Vec<Vec<OutlinePoint>>,
    ) {
        const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
        const ARGS_ARE_XY_VALUES: u16 = 0x0002;
        const WE_HAVE_A_SCALE: u16 = 0x0008;
        const MORE_COMPONENTS: u16 = 0x0020;
        const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
        const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;

        let slice = &self.data[bytes];
        // The parts, their first four numbers of transform, and where each one goes.
        let (mut parts, mut xs, mut ys) = (Vec::new(), Vec::new(), Vec::new());
        let mut pos = 10usize;
        while let Some(flags) = read_u16(slice, pos) {
            let Some(sub_glyph) = read_u16(slice, pos + 2) else {
                break;
            };
            pos += 4;

            let (dx, dy) = if (flags & ARG_1_AND_2_ARE_WORDS) != 0 {
                let Some(a1) = read_i16(slice, pos) else {
                    break;
                };
                let Some(a2) = read_i16(slice, pos + 2) else {
                    break;
                };
                pos += 4;
                if (flags & ARGS_ARE_XY_VALUES) != 0 {
                    (f32::from(a1), f32::from(a2))
                } else {
                    (0.0, 0.0)
                }
            } else {
                if pos + 2 > slice.len() {
                    break;
                }
                let a1 = slice[pos] as i8;
                let a2 = slice[pos + 1] as i8;
                pos += 2;
                if (flags & ARGS_ARE_XY_VALUES) != 0 {
                    (f32::from(a1), f32::from(a2))
                } else {
                    (0.0, 0.0)
                }
            };

            let (mut a, mut b, mut c, mut d) = (1.0_f32, 0.0_f32, 0.0_f32, 1.0_f32);
            if (flags & WE_HAVE_A_SCALE) != 0 {
                let Some(s) = read_i16(slice, pos) else {
                    break;
                };
                pos += 2;
                let sf = f32::from(s) / 16384.0;
                a = sf;
                d = sf;
            } else if (flags & WE_HAVE_AN_X_AND_Y_SCALE) != 0 {
                let Some(sx) = read_i16(slice, pos) else {
                    break;
                };
                let Some(sy) = read_i16(slice, pos + 2) else {
                    break;
                };
                pos += 4;
                a = f32::from(sx) / 16384.0;
                d = f32::from(sy) / 16384.0;
            } else if (flags & WE_HAVE_A_TWO_BY_TWO) != 0 {
                let Some(m0) = read_i16(slice, pos) else {
                    break;
                };
                let Some(m1) = read_i16(slice, pos + 2) else {
                    break;
                };
                let Some(m2) = read_i16(slice, pos + 4) else {
                    break;
                };
                let Some(m3) = read_i16(slice, pos + 6) else {
                    break;
                };
                pos += 8;
                a = f32::from(m0) / 16384.0;
                b = f32::from(m1) / 16384.0;
                c = f32::from(m2) / 16384.0;
                d = f32::from(m3) / 16384.0;
            }

            if *components == 0 {
                break;
            }
            *components -= 1;
            parts.push((sub_glyph, [a, b, c, d]));
            xs.push(dx);
            ys.push(dy);

            if (flags & MORE_COMPONENTS) == 0 {
                break;
            }
        }
        if let Some(v) = &self.variation {
            v.outline(&self.data, glyph_id, &[], &mut xs, &mut ys);
        }
        for (((sub_glyph, [a, b, c, d]), dx), dy) in parts.into_iter().zip(xs).zip(ys) {
            let combined = mul_affine(parent, [a, b, c, d, dx, dy]);
            self.collect_contours(sub_glyph, combined, depth + 1, components, out);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct OutlinePoint {
    x: f32,
    y: f32,
    on_curve: bool,
}

fn mul_affine(p: [f32; 6], l: [f32; 6]) -> [f32; 6] {
    [
        p[0] * l[0] + p[2] * l[1],
        p[1] * l[0] + p[3] * l[1],
        p[0] * l[2] + p[2] * l[3],
        p[1] * l[2] + p[3] * l[3],
        p[0] * l[4] + p[2] * l[5] + p[4],
        p[1] * l[4] + p[3] * l[5] + p[5],
    ]
}

fn parse_simple_glyph(
    slice: &[u8],
    num_contours: usize,
    transform: [f32; 6],
    vary: impl FnOnce(&[usize], &mut [f32], &mut [f32]),
    out: &mut Vec<Vec<OutlinePoint>>,
) {
    let mut pos = 10usize;
    let mut end_pts = Vec::with_capacity(num_contours);
    for _ in 0..num_contours {
        let Some(ep) = read_u16(slice, pos) else {
            return;
        };
        end_pts.push(usize::from(ep));
        pos += 2;
    }
    let Some(&last_pt) = end_pts.last() else {
        return;
    };
    let num_points = last_pt + 1;

    let Some(inst_len) = read_u16(slice, pos) else {
        return;
    };
    pos += 2 + usize::from(inst_len);
    if pos > slice.len() {
        return;
    }

    // Parse point flags.
    let mut flags = Vec::with_capacity(num_points);
    while flags.len() < num_points {
        if pos >= slice.len() {
            return;
        }
        let flag = slice[pos];
        pos += 1;
        flags.push(flag);
        if (flag & 0x08) != 0 {
            if pos >= slice.len() {
                return;
            }
            let repeat = usize::from(slice[pos]);
            pos += 1;
            for _ in 0..repeat {
                if flags.len() < num_points {
                    flags.push(flag);
                }
            }
        }
    }

    // Parse X coordinates.
    let mut xs = Vec::with_capacity(num_points);
    let mut cur_x: i32 = 0;
    for &flag in &flags {
        let short = (flag & 0x02) != 0;
        let same_or_pos = (flag & 0x10) != 0;
        if short {
            if pos >= slice.len() {
                return;
            }
            let dx = i32::from(slice[pos]);
            pos += 1;
            cur_x += if same_or_pos { dx } else { -dx };
        } else if !same_or_pos {
            let Some(dx) = read_i16(slice, pos) else {
                return;
            };
            pos += 2;
            cur_x += i32::from(dx);
        }
        xs.push(cur_x as f32);
    }

    // Parse Y coordinates.
    let mut ys = Vec::with_capacity(num_points);
    let mut cur_y: i32 = 0;
    for &flag in &flags {
        let short = (flag & 0x04) != 0;
        let same_or_pos = (flag & 0x20) != 0;
        if short {
            if pos >= slice.len() {
                return;
            }
            let dy = i32::from(slice[pos]);
            pos += 1;
            cur_y += if same_or_pos { dy } else { -dy };
        } else if !same_or_pos {
            let Some(dy) = read_i16(slice, pos) else {
                return;
            };
            pos += 2;
            cur_y += i32::from(dy);
        }
        ys.push(cur_y as f32);
    }

    vary(&end_pts, &mut xs, &mut ys);

    let mut start_idx = 0usize;
    for end_idx in end_pts {
        if end_idx >= num_points || end_idx < start_idx {
            break;
        }
        let mut contour = Vec::with_capacity(end_idx - start_idx + 1);
        for i in start_idx..=end_idx {
            let x = xs[i];
            let y = ys[i];
            let tx = transform[0] * x + transform[2] * y + transform[4];
            let ty = transform[1] * x + transform[3] * y + transform[5];
            contour.push(OutlinePoint {
                x: tx,
                y: ty,
                on_curve: (flags[i] & 0x01) != 0,
            });
        }
        out.push(contour);
        start_idx = end_idx + 1;
    }
}

/// Flattens a TrueType quadratic contour into pixel-space line segments (Y flipped downward).
fn flatten_contour(contour: &[OutlinePoint], scale: f32) -> Vec<(f32, f32, f32, f32)> {
    let n = contour.len();
    if n < 2 {
        return Vec::new();
    }
    let to_px = |p: OutlinePoint| (p.x * scale, -p.y * scale);

    // Find starting on-curve point (or synthesize midpoint between last & first if both off-curve).
    let (start_pt, start_idx) = if let Some(idx) = contour.iter().position(|p| p.on_curve) {
        (to_px(contour[idx]), idx)
    } else {
        let a = to_px(contour[n - 1]);
        let b = to_px(contour[0]);
        (((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5), 0usize)
    };

    let mut segs = Vec::new();
    let mut cur = start_pt;
    let mut i = 1usize;
    let total = if contour[start_idx].on_curve {
        n
    } else {
        n + 1
    };

    while i <= total {
        let p = contour[(start_idx + i) % n];
        let p_px = to_px(p);
        if p.on_curve {
            segs.push((cur.0, cur.1, p_px.0, p_px.1));
            cur = p_px;
            i += 1;
        } else {
            let next = contour[(start_idx + i + 1) % n];
            let next_px = to_px(next);
            let end = if next.on_curve {
                i += 2;
                next_px
            } else {
                i += 1;
                ((p_px.0 + next_px.0) * 0.5, (p_px.1 + next_px.1) * 0.5)
            };
            flatten_quad(cur, p_px, end, 0, &mut segs);
            cur = end;
        }
    }

    if (cur.0 - start_pt.0).abs() > 1e-4 || (cur.1 - start_pt.1).abs() > 1e-4 {
        segs.push((cur.0, cur.1, start_pt.0, start_pt.1));
    }
    segs
}

/// The straight pieces of a PostScript outline in pixels, with `y` pointing down.
fn flatten_steps(steps: &[Step], scale: f32) -> Vec<(f32, f32, f32, f32)> {
    let px = |x: f32, y: f32| (x * scale, -y * scale);
    let mut segs = Vec::with_capacity(steps.len() * 4);
    let (mut start, mut at) = ((0., 0.), (0., 0.));
    let mut line = |from: &mut (f32, f32), to: (f32, f32)| {
        if *from != to {
            segs.push((from.0, from.1, to.0, to.1));
        }
        *from = to;
    };
    for step in steps {
        match *step {
            Step::Move(x, y) => {
                line(&mut at, start);
                start = px(x, y);
                at = start;
            }
            Step::Line(x, y) => line(&mut at, px(x, y)),
            Step::Curve([ax, ay, bx, by, x, y]) => {
                let (p, a, b, end) = (at, px(ax, ay), px(bx, by), px(x, y));
                // How far the curve bends away from a line decides into how many it is cut.
                let bend = |p: f32, a: f32, b: f32, e: f32| {
                    (p - 2. * a + b).abs().max((a - 2. * b + e).abs())
                };
                let far = bend(p.0, a.0, b.0, end.0).max(bend(p.1, a.1, b.1, end.1));
                let parts = (far * 6.).sqrt().ceil().clamp(1., 64.);
                for n in 1..parts as usize {
                    let t = n as f32 / parts;
                    let u = 1. - t;
                    let mix = |p: f32, a: f32, b: f32, e: f32| {
                        u * u * u * p + 3. * u * u * t * a + 3. * u * t * t * b + t * t * t * e
                    };
                    let to = (mix(p.0, a.0, b.0, end.0), mix(p.1, a.1, b.1, end.1));
                    line(&mut at, to);
                }
                line(&mut at, end);
            }
        }
    }
    line(&mut at, start);
    segs
}

fn flatten_quad(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    depth: u8,
    out: &mut Vec<(f32, f32, f32, f32)>,
) {
    // Midpoint deviation check (0.12px flatness tolerance produces smooth curves).
    let mx = (p0.0 + 2.0 * p1.0 + p2.0) * 0.25;
    let my = (p0.1 + 2.0 * p1.1 + p2.1) * 0.25;
    let lx = (p0.0 + p2.0) * 0.5;
    let ly = (p0.1 + p2.1) * 0.5;
    let err_sq = (mx - lx) * (mx - lx) + (my - ly) * (my - ly);
    if err_sq <= 0.015 || depth >= 7 {
        out.push((p0.0, p0.1, p2.0, p2.1));
        return;
    }
    let q0 = ((p0.0 + p1.0) * 0.5, (p0.1 + p1.1) * 0.5);
    let q1 = ((p1.0 + p2.0) * 0.5, (p1.1 + p2.1) * 0.5);
    let r = ((q0.0 + q1.0) * 0.5, (q0.1 + q1.1) * 0.5);
    flatten_quad(p0, q0, r, depth + 1, out);
    flatten_quad(r, q1, p2, depth + 1, out);
}

/// Paints closed outlines in pixels, with y pointing down from the baseline.
fn rasterize_contours(contours: Vec<Vec<Line>>, advance: f32, extra_weight_px: f32) -> RasterGlyph {
    if contours.iter().all(Vec::is_empty) {
        return RasterGlyph {
            width: 0,
            height: 0,
            offset_x: 0,
            offset_y: 0,
            advance,
            coverage: Vec::new(),
        };
    }

    // Convert contours into pixel coordinates with Y pointing downward from baseline (y = 0).
    let mut edges: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for segs in contours {
        for (x0, y0, x1, y1) in segs {
            min_x = min_x.min(x0).min(x1);
            max_x = max_x.max(x0).max(x1);
            min_y = min_y.min(y0).min(y1);
            max_y = max_y.max(y0).max(y1);
            if (y0 - y1).abs() > 1e-6 {
                edges.push((x0, y0, x1, y1));
            }
        }
    }

    let (w, h) = (max_x - min_x, max_y - min_y);
    // False for NaN and infinities too.
    let fits = w <= MAX_RASTER_SIDE
        && h <= MAX_RASTER_SIDE
        && w * h <= MAX_RASTER_AREA
        && min_x.abs() <= 1e6
        && min_y.abs() <= 1e6;
    if edges.is_empty() || !fits {
        return RasterGlyph {
            width: 0,
            height: 0,
            offset_x: 0,
            offset_y: 0,
            advance,
            coverage: Vec::new(),
        };
    }

    let pad_right = extra_weight_px.ceil().max(0.0) as i32 + 1;
    let ix0 = min_x.floor() as i32 - 1;
    let iy0 = min_y.floor() as i32 - 1;
    let ix1 = max_x.ceil() as i32 + pad_right;
    let iy1 = max_y.ceil() as i32 + 1;

    let width = (ix1 - ix0).max(1) as usize;
    let height = (iy1 - iy0).max(1) as usize;
    let mut coverage = rasterize_edges_analytical(&edges, ix0, iy0, width, height);

    if extra_weight_px > 0.05 {
        embolden_horizontal(&mut coverage, width, height, extra_weight_px);
    }

    RasterGlyph {
        width: width as u32,
        height: height as u32,
        offset_x: ix0,
        offset_y: iy0,
        advance: advance + extra_weight_px * 0.45,
        coverage,
    }
}

/// How much of each pixel an outline in pixels covers, from 0 to 255. `at` is the corner of the
/// picture with `y` pointing down, and the `y` of the outline points up.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn coverage_of(
    outline: &[Step],
    at: (i32, i32),
    (width, height): (usize, usize),
) -> Vec<u8> {
    rasterize_edges_analytical(&flatten_steps(outline, 1.), at.0, at.1, width, height)
}

/// Analytical scanline non-zero winding area coverage rasterizer (FreeType / stb_truetype method).
fn rasterize_edges_analytical(
    edges: &[(f32, f32, f32, f32)],
    ix0: i32,
    iy0: i32,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let mut area = vec![0.0_f32; (width + 1) * height];
    let mut cover = vec![0.0_f32; (width + 1) * height];

    for &(ex0, ey0, ex1, ey1) in edges {
        let (x0, y0, x1, y1, dir) = if ey0 < ey1 {
            (
                ex0 - ix0 as f32,
                ey0 - iy0 as f32,
                ex1 - ix0 as f32,
                ey1 - iy0 as f32,
                1.0_f32,
            )
        } else {
            (
                ex1 - ix0 as f32,
                ey1 - iy0 as f32,
                ex0 - ix0 as f32,
                ey0 - iy0 as f32,
                -1.0_f32,
            )
        };

        let y_start = (y0.floor() as isize).max(0) as usize;
        let y_end = (y1.ceil() as isize).min(height as isize) as usize;
        if y_start >= y_end {
            continue;
        }
        let inv_dy = 1.0 / (y1 - y0);

        for row in y_start..y_end {
            let sy0 = y0.max(row as f32);
            let sy1 = y1.min((row + 1) as f32);
            let dy = sy1 - sy0;
            if dy <= 1e-6 {
                continue;
            }
            let t0 = (sy0 - y0) * inv_dy;
            let t1 = (sy1 - y0) * inv_dy;
            let rx0 = x0 + (x1 - x0) * t0;
            let rx1 = x0 + (x1 - x0) * t1;

            let (lx, rx) = if rx0 <= rx1 { (rx0, rx1) } else { (rx1, rx0) };
            let row_off = row * (width + 1);
            let px0 = lx.floor() as isize;
            let px1 = rx.floor() as isize;

            if px0 == px1 {
                let col = px0.clamp(0, width as isize) as usize;
                let mid = (lx + rx) * 0.5;
                let frac = if px0 < 0 {
                    1.0
                } else if px0 >= width as isize {
                    0.0
                } else {
                    (px0 as f32 + 1.0) - mid
                };
                area[row_off + col] += dir * dy * frac;
                if col < width {
                    cover[row_off + col + 1] += dir * dy;
                }
            } else {
                let inv_dx = 1.0 / (rx - lx);
                let mut cur_x = lx;
                let start_col = px0.max(0);
                let end_col = px1.min(width as isize - 1);

                // Portion entirely left of column 0 contributes full coverage starting at column 0.
                if lx < 0.0 {
                    let right_edge = rx.min(0.0);
                    let seg_dy = dy * (right_edge - lx) * inv_dx;
                    cover[row_off] += dir * seg_dy;
                    cur_x = right_edge;
                }

                for col_i in start_col..=end_col {
                    let next_x = rx.min((col_i + 1) as f32);
                    let seg_dx = next_x - cur_x;
                    if seg_dx > 1e-6 {
                        let seg_dy = dy * seg_dx * inv_dx;
                        let mid = (cur_x + next_x) * 0.5;
                        let frac = (col_i as f32 + 1.0) - mid;
                        let col = col_i as usize;
                        area[row_off + col] += dir * seg_dy * frac;
                        if col < width {
                            cover[row_off + col + 1] += dir * seg_dy;
                        }
                        cur_x = next_x;
                    }
                }
            }
        }
    }

    let mut out = vec![0u8; width * height];
    for row in 0..height {
        let row_off = row * (width + 1);
        let out_off = row * width;
        let mut running = 0.0_f32;
        for col in 0..width {
            running += cover[row_off + col];
            let val = (running + area[row_off + col]).abs().clamp(0.0, 1.0);
            out[out_off + col] = (val * 255.0).round() as u8;
        }
    }
    out
}

/// Subtle horizontal stem emboldening for Medium / SemiBold weights on single-file fonts.
fn embolden_horizontal(buf: &mut [u8], width: usize, height: usize, amount: f32) {
    let frac = amount.clamp(0.0, 1.2);
    let mut tmp = vec![0u8; buf.len()];
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let cur = f32::from(buf[row + x]);
            let prev = if x > 0 {
                f32::from(buf[row + x - 1])
            } else {
                0.0
            };
            let prev2 = if x > 1 && frac > 0.6 {
                f32::from(buf[row + x - 2]) * (frac - 0.6)
            } else {
                0.0
            };
            let boosted = (cur + prev * frac.min(0.85) * 0.72 + prev2 * 0.45).clamp(0.0, 255.0);
            tmp[row + x] = boosted.round() as u8;
        }
    }
    buf.copy_from_slice(&tmp);
}

/// Sorted, disjoint ranges of the characters a `cmap` table has segments for. A
/// superset of what its face draws: a segment can still map a character to nothing.
pub(crate) fn cmap_coverage(cmap: &[u8]) -> Vec<(u32, u32)> {
    let Some((fmt, sub_off)) = TrueTypeFont::select_cmap(cmap, 0) else {
        return Vec::new();
    };
    let mut segments = Vec::new();
    if fmt == 12 {
        let count = read_u32(cmap, sub_off + 12).unwrap_or(0) as usize;
        for i in 0..count.min(1 << 16) {
            let rec = sub_off + 16 + i * 12;
            let (Some(start), Some(end)) = (read_u32(cmap, rec), read_u32(cmap, rec + 4)) else {
                break;
            };
            segments.push((start, end));
        }
    } else {
        let count = usize::from(read_u16(cmap, sub_off + 6).unwrap_or(0)) / 2;
        let ends = sub_off + 14;
        let starts = ends + count * 2 + 2;
        for i in 0..count {
            let (Some(start), Some(end)) =
                (read_u16(cmap, starts + i * 2), read_u16(cmap, ends + i * 2))
            else {
                break;
            };
            // 0xFFFF only closes the table.
            if start != 0xFFFF {
                segments.push((u32::from(start), u32::from(end)));
            }
        }
    }
    segments.retain(|&(start, end)| start <= end && start <= 0x10_FFFF);
    segments.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (start, end) in segments {
        match out.last_mut() {
            Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

fn lookup_cmap_format4(data: &[u8], sub_off: usize, cp: u16) -> Option<u16> {
    let seg_count = usize::from(read_u16(data, sub_off + 6)?) / 2;
    let end_codes_off = sub_off + 14;
    let start_codes_off = end_codes_off + seg_count * 2 + 2;
    let id_delta_off = start_codes_off + seg_count * 2;
    let id_range_off = id_delta_off + seg_count * 2;

    let (mut lo, mut hi) = (0, seg_count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if read_u16(data, end_codes_off + mid * 2)? < cp {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < seg_count {
        let i = lo;
        let start_c = read_u16(data, start_codes_off + i * 2)?;
        if cp < start_c {
            return Some(0);
        }
        let delta = read_i16(data, id_delta_off + i * 2)?;
        let range_pos = id_range_off + i * 2;
        let range_val = read_u16(data, range_pos)?;
        if range_val == 0 {
            return Some(cp.wrapping_add(delta as u16));
        }
        let glyph_off = range_pos + usize::from(range_val) + usize::from(cp - start_c) * 2;
        let gid = read_u16(data, glyph_off)?;
        return if gid == 0 {
            Some(0)
        } else {
            Some(gid.wrapping_add(delta as u16))
        };
    }
    Some(0)
}

pub(crate) fn lookup_cmap_format12(data: &[u8], sub_off: usize, cp: u32) -> Option<u16> {
    let num_groups = read_u32(data, sub_off + 12)? as usize;
    let mut lo = 0usize;
    let mut hi = num_groups;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let rec = sub_off + 16 + mid * 12;
        let start = read_u32(data, rec)?;
        let end = read_u32(data, rec + 4)?;
        if cp < start {
            hi = mid;
        } else if cp > end {
            lo = mid + 1;
        } else {
            let start_gid = read_u32(data, rec + 8)?;
            return u16::try_from(start_gid.checked_add(cp - start)?).ok();
        }
    }
    Some(0)
}

fn parse_kern_table(data: &[u8], kern_off: usize, out: &mut HashMap<(u16, u16), i16>) {
    let Some(version) = read_u16(data, kern_off) else {
        return;
    };
    let mut budget = MAX_KERN_PAIRS;
    let mut pairs = |at: usize, budget: &mut usize| {
        let n_pairs = usize::from(read_u16(data, at).unwrap_or(0)).min(*budget);
        *budget -= n_pairs;
        let mut pair_pos = at + 8;
        for _ in 0..n_pairs {
            if let (Some(l), Some(r), Some(v)) = (
                read_u16(data, pair_pos),
                read_u16(data, pair_pos + 2),
                read_i16(data, pair_pos + 4),
            ) {
                out.insert((l, r), v);
            }
            pair_pos += 6;
        }
    };
    if version == 1 {
        // Apple's own layout, which the faces macOS comes with use: wider headers, and flags for
        // the unusual cases instead of for the usual one.
        let num_tables = read_u32(data, kern_off + 4).unwrap_or(0).min(64);
        let mut pos = kern_off + 8;
        for _ in 0..num_tables {
            let (Some(length), Some(coverage)) = (read_u32(data, pos), read_u16(data, pos + 4))
            else {
                break;
            };
            // Shorter than its own header, the next subtable would be this one again.
            if length < 8 {
                break;
            }
            // Vertical, across the line, for variations, or not a plain list of pairs.
            if coverage & 0xe0ff == 0 {
                pairs(pos + 8, &mut budget);
            }
            pos = pos.saturating_add(length as usize);
        }
        return;
    }
    if version != 0 {
        return;
    }
    let Some(num_tables) = read_u16(data, kern_off + 2) else {
        return;
    };
    let mut pos = kern_off + 4;
    for _ in 0..num_tables {
        let Some(length) = read_u16(data, pos + 2) else {
            break;
        };
        let Some(coverage) = read_u16(data, pos + 4) else {
            break;
        };
        // Shorter than its own header, the next subtable would be this one again.
        if length < 6 {
            break;
        }
        let format = coverage >> 8;
        let is_horizontal = (coverage & 0x0001) != 0;
        let is_minimum = (coverage & 0x0002) != 0;
        if format == 0 && is_horizontal && !is_minimum {
            pairs(pos + 6, &mut budget);
        }
        pos += usize::from(length);
    }
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_i16(data: &[u8], offset: usize) -> Option<i16> {
    read_u16(data, offset).map(|v| v as i16)
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Minimal fonts built in memory for tests.
#[cfg(test)]
pub(crate) mod testfont {
    fn words(out: &mut Vec<u8>, values: &[u16]) {
        for v in values {
            out.extend_from_slice(&v.to_be_bytes());
        }
    }

    /// A 500-unit square.
    pub(crate) fn square() -> Vec<u8> {
        let mut g = Vec::new();
        words(&mut g, &[1, 0, 0, 500, 500, 3, 0]);
        g.extend_from_slice(&[1; 4]);
        words(&mut g, &[0, 500, 0, 0u16.wrapping_sub(500)]);
        words(&mut g, &[0, 0, 500, 0]);
        g
    }

    /// Glyph 0 is empty and `glyphs` follow it; every one of `chars` (sorted, below U+FFFF)
    /// maps to glyph 1.
    pub(crate) fn build(
        chars: &[char],
        units_per_em: u16,
        glyphs: &[Vec<u8>],
        kern: Option<Vec<u8>>,
    ) -> Vec<u8> {
        let count = glyphs.len() as u16 + 1;
        let mut head = vec![0; 54];
        head[18..20].copy_from_slice(&units_per_em.to_be_bytes());
        let mut hhea = vec![0; 36];
        hhea[34..36].copy_from_slice(&count.to_be_bytes());
        let mut hmtx = Vec::new();
        for _ in 0..count {
            words(&mut hmtx, &[600, 0]);
        }
        let mut maxp = vec![0; 6];
        maxp[4..6].copy_from_slice(&count.to_be_bytes());
        let mut loca = Vec::new();
        let mut glyf = Vec::new();
        words(&mut loca, &[0, 0]);
        for glyph in glyphs {
            glyf.extend_from_slice(glyph);
            words(&mut loca, &[(glyf.len() / 2) as u16]);
        }
        let mut codes: Vec<u16> = chars.iter().map(|&c| c as u16).collect();
        codes.push(0xffff);
        let segments = codes.len() as u16;
        let mut cmap = Vec::new();
        words(&mut cmap, &[0, 1, 3, 1, 0, 12]);
        words(&mut cmap, &[4, 16 + segments * 8, 0, segments * 2, 0, 0, 0]);
        words(&mut cmap, &codes);
        words(&mut cmap, &[0]);
        words(&mut cmap, &codes);
        for &c in &codes {
            // The closing segment maps to glyph 0.
            let delta = if c == 0xffff { 1 } else { 1u16.wrapping_sub(c) };
            words(&mut cmap, &[delta]);
        }
        cmap.resize(cmap.len() + codes.len() * 2, 0);

        let mut tables = vec![
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"maxp", maxp),
            (*b"loca", loca),
            (*b"glyf", glyf),
            (*b"cmap", cmap),
        ];
        tables.extend(kern.map(|k| (*b"kern", k)));
        let mut font = Vec::new();
        words(&mut font, &[1, 0, tables.len() as u16, 0, 0, 0]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, data) in &tables {
            font.extend_from_slice(tag);
            for v in [0, offset as u32, data.len() as u32] {
                font.extend_from_slice(&v.to_be_bytes());
            }
            offset += data.len();
        }
        for (_, data) in tables {
            font.extend(data);
        }
        font
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(upem: u16, glyphs: &[Vec<u8>], kern: Option<Vec<u8>>) -> Option<TrueTypeFont> {
        TrueTypeFont::from_bytes(testfont::build(&['A', 'C'], upem, glyphs, kern), 0)
    }

    #[test]
    fn a_built_font_maps_and_covers_its_characters() {
        let font = parse(1000, &[testfont::square()], None);
        let Some(font) = font else {
            panic!("the test font parses");
        };
        assert_eq!((font.glyph_index('A'), font.glyph_index('B')), (1, 0));
        let data = testfont::build(&['A', 'C'], 1000, &[testfont::square()], None);
        let cmap = data[12..]
            .chunks_exact(16)
            .find(|record| record.starts_with(b"cmap"))
            .and_then(|record| read_u32(record, 8));
        let cmap = &data[cmap.unwrap_or(0) as usize..];
        assert_eq!(cmap_coverage(cmap), vec![(65, 65), (67, 67)]);
        assert!(!font.rasterize(1, 100., 0.).coverage.is_empty());
    }

    #[test]
    fn absurd_units_and_raster_sizes_are_refused() {
        for upem in [0, 1, 15, 16385] {
            assert!(parse(upem, &[testfont::square()], None).is_none(), "{upem}");
        }
        let font = parse(16, &[testfont::square()], None);
        let glyph = font.map(|f| f.rasterize(1, 4096., 0.));
        assert!(glyph.is_some_and(|g| g.width == 0 && g.coverage.is_empty()));
    }

    #[test]
    fn a_glyph_made_of_itself_stops_at_a_component_budget() {
        // Compound glyph 2: a hundred copies of glyph 2.
        let mut compound = vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0];
        for i in 0..100 {
            let flags: u16 = if i == 99 { 0x0002 } else { 0x0022 };
            compound.extend_from_slice(&flags.to_be_bytes());
            compound.extend_from_slice(&[0, 2, 0, 0]);
        }
        let font = parse(1000, &[testfont::square(), compound], None);
        let started = std::time::Instant::now();
        assert!(font.is_some_and(|f| f.rasterize(2, 16., 0.).width == 0));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn both_layouts_of_kerning_pairs_are_read() {
        let pair = [1u16, 6, 0, 0, 1, 1, (-90i16) as u16];
        let microsoft = [&[0u16, 1, 0, 20, 1], &pair[..]].concat();
        let apple = [&[1u16, 0, 0, 1, 0, 22, 0, 0], &pair[..]].concat();
        let vertical = [&[1u16, 0, 0, 1, 0, 22, 0x8000, 0], &pair[..]].concat();
        for (words, want) in [(microsoft, -90.), (apple, -90.), (vertical, 0.)] {
            let kern = words.iter().flat_map(|v| v.to_be_bytes()).collect();
            let font = parse(1000, &[testfont::square()], Some(kern));
            let font = font.unwrap_or_else(|| panic!("the test font parses"));
            assert_eq!(font.kerning_px(1, 1, 1000.), want, "{words:?}");
        }
    }

    #[test]
    fn a_kern_subtable_of_no_length_is_not_reread() {
        let mut kern = Vec::new();
        for v in [0u16, u16::MAX, 0, 0, 1, u16::MAX, 0, 0, 0] {
            kern.extend_from_slice(&v.to_be_bytes());
        }
        let started = std::time::Instant::now();
        assert!(parse(1000, &[testfont::square()], Some(kern)).is_some());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// Every table of a design is read from the file while text is drawn, so damage anywhere in
    /// them must only change how letters look.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_damaged_variable_font_is_harmless() {
        let Ok(whole) = std::fs::read("/System/Library/Fonts/SFNS.ttf") else {
            return;
        };
        let design = [(*b"opsz", 17.), (*b"wght", 650.)];
        let font = TrueTypeFont::from_bytes(whole.clone(), 0).unwrap();
        let tables = [
            b"gvar", b"HVAR", b"GPOS", b"GDEF", b"fvar", b"avar", b"trak",
        ];
        let starts: Vec<usize> = tables.iter().filter_map(|t| font.table(t)).collect();
        assert_eq!(starts.len(), tables.len());
        let mut seed = 7u32;
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % most
        };
        for round in 0..60 {
            let mut data = whole.clone();
            for start in &starts {
                // Heads of tables hold the offsets that matter most.
                for reach in [40, 400, 20_000] {
                    let at = (start + next(reach)).min(data.len() - 1);
                    data[at] = next(256) as u8;
                }
            }
            if round % 6 == 5 {
                data.truncate(starts[next(starts.len())] + next(3000));
            }
            let font = TrueTypeFont::from_bytes(data, 0).map(TrueTypeFont::with_pairs);
            let Some(font) = font.as_ref().and_then(|f| f.varied(&design)) else {
                continue;
            };
            for letter in ['a', 'é', 'W', '7'] {
                let id = font.glyph_index(letter);
                assert!(font.advance_px(id, 14.) >= 0.);
                let _ = (font.kerning_px(id, id, 14.), font.tracking(14.));
                let _ = font.rasterize(id, 14., 0.);
            }
        }
    }
}
