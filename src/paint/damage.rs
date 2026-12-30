//! Frame damage by paint-list hashing, shared by every native host.
//!
//! Widgets paint immediately into a [`Pixmap`], so a host cannot ask them what changed. Instead
//! a frame is painted twice: first onto a [`Tracker`] (a canvas that records instead of
//! rasterising), which folds every drawing call into the hash of each fixed-size cell of the
//! window it can touch; then, for only the cells whose hash differs from the previous frame, the
//! same paint runs again clipped to them over a cleared region. The persistent pixmap is
//! therefore always the exact result of a full repaint (every call that touches a repainted
//! pixel replays in order), while the cost of a hover, a caret blink or a pulse is the cost of
//! its own cells. A backdrop blur reads the pixels beneath it, so it is keyed by the hash of the cells
//! it covers and its result kept: the frame repaints in full only when something under a blur
//! changes. Other calls that read pixels (layers, rotated blits) cannot be hashed, so a frame that
//! makes one repaints in full.

use crate::color::Color;
use crate::geometry::{CornerRadii, Rect};
use crate::paint::{Canvas, GpuScene, Pixmap};
use crate::scene::ImageData;

/// Side of one damage cell in logical pixels.
const CELL: f32 = 32.0;
/// Most regions a frame repaints separately; more are merged.
const MAX_REGIONS: usize = 3;
/// Above this many separate regions, searching for the closest pair costs more than it saves.
const MAX_PAIRWISE: usize = 32;
/// A frame whose damage covers more than this share of the window repaints in full.
const FULL_SHARE: f32 = 0.6;

/// Order-sensitive 64-bit hash of drawing parameters.
#[derive(Clone, Copy)]
pub(crate) struct Hash64(u64);

impl Hash64 {
    pub(crate) fn new(kind: u32) -> Self {
        Self(0xcbf2_9ce4_8422_2325 ^ u64::from(kind).wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }

    pub(crate) fn u64(&mut self, v: u64) -> &mut Self {
        self.0 = (self.0 ^ v)
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(23);
        self
    }

    pub(crate) fn f32(&mut self, v: f32) -> &mut Self {
        self.u64(u64::from(v.to_bits()))
    }

    pub(crate) fn rect(&mut self, r: Rect) -> &mut Self {
        self.f32(r.x).f32(r.y).f32(r.width).f32(r.height)
    }

    pub(crate) fn color(&mut self, c: Color) -> &mut Self {
        self.u64(u64::from(u32::from_le_bytes([c.r, c.g, c.b, c.a])))
    }

    pub(crate) fn str(&mut self, s: &str) -> &mut Self {
        for chunk in s.as_bytes().chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.u64(u64::from_le_bytes(b));
        }
        self.u64(s.len() as u64)
    }

    pub(crate) fn finish(self) -> u64 {
        self.0
    }
}

/// Records the drawing calls of one frame per window cell.
pub struct Tracker {
    cols: usize,
    rows: usize,
    cells: Vec<u64>,
    /// The first call that read pixels, for instrumentation.
    opaque_at: std::cell::Cell<Option<&'static std::panic::Location<'static>>>,
    /// Between `begin_backdrop` and `begin_foreground`: calls go to the sink, not the cells.
    pub(crate) in_backdrop: bool,
    saw_backdrop: bool,
    backdrop_unsupported: bool,
    backdrop_hash: Hash64,
    /// Key of each backdrop blur, in call order.
    blurs: Vec<u64>,
    /// Whether the sink took a scene this frame.
    pub(crate) scene_taken: bool,
}

/// Receives the backdrop calls of a layered frame (see [`FramePainter::paint_layered`]).
///
/// A backdrop is what a window paints between [`Canvas::begin_backdrop`] and
/// [`Canvas::begin_foreground`]: fills and images only. A host that can composite on its own
/// (a GPU) draws them itself under the foreground pixmap.
pub trait BackdropSink {
    /// Starts a frame: forget the previous calls.
    fn begin(&mut self);
    /// A rounded fill, in window coordinates.
    fn fill(&mut self, rect: Rect, radii: CornerRadii, color: Color);
    /// An image sampled over `mapping`, cropped to `rect`.
    fn image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    );
    /// A shader scene drawn over `rect` at `time` seconds. Returns whether this host draws it
    /// itself; the default does not, so the window paints its own picture of the scene.
    fn scene(&mut self, _scene: &GpuScene, _rect: Rect, _time: f32) -> bool {
        false
    }
    /// A full-window GL program, with its shared soft copy. Decline to request software paint.
    fn gl_scene(&mut self, _scene: &super::GlScene<'_>) -> bool {
        false
    }
    /// A scene with ordered RGBA inputs. Hosts without texture support decline it.
    fn textured_scene(
        &mut self,
        _scene: &GpuScene,
        _rect: Rect,
        _time: f32,
        _images: &[&ImageData],
    ) -> bool {
        false
    }
}

