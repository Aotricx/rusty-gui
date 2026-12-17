//! Bounded shelf-packed R8Unorm coverage textures. Coordinates are physical pixels.
use crate::FontWeight;
use std::collections::HashMap;

/// Identity of a rasterized glyph in a face and size namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    /// Font face identifier.
    pub face: u64,
    /// Glyph identifier or Unicode scalar for the single-face shaper.
    pub glyph: u32,
    /// Physical size in consistent caller-defined units.
    pub physical_size: u32,
    /// Synthetic or native weight.
    pub weight: FontWeight,
    /// Quantized fractional position.
    pub subpixel_bin: u8,
}

/// A glyph's unpadded rectangle. Check the generation before reusing a cached region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasRegion {
    /// Zero-based texture page index.
    pub page: usize,
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Bitmap width.
    pub width: u32,
    /// Bitmap height.
    pub height: u32,
    /// Normalized edge coordinates [left, top, right, bottom].
    pub uv: [f32; 4],
    /// Page generation at insertion.
    pub generation: u64,
}

/// Bounding rectangle of pending uploads, including transparent padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Number of columns.
    pub width: u32,
    /// Number of rows.
    pub height: u32,
}

impl DirtyRect {
    fn union(self, b: Self) -> Self {
        let x = self.x.min(b.x);
        let y = self.y.min(b.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(b.x + b.width) - x,
            height: (self.y + self.height).max(b.y + b.height) - y,
        }
    }
}

/// A tightly packed one-byte-per-pixel coverage buffer and its shelf cursor.
pub struct AtlasPage {
    pixels: Vec<u8>,
    dirty: Option<DirtyRect>,
    generation: u64,
    last_used: u64,
    x: u32,
    y: u32,
    row_height: u32,
}

impl AtlasPage {
    /// Row-major R8Unorm coverage.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    /// Region modified since the last upload acknowledgement.
    pub fn dirty(&self) -> Option<DirtyRect> {
        self.dirty
    }
    /// Current texture content generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn place(&mut self, w: u32, h: u32, width: u32, height: u32) -> Option<DirtyRect> {
        let wrap = w > width - self.x;
        let (x, y) = if wrap {
            (0, self.y + self.row_height)
        } else {
            (self.x, self.y)
        };
        if h > height - y {
            return None;
        }
        self.x = x + w;
        self.y = y;
        self.row_height = if wrap { h } else { self.row_height.max(h) };
        let rect = DirtyRect {
            x,
            y,
            width: w,
            height: h,
        };
        self.dirty = Some(self.dirty.map_or(rect, |old| old.union(rect)));
        Some(rect)
    }
}

/// Lifetime lookup counters, including lookups performed by insertion.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasStats {
    /// Reused bitmaps.
    pub hits: u64,
    /// Missing bitmaps.
    pub misses: u64,
    /// Recycled pages.
    pub evictions: u64,
}

/// Lazy, fixed-budget atlas with least-recently-used page replacement.
pub struct GlyphAtlas {
    width: u32,
    height: u32,
    budget: usize,
    pages: Vec<AtlasPage>,
    entries: HashMap<GlyphKey, AtlasRegion>,
    stats: AtlasStats,
}
impl GlyphAtlas {
    /// Configure page dimensions and maximum page count. A zero budget disables caching.
    pub fn new(width: u32, height: u32, max_pages: usize) -> Self {
        Self {
            width,
            height,
            budget: max_pages,
            pages: Vec::new(),
            entries: HashMap::new(),
            stats: AtlasStats::default(),
        }
    }
    /// Allocated texture pages, in stable index order.
    pub fn pages(&self) -> &[AtlasPage] {
        &self.pages
    }
    /// Return and acknowledge the pending upload for one page.
    pub fn take_dirty(&mut self, page: usize) -> Option<DirtyRect> {
        self.pages.get_mut(page)?.dirty.take()
    }
    /// Snapshot lookup and eviction counters.
    pub fn stats(&self) -> AtlasStats {
        self.stats
    }
    /// Count of resident masks.
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Whether the cache has no resident masks.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Check whether the original page has been recycled.
    pub fn is_current(&self, region: AtlasRegion) -> bool {
        self.pages
            .get(region.page)
            .is_some_and(|p| p.generation == region.generation)
    }
    /// Look up a resident glyph and mark its page recently used.
    pub fn get(&mut self, key: GlyphKey) -> Option<AtlasRegion> {
        let Some(region) = self.entries.get(&key).copied() else {
            self.stats.misses += 1;
            return None;
        };
        self.stats.hits += 1;
        self.pages[region.page].last_used = self.stats.hits + self.stats.misses;
        Some(region)
    }

    /// Cache a tight R8 mask, reserving a transparent pixel on every edge.
    /// Empty, malformed and oversized masks are rejected without disturbing the cache.
    pub fn insert(
        &mut self,
        key: GlyphKey,
        width: u32,
        height: u32,
        coverage: &[u8],
    ) -> Option<AtlasRegion> {
        let w = width.checked_add(2)?;
        let h = height.checked_add(2)?;
        if width == 0
            || height == 0
            || w > self.width
            || h > self.height
            || self.budget == 0
            || (width as usize).checked_mul(height as usize)? != coverage.len()
        {
            return None;
        }
        if let Some(hit) = self.get(key) {
            return Some(hit);
        }
        let (index, rect) = self.reserve(w, h)?;
        let page = &mut self.pages[index];
        page.last_used = self.stats.hits + self.stats.misses;
        let (x, y) = (rect.x + 1, rect.y + 1);
        for (dy, row) in coverage.chunks_exact(width as usize).enumerate() {
            let start = (y as usize + dy) * self.width as usize + x as usize;
            page.pixels[start..start + row.len()].copy_from_slice(row);
        }
        let region = AtlasRegion {
            page: index,
            x,
            y,
            width,
            height,
            generation: page.generation,
            uv: [
                x as f32 / self.width as f32,
                y as f32 / self.height as f32,
                (x + width) as f32 / self.width as f32,
                (y + height) as f32 / self.height as f32,
            ],
        };
        self.entries.insert(key, region);
        Some(region)
    }

    fn reserve(&mut self, w: u32, h: u32) -> Option<(usize, DirtyRect)> {
        for (i, page) in self.pages.iter_mut().enumerate() {
            if let Some(rect) = page.place(w, h, self.width, self.height) {
                return Some((i, rect));
            }
        }
        let i = if self.pages.len() < self.budget {
            let n = (self.width as usize).checked_mul(self.height as usize)?;
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(n).ok()?;
            pixels.resize(n, 0);
            self.pages.push(AtlasPage {
                pixels,
                dirty: None,
                generation: 1,
                last_used: 0,
                x: 0,
                y: 0,
                row_height: 0,
            });
            self.pages.len() - 1
        } else {
            let (i, page) = self
                .pages
                .iter_mut()
                .enumerate()
                .min_by_key(|(_, p)| p.last_used)?;
            page.generation = page.generation.checked_add(1)?;
            page.pixels.fill(0);
            page.x = 0;
            page.y = 0;
            page.row_height = 0;
            page.dirty = Some(DirtyRect {
                x: 0,
                y: 0,
                width: self.width,
                height: self.height,
            });
            self.entries.retain(|_, r| r.page != i);
            self.stats.evictions += 1;
            i
        };
        Some((i, self.pages[i].place(w, h, self.width, self.height)?))
    }
}
