//! Platform-independent damage-driven presentation: scene diffing, partial CPU rendering and
//! the physical-pixel rectangles a windowing backend must blit.

use crate::error::RenderError;
use crate::geometry::Rect;
use crate::renderer::backend::{PhysicalSize, Renderer};
use crate::renderer::cpu::{CpuRenderer, CpuSurface};
use crate::renderer::stats::FrameStats;
use crate::scene::{Damage, DamageTracker, Scene};

/// An integer rectangle in physical surface pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl PixelRect {
    /// Number of pixels covered.
    #[must_use]
    pub fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    pub(crate) fn merge_into(self, out: &mut Vec<Self>) {
        let mut incoming = self;
        let mut i = 0;
        while i < out.len() {
            if incoming.touches(&out[i]) {
                incoming = incoming.union(&out.swap_remove(i));
                i = 0;
            } else {
                i += 1;
            }
        }
        out.push(incoming);
    }

    fn right(&self) -> u32 {
        self.x + self.width
    }

    fn bottom(&self) -> u32 {
        self.y + self.height
    }

    fn touches(&self, o: &Self) -> bool {
        self.x <= o.right() && o.x <= self.right() && self.y <= o.bottom() && o.y <= self.bottom()
    }

    fn union(&self, o: &Self) -> Self {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Self {
            x,
            y,
            width: self.right().max(o.right()) - x,
            height: self.bottom().max(o.bottom()) - y,
        }
    }
}

/// Converts logical `damage` into merged, clamped physical pixel rectangles aligned outward to
/// whole pixels. [`Damage::Full`] yields the whole surface and [`Damage::None`] yields nothing.
#[must_use]
pub fn damage_pixel_rects(damage: &Damage, scale: f32, size: PhysicalSize) -> Vec<PixelRect> {
    if size.is_empty() {
        return Vec::new();
    }
    let full = PixelRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    };
    let regions = match damage {
        Damage::None => return Vec::new(),
        Damage::Full => return vec![full],
        Damage::Regions(r) => r,
    };
    let mut out: Vec<PixelRect> = Vec::new();
    for rect in regions {
        let Some(px) = logical_to_pixels(*rect, scale, size) else {
            continue;
        };
        px.merge_into(&mut out);
    }
    // Blitting most of the surface piecewise costs more than one blit.
    let area: u64 = out.iter().map(PixelRect::area).sum();
    if area * 10 >= full.area() * 9 {
        return vec![full];
    }
    out.sort_by_key(|r| (r.y, r.x));
    out
}

fn logical_to_pixels(rect: Rect, scale: f32, size: PhysicalSize) -> Option<PixelRect> {
    if rect.is_empty()
        || !(rect.x.is_finite()
            && rect.y.is_finite()
            && rect.width.is_finite()
            && rect.height.is_finite())
    {
        return None;
    }
    let clamp = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
    let x0 = clamp((rect.x * scale).floor(), size.width);
    let y0 = clamp((rect.y * scale).floor(), size.height);
    let x1 = clamp((rect.right() * scale).ceil(), size.width);
    let y1 = clamp((rect.bottom() * scale).ceil(), size.height);
    (x0 < x1 && y0 < y1).then_some(PixelRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

/// Result of [`DamagePresenter::render`].
#[derive(Debug, Clone)]
pub struct PresentFrame {
    /// Scene damage that was re-rendered.
    pub damage: Damage,
    /// Physical rectangles to copy to the window (empty: skip presenting entirely).
    pub rects: Vec<PixelRect>,
    /// Renderer statistics for the frame.
    pub stats: FrameStats,
}

/// CPU surface plus damage tracking: re-renders only damaged tiles and reports which pixel
/// rectangles changed, so backends can blit sub-rectangles or skip unchanged frames.
#[derive(Debug)]
pub struct DamagePresenter {
    renderer: CpuRenderer,
    surface: CpuSurface,
    tracker: DamageTracker,
}

impl DamagePresenter {
    /// Creates a presenter for a surface of `size` physical pixels at `scale`.
    pub fn new(size: PhysicalSize, scale: f32) -> Result<Self, RenderError> {
        Ok(Self {
            renderer: CpuRenderer::new(),
            surface: CpuSurface::from_physical(size, scale)?,
            tracker: DamageTracker::new(),
        })
    }

    /// Current surface.
    #[must_use]
    pub fn surface(&self) -> &CpuSurface {
        &self.surface
    }

    /// Resizes the surface; the next frame renders in full.
    pub fn resize(&mut self, size: PhysicalSize, scale: f32) -> Result<(), RenderError> {
        if self.surface.physical_size() != size || self.surface.pixmap.scale_factor != scale {
            self.renderer.resize(&mut self.surface, size, scale)?;
            self.tracker.invalidate_all();
        }
        Ok(())
    }

    /// Forces the next frame to render and present in full (expose events, lost surfaces).
    pub fn invalidate(&mut self) {
        self.tracker.invalidate_all();
    }

    /// Diffs `scene` against the previous frame and re-renders the damaged tiles.
    pub fn render(&mut self, scene: &Scene) -> Result<PresentFrame, RenderError> {
        let damage = self.tracker.compute(scene);
        let stats = self.renderer.render(&mut self.surface, scene, &damage)?;
        let rects = damage_pixel_rects(
            &damage,
            self.surface.pixmap.scale_factor,
            self.surface.physical_size(),
        );
        Ok(PresentFrame {
            damage,
            rects,
            stats,
        })
    }
}

fn row_range(width: u32, r: &PixelRect, row: u32) -> std::ops::Range<usize> {
    let start = (row as usize * width as usize + r.x as usize) * 4;
    start..start + r.width as usize * 4
}

/// Converts only the pixels inside `rects` from RGBA (`src`) to BGRA (`dst`), both tightly packed
/// `width`-pixel rows. Rectangles outside either buffer are ignored.
pub fn rgba_to_bgra_rects(src: &[u8], dst: &mut [u8], width: u32, rects: &[PixelRect]) {
    for r in rects {
        for row in r.y..r.y + r.height {
            let range = row_range(width, r, row);
            let (Some(s), Some(d)) = (src.get(range.clone()), dst.get_mut(range)) else {
                continue;
            };
            for (s, d) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
                d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
            }
        }
    }
}

/// Copies the pixels of `rect` out of a `width`-pixel-wide 4-byte-per-pixel buffer into the
/// tightly packed `out` (cleared first), for APIs that cannot address a sub-rectangle.
pub fn crop_rect(src: &[u8], width: u32, rect: &PixelRect, out: &mut Vec<u8>) {
    out.clear();
    for row in rect.y..rect.y + rect.height {
        if let Some(s) = src.get(row_range(width, rect, row)) {
            out.extend_from_slice(s);
        }
    }
}