impl Tracker {
    /// A tracker for a window of `width` by `height` logical pixels.
    #[must_use]
    pub fn new(width: f32, height: f32) -> Self {
        let cols = ((width / CELL).ceil() as usize).max(1);
        let rows = ((height / CELL).ceil() as usize).max(1);
        Self {
            cols,
            rows,
            cells: vec![0; cols * rows],
            opaque_at: std::cell::Cell::new(None),
            in_backdrop: false,
            saw_backdrop: false,
            backdrop_unsupported: false,
            backdrop_hash: Hash64::new(12),
            blurs: Vec::new(),
            scene_taken: false,
        }
    }

    /// The columns and rows of the cells `r` touches (at least one of each).
    fn cell_span(&self, r: Rect) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let x0 = ((r.x / CELL).floor().max(0.0) as usize).min(self.cols - 1);
        let y0 = ((r.y / CELL).floor().max(0.0) as usize).min(self.rows - 1);
        let x1 = (((r.right() / CELL).ceil() as usize).max(x0 + 1)).min(self.cols);
        let y1 = (((r.bottom() / CELL).ceil() as usize).max(y0 + 1)).min(self.rows);
        (x0..x1, y0..y1)
    }

    /// Records a blur of the pixels under `rect` whose parameters hash to `op`. It reads nothing
    /// outside `rect`, so the cells there say whether its result can change.
    pub(crate) fn blur(&mut self, rect: Rect, mut op: Hash64) {
        let (xs, ys) = self.cell_span(rect);
        for y in ys {
            for cell in &self.cells[y * self.cols + xs.start..y * self.cols + xs.end] {
                op.u64(*cell);
            }
        }
        let key = op.finish();
        self.blurs.push(key);
        self.record(rect, rect, key);
    }

    /// Folds `op` into every cell touched by `bounds` (logical, window space) within `clip`.
    pub(crate) fn record(&mut self, bounds: Rect, clip: Rect, op: u64) {
        let Some(r) = bounds.inflate(2.0).intersection(&clip) else {
            return;
        };
        let clip_hash = {
            let mut h = Hash64::new(0xc11b);
            h.rect(clip);
            h.finish()
        };
        let (xs, ys) = self.cell_span(r);
        for y in ys {
            for x in xs.clone() {
                let cell = &mut self.cells[y * self.cols + x];
                *cell = (*cell ^ op ^ clip_hash.rotate_left(7))
                    .wrapping_mul(0x0000_0100_0000_01b3)
                    .rotate_left(29);
            }
        }
    }

    /// What is different from the frame whose cells are in `before`, which then has these.
    pub(crate) fn changed(self, before: &mut Vec<u64>, window: (f32, f32)) -> FrameDamage {
        let last = std::mem::replace(before, self.cells);
        if last.len() != before.len() {
            return FrameDamage::Full;
        }
        compare(&last, before, self.cols, window)
    }

    /// Notes a call whose result depends on pixels this tracker cannot see.
    pub(crate) fn mark_opaque(&self, at: &'static std::panic::Location<'static>) {
        if self.opaque_at.get().is_none() {
            self.opaque_at.set(Some(at));
        }
    }

    /// Enters (`true`) or leaves the backdrop section of the frame.
    pub(crate) fn set_backdrop(&mut self, on: bool) {
        self.in_backdrop = on;
        self.saw_backdrop |= on;
    }

    /// A call in the backdrop section the sink cannot take.
    pub(crate) fn backdrop_unsupported(&mut self) {
        self.backdrop_unsupported = true;
    }

    /// Folds a supported backdrop call into the backdrop's hash.
    pub(crate) fn backdrop_op(&mut self, op: Hash64) {
        let mut h = self.backdrop_hash;
        h.u64(op.finish());
        self.backdrop_hash = h;
    }
}

/// What to repaint and present for one frame, in logical window coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum FrameDamage {
    /// Nothing changed: keep the last frame on screen.
    None,
    /// The whole window.
    Full,
    /// These regions only.
    Regions(Vec<Rect>),
}

impl FrameDamage {
    /// Physical pixel rectangles `(x, y, w, h)` of the damage in a pixmap `width` by `height`
    /// at `scale`, snapped outward. `Full` is the whole pixmap; `None` is empty.
    #[must_use]
    pub fn pixel_rects(&self, width: u32, height: u32, scale: f32) -> Vec<(u32, u32, u32, u32)> {
        match self {
            Self::None => Vec::new(),
            Self::Full => vec![(0, 0, width, height)],
            Self::Regions(rs) => rs
                .iter()
                .filter_map(|r| {
                    let x0 = ((r.x * scale).floor().max(0.0) as u32).min(width);
                    let y0 = ((r.y * scale).floor().max(0.0) as u32).min(height);
                    let x1 = ((r.right() * scale).ceil().max(0.0) as u32).min(width);
                    let y1 = ((r.bottom() * scale).ceil().max(0.0) as u32).min(height);
                    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
                })
                .collect(),
        }
    }
}

/// Paints frames into a persistent pixmap, repainting only what changed since the last frame.
#[derive(Default)]
pub struct FramePainter {
    previous: Vec<u64>,
    key: (u32, u32, u32),
    /// Font generation of the last frame: the same text can draw other glyphs after it.
    font_generation: u64,
    off: Option<bool>,
    /// Whether the last frame was layered (its pixmap holds the foreground only).
    layered: bool,
    backdrop_hash: u64,
    blurs: super::blur::BlurCache,
    /// Timings of the last frame, for instrumentation.
    last: PaintReport,
}

/// What the last frame cost, split by pass.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PaintReport {
    /// Milliseconds in the recording pass (the whole widget tree painted onto the tracker).
    pub track_ms: f32,
    /// Milliseconds repainting the damaged cells (or the whole window).
    pub repaint_ms: f32,
    /// Share of the window repainted, `0.0..=1.0`.
    pub damage_share: f32,
    /// Whether the frame repainted in full.
    pub full: bool,
    /// The drawing call that forced a full repaint by reading pixels, as `file:line`.
    pub opaque_at: Option<&'static std::panic::Location<'static>>,
}

/// The result of a layered frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LayeredFrame {
    /// What changed in the foreground pixmap.
    pub damage: FrameDamage,
    /// Whether the backdrop differs from the previous frame's (or is new).
    pub backdrop_changed: bool,
}

fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    Rect::new(
        x0,
        y0,
        a.right().max(b.right()) - x0,
        a.bottom().max(b.bottom()) - y0,
    )
}

fn area(r: Rect) -> f32 {
    r.width * r.height
}

/// Unions `rects` into at most `max` horizontal bands, in one pass.
fn row_bands(rects: Vec<Rect>, max: usize) -> Vec<Rect> {
    let top = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let bottom = rects.iter().map(|r| r.y).fold(f32::MIN, f32::max);
    let height = (bottom - top).max(1.0) / max.max(1) as f32;
    let mut bands: Vec<Option<Rect>> = vec![None; max.max(1)];
    for r in rects {
        let last = bands.len() - 1;
        let band = &mut bands[(((r.y - top) / height) as usize).min(last)];
        *band = Some(band.map_or(r, |b| union(b, r)));
    }
    bands.into_iter().flatten().collect()
}

/// Merges `rects` pairwise, always the pair that adds the least empty area, down to `max`;
/// too many to pair become row bands.
fn merge_regions(mut rects: Vec<Rect>, max: usize) -> Vec<Rect> {
    // Touching or overlapping regions always merge.
    let mut i = 0;
    while i < rects.len() {
        let mut j = i + 1;
        let mut merged = false;
        while j < rects.len() {
            if rects[i].inflate(0.5).intersection(&rects[j]).is_some() {
                rects[i] = union(rects[i], rects[j]);
                rects.swap_remove(j);
                merged = true;
            } else {
                j += 1;
            }
        }
        if !merged {
            i += 1;
        }
    }
    if rects.len() > max.max(MAX_PAIRWISE) {
        return row_bands(rects, max);
    }
    while rects.len() > max {
        let mut best = (f32::MAX, 0, 1);
        for a in 0..rects.len() {
            for b in a + 1..rects.len() {
                let waste = area(union(rects[a], rects[b])) - area(rects[a]) - area(rects[b]);
                if waste < best.0 {
                    best = (waste, a, b);
                }
            }
        }
        let (_, a, b) = best;
        rects[a] = union(rects[a], rects[b]);
        rects.swap_remove(b);
    }
    rects
}

impl FramePainter {
    /// A painter whose first frame is a full one.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether damage tracking is on (`RUSTY_GUI_DAMAGE=0` turns it off for comparison).
    fn enabled(&mut self) -> bool {
        !*self
            .off
            .get_or_insert_with(|| std::env::var("RUSTY_GUI_DAMAGE").is_ok_and(|v| v == "0"))
    }

    /// Timings of the last frame.
    #[must_use]
    pub fn last_report(&self) -> PaintReport {
        self.last
    }

    /// Forgets the last frame, so the next one is full.
    pub fn invalidate(&mut self) {
        self.previous.clear();
        self.blurs.clear();
    }

    fn check_fonts(&mut self) {
        let generation = crate::font::generation();
        if generation != self.font_generation {
            self.font_generation = generation;
            self.invalidate();
        }
    }

    /// Paints one frame onto `pixmap` over background `bg` using `paint`, which draws the whole
    /// window and may be called several times. Returns what changed.
    pub fn paint(
        &mut self,
        pixmap: &mut Pixmap,
        bg: Color,
        mut paint: impl FnMut(&mut Canvas<'_>),
    ) -> FrameDamage {
        self.check_fonts();
        if self.layered {
            self.layered = false;
            self.previous.clear();
        }
        if !self.enabled() {
            self.blurs.clear();
            self.full(pixmap, bg, None, &mut paint);
            self.last = PaintReport {
                full: true,
                damage_share: 1.0,
                ..PaintReport::default()
            };
            return FrameDamage::Full;
        }
        let (lw, lh) = Self::logical(pixmap);
        let started = crate::runtime::Instant::now();
        let mut tracker = Tracker::new(lw, lh);
        tracker.record(Rect::new(0.0, 0.0, lw, lh), Rect::new(0.0, 0.0, lw, lh), {
            let mut h = Hash64::new(1);
            h.color(bg);
            h.finish()
        });
        {
            let mut canvas = Canvas::tracking(pixmap, &mut tracker);
            paint(&mut canvas);
        }
        self.last.track_ms = started.elapsed().as_secs_f32() * 1000.0;
        self.settle(pixmap, tracker, bg, None, &mut paint)
    }

    /// Like [`Self::paint`], but splits the window into a backdrop (drawn between
    /// [`Canvas::begin_backdrop`] and [`Canvas::begin_foreground`]) and a foreground. The
    /// backdrop goes to `sink`; `pixmap` receives only the foreground, over transparent pixels,
    /// for the host to composite over the backdrop. `None` means this frame cannot be layered
    /// (no backdrop section, something unsupported in it, or a call that reads pixels): paint it
    /// with [`Self::paint`] instead.
    pub fn paint_layered(
        &mut self,
        pixmap: &mut Pixmap,
        sink: &mut dyn BackdropSink,
        mut paint: impl FnMut(&mut Canvas<'_>),
    ) -> Option<LayeredFrame> {
        if !self.enabled() {
            return None;
        }
        self.check_fonts();
        let (lw, lh) = Self::logical(pixmap);
        sink.begin();
        let started = crate::runtime::Instant::now();
        let mut tracker = Tracker::new(lw, lh);
        {
            let mut canvas = Canvas::tracking(pixmap, &mut tracker).with_sink(sink);
            paint(&mut canvas);
        }
        self.last.track_ms = started.elapsed().as_secs_f32() * 1000.0;
        if !tracker.saw_backdrop
            || tracker.backdrop_unsupported
            || tracker.opaque_at.get().is_some()
            || !tracker.blurs.is_empty()
        {
            // The caller paints this frame plainly, which drops a layered frame's hashes (they
            // describe the foreground only). A window that never layers keeps its own, so its
            // plain frames stay incremental.
            return None;
        }
        let hash = tracker.backdrop_hash.finish();
        let scene_taken = tracker.scene_taken;
        let first = !self.layered;
        self.layered = true;
        let backdrop_changed = first || hash != self.backdrop_hash;
        self.backdrop_hash = hash;
        if first {
            self.previous.clear();
        }
        let damage = self.settle(
            pixmap,
            tracker,
            Color::TRANSPARENT,
            Some(scene_taken),
            &mut paint,
        );
        Some(LayeredFrame {
            damage,
            backdrop_changed,
        })
    }

    fn logical(pixmap: &Pixmap) -> (f32, f32) {
        let scale = pixmap.scale_factor;
        (pixmap.width as f32 / scale, pixmap.height as f32 / scale)
    }

    fn full(
        &mut self,
        pixmap: &mut Pixmap,
        bg: Color,
        layered: Option<bool>,
        paint: &mut dyn FnMut(&mut Canvas<'_>),
    ) {
        let mut canvas = pixmap.canvas().with_blurs(&mut self.blurs);
        canvas.set_layered(layered);
        canvas.clear(bg);
        paint(&mut canvas);
    }

    /// Diffs `tracker` against the previous frame and repaints what changed, timing the repaint.
    fn settle(
        &mut self,
        pixmap: &mut Pixmap,
        tracker: Tracker,
        bg: Color,
        layered: Option<bool>,
        paint: &mut dyn FnMut(&mut Canvas<'_>),
    ) -> FrameDamage {
        let started = crate::runtime::Instant::now();
        let (lw, lh) = Self::logical(pixmap);
        self.last.opaque_at = tracker.opaque_at.get();
        let damage = self.settle_inner(pixmap, tracker, bg, layered, paint);
        self.last.repaint_ms = started.elapsed().as_secs_f32() * 1000.0;
        self.last.full = damage == FrameDamage::Full;
        self.last.damage_share = match &damage {
            FrameDamage::None => 0.0,
            FrameDamage::Full => 1.0,
            FrameDamage::Regions(rs) => {
                rs.iter().map(|r| r.width * r.height).sum::<f32>() / (lw * lh).max(1.0)
            }
        };
        damage
    }

    fn settle_inner(
        &mut self,
        pixmap: &mut Pixmap,
        tracker: Tracker,
        bg: Color,
        layered: Option<bool>,
        paint: &mut dyn FnMut(&mut Canvas<'_>),
    ) -> FrameDamage {
        let (lw, lh) = Self::logical(pixmap);
        let key = (pixmap.width, pixmap.height, pixmap.scale_factor.to_bits());
        let previous = std::mem::replace(&mut self.previous, tracker.cells.clone());
        let same_size = self.key == key && previous.len() == tracker.cells.len();
        self.key = key;
        if tracker.opaque_at.get().is_some() {
            // Neither the next frame nor a blur over the unhashed call has anything to compare
            // with.
            self.previous.clear();
            self.blurs.clear();
            self.full(pixmap, bg, layered, paint);
            return FrameDamage::Full;
        }
        if !same_size {
            self.blurs.clear();
        }
        if !self.blurs.begin(tracker.blurs) || !same_size {
            self.full(pixmap, bg, layered, paint);
            return FrameDamage::Full;
        }
        let damage = compare(&previous, &tracker.cells, tracker.cols, (lw, lh));
        if damage == FrameDamage::Full {
            self.full(pixmap, bg, layered, paint);
        }
        let FrameDamage::Regions(regions) = &damage else {
            return damage;
        };
        for region in regions {
            let mut canvas = pixmap.canvas().with_blurs(&mut self.blurs);
            canvas.set_layered(layered);
            canvas.limit_replay(*region);
            canvas.clear_clip(bg);
            paint(&mut canvas);
        }
        damage
    }
}

/// The areas whose cells are different from those before, in a window of this size.
fn compare(before: &[u64], now: &[u64], cols: usize, (lw, lh): (f32, f32)) -> FrameDamage {
    let mut dirty = Vec::new();
    for (i, (a, b)) in before.iter().zip(now).enumerate() {
        if a != b {
            let (x, y) = ((i % cols) as f32, (i / cols) as f32);
            dirty.push(Rect::new(x * CELL, y * CELL, CELL, CELL));
        }
    }
    if dirty.is_empty() {
        return FrameDamage::None;
    }
    if dirty.len() as f32 * CELL * CELL > FULL_SHARE * lw * lh {
        return FrameDamage::Full;
    }
    let window = Rect::new(0.0, 0.0, lw, lh);
    let regions = merge_regions(dirty, MAX_REGIONS).into_iter();
    FrameDamage::Regions(regions.filter_map(|r| r.intersection(&window)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::CornerRadii;

    fn scene(c: &mut Canvas<'_>, hover: bool, label: &str) {
        c.fill_rounded_rect(
            Rect::new(10.0, 10.0, 300.0, 200.0),
            CornerRadii::all(8.0),
            Color::rgba(40, 80, 120, 180),
        );
        if hover {
            c.fill_rounded_rect(
                Rect::new(20.0, 20.0, 80.0, 24.0),
                CornerRadii::all(6.0),
                Color::rgba(255, 255, 255, 60),
            );
        }
        c.draw_text(
            label,
            crate::Point::new(24.0, 100.0),
            14.0,
            crate::FontWeight::Regular,
            Color::WHITE,
        );
        c.fill_circle(crate::Point::new(250.0, 150.0), 6.0, Color::rgb(0, 200, 90));
    }

    #[test]
    fn partial_repaint_equals_a_full_repaint_and_only_touches_what_changed() {
        let mut painter = FramePainter::new();
        let mut pixmap = Pixmap::new(400, 300, 2.0);
        let bg = Color::rgb(10, 10, 14);
        let first = painter.paint(&mut pixmap, bg, |c| scene(c, false, "Hello"));
        assert_eq!(first, FrameDamage::Full);
        let same = painter.paint(&mut pixmap, bg, |c| scene(c, false, "Hello"));
        assert_eq!(
            same,
            FrameDamage::None,
            "an unchanged frame repaints nothing"
        );
        let hover = painter.paint(&mut pixmap, bg, |c| scene(c, true, "Hello"));
        let FrameDamage::Regions(r) = &hover else {
            panic!("expected regions, got {hover:?}");
        };
        let covered: f32 = r.iter().map(|r| r.width * r.height).sum();
        assert!(
            covered < 400.0 * 300.0 * 0.2,
            "hover damage is small: {covered}"
        );

        let mut reference = Pixmap::new(400, 300, 2.0);
        {
            let mut c = reference.canvas();
            c.clear(bg);
            scene(&mut c, true, "Hello");
        }
        assert_eq!(pixmap.data, reference.data, "identical to a full repaint");

        painter.paint(&mut pixmap, bg, |c| scene(c, false, "World"));
        let mut reference = Pixmap::new(400, 300, 2.0);
        {
            let mut c = reference.canvas();
            c.clear(bg);
            scene(&mut c, false, "World");
        }
        assert_eq!(pixmap.data, reference.data, "text change repaints exactly");
    }

    #[test]
    fn a_call_that_reads_pixels_forces_a_full_frame() {
        let mut painter = FramePainter::new();
        let mut pixmap = Pixmap::new(200, 100, 1.0);
        let bg = Color::rgb(0, 0, 0);
        let sample = |c: &mut Canvas<'_>| {
            let _ = c.read_pixel(crate::Point::ZERO);
        };
        painter.paint(&mut pixmap, bg, sample);
        assert_eq!(painter.paint(&mut pixmap, bg, sample), FrameDamage::Full);
    }

    /// A window blurred under a rounded dialog: `below` shows through the blur, `field` is typed
    /// text above it and `overlay` a second, smaller blur over both.
    fn dialog(c: &mut Canvas<'_>, below: u8, field: f32, overlay: bool) {
        for i in 0..8 {
            let stripe = Rect::new(i as f32 * 60.0, 0.0, 30.0, 300.0);
            c.fill_rect(stripe, Color::rgb(below, 40, 200));
        }
        c.fill_rounded_rect(
            Rect::new(40.0, 40.0, 200.0, 60.0),
            CornerRadii::all(9.0),
            Color::WHITE,
        );
        let window = Rect::new(0.0, 0.0, 480.0, 300.0);
        c.draw_frosted(window, CornerRadii::ZERO, 12.0, Color::rgba(0, 0, 0, 90));
        let card = Rect::new(90.5, 60.0, 260.0, 180.0);
        c.draw_frosted(
            card,
            CornerRadii::all(16.0),
            5.0,
            Color::rgba(30, 30, 40, 120),
        );
        c.fill_rect(Rect::new(120.0, 120.0, field, 20.0), Color::WHITE);
        if overlay {
            let menu = Rect::new(100.0, 110.0, 90.0, 60.0);
            c.push_clip(Rect::new(100.0, 110.0, 70.0, 60.0));
            c.draw_frosted(menu, CornerRadii::all(8.0), 6.0, Color::rgba(90, 0, 0, 60));
            c.pop_clip();
        }
    }

    #[test]
    fn typing_above_a_blur_repaints_only_the_field_and_matches_a_full_paint() {
        let bg = Color::rgb(10, 12, 14);
        for scale in [1.0, 1.5, 2.0] {
            let mut painter = FramePainter::new();
            let mut pixmap = Pixmap::new(480, 300, scale);
            // (below, field, overlay, expected full)
            let frames = [
                (10, 10.0, false, true),
                (10, 18.0, false, false),
                (10, 26.0, false, false),
                // A second blur appears over the field, then the field changes beneath it.
                (10, 26.0, true, true),
                (10, 34.0, true, true),
                // It closes again, and then the window under everything changes.
                (10, 34.0, false, false),
                (99, 34.0, false, true),
                (99, 40.0, false, false),
            ];
            for (i, (below, field, overlay, full)) in frames.into_iter().enumerate() {
                let damage = painter.paint(&mut pixmap, bg, |c| dialog(c, below, field, overlay));
                assert_eq!(
                    damage == FrameDamage::Full,
                    full,
                    "frame {i} at {scale}: {damage:?}"
                );
                assert_ne!(damage, FrameDamage::None, "frame {i} at {scale}");
                let mut reference = Pixmap::new(480, 300, scale);
                let mut c = reference.canvas();
                c.clear(bg);
                dialog(&mut c, below, field, overlay);
                assert!(
                    pixmap.data == reference.data,
                    "frame {i} at {scale} differs"
                );
            }
            let same = painter.paint(&mut pixmap, bg, |c| dialog(c, 99, 40.0, false));
            assert_eq!(same, FrameDamage::None);
        }
    }

    #[test]
    fn a_blur_over_an_unhashed_call_is_never_reused() {
        let mut painter = FramePainter::new();
        let mut pixmap = Pixmap::new(200, 100, 1.0);
        let frame = |c: &mut Canvas<'_>| {
            let _ = c.read_pixel(crate::Point::ZERO);
            c.blur_backdrop(Rect::new(0.0, 0.0, 60.0, 60.0), CornerRadii::ZERO, 4.0);
        };
        for _ in 0..3 {
            let damage = painter.paint(&mut pixmap, Color::BLACK, frame);
            assert_eq!(damage, FrameDamage::Full);
        }
    }

    #[test]
    fn regions_merge_down_to_the_limit_keeping_everything_covered() {
        let rects = vec![
            Rect::new(0.0, 0.0, 32.0, 32.0),
            Rect::new(300.0, 0.0, 32.0, 32.0),
            Rect::new(0.0, 300.0, 32.0, 32.0),
            Rect::new(300.0, 300.0, 32.0, 32.0),
            Rect::new(32.0, 0.0, 32.0, 32.0),
        ];
        let merged = merge_regions(rects.clone(), 3);
        assert_eq!(merged.len(), 3);
        for r in rects {
            assert!(
                merged.iter().any(|m| m.x <= r.x
                    && m.y <= r.y
                    && m.right() >= r.right()
                    && m.bottom() >= r.bottom()),
                "{r:?}"
            );
        }
    }

    #[test]
    fn thousands_of_isolated_cells_merge_without_pairing_them() {
        let cells: Vec<Rect> = (0..2_000)
            .map(|i| {
                Rect::new(
                    (i % 50) as f32 * 3.0 * CELL,
                    (i / 50) as f32 * 3.0 * CELL,
                    CELL,
                    CELL,
                )
            })
            .collect();
        let started = std::time::Instant::now();
        let merged = merge_regions(cells.clone(), MAX_REGIONS);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(merged.len() <= MAX_REGIONS);
        for r in cells {
            assert!(
                merged.iter().any(|m| m.x <= r.x
                    && m.y <= r.y
                    && m.right() >= r.right()
                    && m.bottom() >= r.bottom()),
                "{r:?}"
            );
        }
    }

    #[derive(Default)]
    struct Recorder {
        fills: Vec<(Rect, Color)>,
        images: Vec<std::sync::Arc<ImageData>>,
        calls: usize,
    }

    impl BackdropSink for Recorder {
        fn begin(&mut self) {
            self.fills.clear();
            self.images.clear();
            self.calls += 1;
        }
        fn fill(&mut self, rect: Rect, _: CornerRadii, color: Color) {
            self.fills.push((rect, color));
        }
        fn image(&mut self, data: &ImageData, _: Rect, _: Rect, _: CornerRadii, _: f32) {
            self.images.push(std::sync::Arc::new(data.clone()));
        }
    }

    fn picture(shade: u8) -> ImageData {
        ImageData::from_solid(16, 10, Color::rgb(shade, 60, 90))
    }

    fn layered_scene(c: &mut Canvas<'_>, img: &ImageData, hover: bool) {
        let all = Rect::new(0.0, 0.0, 400.0, 300.0);
        c.begin_backdrop();
        c.fill_rect(all, Color::rgb(10, 10, 14));
        c.draw_image(img, all, all, CornerRadii::ZERO, 1.0);
        c.fill_rect(all, Color::rgba(10, 10, 14, 90));
        c.begin_foreground();
        scene(c, hover, "Hello");
    }

    /// Replays the sink's backdrop and composites the foreground pixmap over it.
    fn composite(sink: &Recorder, fg: &Pixmap) -> Pixmap {
        let mut out = Pixmap::new(400, 300, 2.0);
        let mut c = out.canvas();
        let all = Rect::new(0.0, 0.0, 400.0, 300.0);
        for (rect, color) in &sink.fills[..1] {
            c.fill_rect(*rect, *color);
        }
        for img in &sink.images {
            c.draw_image(img, all, all, CornerRadii::ZERO, 1.0);
        }
        for (rect, color) in &sink.fills[1..] {
            c.fill_rect(*rect, *color);
        }
        c.draw_pixmap(fg, all, 1.0);
        drop(c);
        out
    }

    fn close(a: &Pixmap, b: &Pixmap) -> bool {
        a.data.iter().zip(&b.data).all(|(x, y)| x.abs_diff(*y) <= 2)
    }

    #[test]
    fn a_layered_frame_composites_to_the_same_picture_and_a_new_backdrop_repaints_no_foreground()
    -> Result<(), &'static str> {
        let mut painter = FramePainter::new();
        let mut sink = Recorder::default();
        let mut fg = Pixmap::new(400, 300, 2.0);
        let (a, b) = (picture(40), picture(200));
        let first = painter
            .paint_layered(&mut fg, &mut sink, |c| layered_scene(c, &a, false))
            .ok_or("expected layered frame")?;
        assert_eq!(first.damage, FrameDamage::Full);
        assert!(first.backdrop_changed);
        let mut reference = Pixmap::new(400, 300, 2.0);
        {
            let mut c = reference.canvas();
            layered_scene(&mut c, &a, false);
        }
        assert!(close(&composite(&sink, &fg), &reference), "first frame");

        let new_backdrop = painter
            .paint_layered(&mut fg, &mut sink, |c| layered_scene(c, &b, false))
            .ok_or("expected layered frame")?;
        assert_eq!(
            new_backdrop.damage,
            FrameDamage::None,
            "the foreground is untouched"
        );
        assert!(new_backdrop.backdrop_changed);

        let hover = painter
            .paint_layered(&mut fg, &mut sink, |c| layered_scene(c, &b, true))
            .ok_or("expected layered frame")?;
        assert!(
            matches!(hover.damage, FrameDamage::Regions(_)),
            "{:?}",
            hover.damage
        );
        assert!(!hover.backdrop_changed);
        let mut reference = Pixmap::new(400, 300, 2.0);
        {
            let mut c = reference.canvas();
            layered_scene(&mut c, &b, true);
        }
        assert!(close(&composite(&sink, &fg), &reference), "hover frame");
        Ok(())
    }

    #[test]
    fn a_frame_without_a_backdrop_section_is_not_layered() {
        let mut painter = FramePainter::new();
        let mut sink = Recorder::default();
        let mut pixmap = Pixmap::new(200, 100, 1.0);
        assert!(
            painter
                .paint_layered(&mut pixmap, &mut sink, |c| scene(c, false, "x"))
                .is_none()
        );
    }

    #[test]
    fn plain_frames_stay_incremental_when_the_host_tries_layering_first() {
        // A host asks `paint_layered` every frame; a window without a backdrop section gets
        // `None` and paints plainly. That must not cost the plain frames their hashes.
        let mut painter = FramePainter::new();
        let mut sink = Recorder::default();
        let mut pixmap = Pixmap::new(400, 300, 2.0);
        let bg = Color::rgb(0, 0, 0);
        let mut frame = |painter: &mut FramePainter, hover: bool| {
            assert!(
                painter
                    .paint_layered(&mut pixmap, &mut sink, |c| scene(c, hover, "x"))
                    .is_none()
            );
            painter.paint(&mut pixmap, bg, |c| scene(c, hover, "x"))
        };
        assert_eq!(frame(&mut painter, false), FrameDamage::Full);
        assert_eq!(frame(&mut painter, false), FrameDamage::None);
        assert!(matches!(frame(&mut painter, true), FrameDamage::Regions(_)));
    }
}
