//! Zero-dependency pure-Rust 2D software renderer with HiDPI scaling, analytical SDF
//! anti-aliased rounded rectangles, borders, focus rings, layered elevation shadows,
//! clipping stack, and proportional vector typography.

use crate::color::Color;
use crate::font::{self, FontWeight};
use crate::geometry::{CornerRadii, Point, Rect};
use crate::scene::{
    CirclePrim, GroupMark, ImageData, ImagePrim, LinePrim, PolygonPrim, Quad, SceneBuilder,
    SceneFragment, Shadow, TextRun,
};
use crate::theme::ThemeMode;
use std::sync::Arc;

mod blit;
pub(crate) use blit::render_layer;
mod gpu_scene;
pub use gpu_scene::{GlScene, GpuScene};
mod layers;
pub use layers::{CpuBackdrop, composite_bgra};
mod blur;
#[cfg(target_os = "macos")]
pub(crate) use blur::kernel as blur_kernel;
mod damage;
mod dashed;
pub(crate) mod fine;
mod text_wrap;

pub(crate) use damage::Hash64;
pub use damage::{BackdropSink, FrameDamage, FramePainter, LayeredFrame, PaintReport, Tracker};
pub use text_wrap::{TextAlign, VerticalAlign, WrappedText, measure_wrapped};

/// An RGBA8 pixel buffer rendered in physical pixels.
#[derive(Debug, Clone)]
pub struct Pixmap {
    /// Physical width in pixels.
    pub width: u32,
    /// Physical height in pixels.
    pub height: u32,
    /// Logical-to-physical scale factor (`1.0` standard, `2.0` Retina).
    pub scale_factor: f32,
    /// Row-major RGBA8 pixel data (`width * height * 4` bytes).
    pub data: Vec<u8>,
}

/// `len` zero bytes, or `None` when the system has no room for them.
///
/// Fresh pages of the system are zero already. Asking for them, instead of writing zeros, leaves a
/// large buffer without memory until something is drawn into it. A window the GPU draws never does.
fn zeroed(len: usize) -> Option<Vec<u8>> {
    let layout = std::alloc::Layout::array::<u8>(len)
        .ok()
        .filter(|l| l.size() > 0)?;
    // SAFETY: the layout is not empty, and the vector takes over exactly this allocation, whose
    // bytes are all initialised.
    unsafe {
        let at = std::alloc::alloc_zeroed(layout);
        (!at.is_null()).then(|| Vec::from_raw_parts(at, len, len))
    }
}

/// Appends zeros up to `len` bytes in blocks: one byte at a time is most of the work of a frame
/// without optimization.
pub(crate) fn fill_zero(data: &mut Vec<u8>, len: usize) {
    const ZERO: [u8; 16 << 10] = [0; 16 << 10];
    while data.len() < len {
        data.extend_from_slice(&ZERO[..ZERO.len().min(len - data.len())]);
    }
}

/// Makes every pixel of `run` the same. A long run repeats its beginning, which stays in the
/// fastest cache.
fn fill_pixels(run: &mut [u8], pixel: [u8; 4]) {
    const START: usize = 64 * 4;
    const BLOCK: usize = 8 << 10;
    let single = if run.len() > START * 2 {
        START
    } else {
        run.len()
    };
    for p in run[..single].chunks_exact_mut(4) {
        p.copy_from_slice(&pixel);
    }
    let mut done = single;
    while done < run.len() {
        let (ready, rest) = run.split_at_mut(done);
        let n = done.min(BLOCK).min(rest.len());
        rest[..n].copy_from_slice(&ready[..n]);
        done += n;
    }
}

impl Pixmap {
    /// Allocates a new transparent pixmap sized for logical dimensions at `scale_factor`.
    ///
    /// A size over 32768 a side or [`MAX_IMAGE_BYTES`](crate::scene::MAX_IMAGE_BYTES) in all,
    /// or one the system cannot allocate, yields a 1×1 pixmap.
    #[must_use]
    pub fn new(logical_width: u32, logical_height: u32, scale_factor: f32) -> Self {
        let scale = scale_factor.clamp(1.0, 4.0);
        let width = ((logical_width as f32) * scale).round().max(1.0) as u32;
        let height = ((logical_height as f32) * scale).round().max(1.0) as u32;
        Self::allocate(width, height, scale)
    }

    /// Allocates a transparent pixmap with an exact physical size at `scale_factor`.
    ///
    /// Unlike [`Pixmap::new`], the dimensions are physical pixels, so offscreen layers
    /// can be sized to whole device pixels. Empty sizes are clamped to one pixel, and
    /// sizes over the limits of [`Pixmap::new`] yield a 1×1 pixmap.
    #[must_use]
    pub fn with_physical_size(width: u32, height: u32, scale_factor: f32) -> Self {
        Self::allocate(width.max(1), height.max(1), scale_factor.clamp(1.0, 4.0))
    }

    fn allocate(width: u32, height: u32, scale_factor: f32) -> Self {
        let data = ImageData::byte_len(width, height).and_then(zeroed);
        match data {
            Some(data) => Self {
                width,
                height,
                scale_factor,
                data,
            },
            None => Self {
                width: 1,
                height: 1,
                scale_factor,
                data: vec![0; 4],
            },
        }
    }

    /// Reads the color of the physical pixel at `(x, y)`.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Color {
        if x >= self.width || y >= self.height {
            return Color::TRANSPARENT;
        }
        let i = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        Color::rgba(
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        )
    }

    /// Reads the colour at logical coordinate `pos` (`physical = logical * scale_factor`).
    /// `None` outside the pixmap or for non-finite coordinates.
    #[must_use]
    pub fn read_logical(&self, pos: Point) -> Option<Color> {
        if !pos.x.is_finite() || !pos.y.is_finite() || pos.x < 0. || pos.y < 0. {
            return None;
        }
        let x = (pos.x * self.scale_factor).floor();
        let y = (pos.y * self.scale_factor).floor();
        (x < self.width as f32 && y < self.height as f32).then(|| self.pixel(x as u32, y as u32))
    }

    /// Returns a drawing canvas targeting this pixmap.
    pub fn canvas(&mut self) -> Canvas<'_> {
        Canvas::new(self)
    }

    /// Returns a canvas whose logical coordinate `origin` maps to this pixmap's top-left
    /// corner, so content laid out in window coordinates can be painted into a small
    /// offscreen pixmap without moving it.
    pub fn canvas_at(&mut self, origin: Point) -> Canvas<'_> {
        Canvas::with_origin(self, origin)
    }

    /// Logical size of this pixmap (`physical / scale_factor`).
    #[must_use]
    pub fn logical_size(&self) -> crate::Size {
        crate::Size::new(
            self.width as f32 / self.scale_factor,
            self.height as f32 / self.scale_factor,
        )
    }
}

/// CPU rasterizing drawing surface over a `Pixmap` using logical pixel coordinates.
///
/// This is the pixel-producing half of [`Canvas`]; the CPU renderer replays recorded
/// scenes through it, and `Canvas` delegates to it when it targets a pixmap.
pub(crate) struct Raster<'a> {
    pixmap: &'a mut Pixmap,
    /// Clip rectangles in pixmap-local logical coordinates.
    clip_stack: Vec<Rect>,
    /// A host replay limit is not a widget visibility clip.
    damage_clip: Option<Rect>,
    /// Logical coordinate of the pixmap's top-left corner (zero for window canvases).
    origin: Point,
    /// When set, drawing calls are recorded here instead of rasterised (see [`FramePainter`]).
    tracker: Option<&'a mut Tracker>,
    /// While tracking a layered frame: receives the backdrop section.
    sink: Option<&'a mut dyn BackdropSink>,
    /// Painting the foreground of a layered frame: backdrop calls are skipped.
    layered: bool,
    /// Currently inside the skipped backdrop section.
    skip: bool,
    /// Painting the foreground of a layered frame whose backdrop scene the host took.
    scene_taken: bool,
    /// While a [`FramePainter`] repaints: blur results of earlier frames.
    blurs: Option<&'a mut blur::BlurCache>,
}

impl<'a> Raster<'a> {
    /// Creates a new canvas bound to `pixmap`.
    pub fn new(pixmap: &'a mut Pixmap) -> Self {
        Self::with_origin(pixmap, Point::ZERO)
    }

    /// Creates a canvas bound to `pixmap` whose logical coordinate `origin` is the
    /// pixmap's top-left corner. All drawing, clipping and [`Canvas::current_clip`]
    /// use the shifted (user) coordinate space.
    pub fn with_origin(pixmap: &'a mut Pixmap, origin: Point) -> Self {
        let full = Rect::new(
            0.0,
            0.0,
            pixmap.width as f32 / pixmap.scale_factor,
            pixmap.height as f32 / pixmap.scale_factor,
        );
        Self {
            pixmap,
            clip_stack: vec![full],
            damage_clip: None,
            origin,
            tracker: None,
            sink: None,
            layered: false,
            skip: false,
            scene_taken: false,
            blurs: None,
        }
    }

    /// Makes this canvas paint the foreground of a layered frame (`Some`, with whether the host
    /// took the backdrop scene) or a plain frame (`None`).
    pub(crate) fn set_layered(&mut self, layered: Option<bool>) {
        self.layered = layered.is_some();
        self.scene_taken = layered == Some(true);
    }

    /// Sends the backdrop section of a tracked layered frame to `sink`.
    #[must_use]
    pub fn with_sink(mut self, sink: &'a mut dyn BackdropSink) -> Self {
        self.sink = Some(sink);
        self
    }

    /// Marks the start of the window backdrop: a full-window fill and image. Hosts that
    /// composite the backdrop under the foreground themselves take these calls (see
    /// [`FramePainter::paint_layered`]); everywhere else this changes nothing.
    pub fn begin_backdrop(&mut self) {
        if let Some(t) = self.tracker.as_deref_mut() {
            t.set_backdrop(true);
        }
        if self.layered {
            self.skip = true;
        }
    }

    fn backdrop_textured_scene(
        &mut self,
        scene: &GpuScene,
        rect: Rect,
        time: f32,
        images: &[&ImageData],
    ) -> bool {
        if self.skip {
            return self.scene_taken;
        }
        let mut h = Hash64::new(15);
        h.str(scene.id).rect(rect).f32(time);
        match (self.sink.as_deref_mut(), self.tracker.as_deref_mut()) {
            (Some(sink), Some(t)) if t.in_backdrop => {
                for img in images {
                    h.u64(img.texture_id().0);
                }
                let taken = if images.is_empty() {
                    sink.scene(scene, rect, time)
                } else {
                    sink.textured_scene(scene, rect, time, images)
                };
                if taken {
                    t.backdrop_op(h);
                    t.scene_taken = true;
                }
                taken
            }
            _ => false,
        }
    }

    /// Marks the end of the backdrop and the start of everything drawn over it.
    pub fn begin_foreground(&mut self) {
        if let Some(t) = self.tracker.as_deref_mut() {
            t.set_backdrop(false);
        }
        self.skip = false;
    }

    /// Whether calls are intercepted (tracked or skipped) instead of rasterised.
    fn hooked(&self) -> bool {
        self.tracker.is_some() || self.skip
    }

    /// Whether a tracked call belongs to the backdrop section.
    fn in_backdrop(&self) -> bool {
        self.tracker.as_deref().is_some_and(|t| t.in_backdrop)
    }

    /// A canvas over `pixmap` (only its size is read) that records every drawing call into
    /// `tracker` and rasterises nothing.
    pub fn tracking(pixmap: &'a mut Pixmap, tracker: &'a mut Tracker) -> Self {
        let mut canvas = Self::with_origin(pixmap, Point::ZERO);
        canvas.tracker = Some(tracker);
        canvas
    }

    /// Records a drawing call when tracking: `bounds` (pixmap-local logical) is what it may
    /// touch and `op` its hash. `true` means the caller must not rasterise.
    fn track(&mut self, bounds: Rect, op: Hash64) -> bool {
        if self.skip {
            return true;
        }
        let clip = self.local_clip();
        match self.tracker.as_deref_mut() {
            Some(t) if t.in_backdrop => {
                t.backdrop_unsupported();
                true
            }
            Some(t) => {
                t.record(bounds, clip, op.finish());
                true
            }
            None => false,
        }
    }

    /// A backdrop fill goes to the sink, or makes the frame unlayerable without one.
    fn backdrop_fill(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        let mut h = Hash64::new(13);
        h.rect(rect)
            .f32(radii.top_left)
            .f32(radii.top_right)
            .f32(radii.bottom_right)
            .f32(radii.bottom_left)
            .color(color);
        match (self.sink.as_deref_mut(), self.tracker.as_deref_mut()) {
            (Some(sink), Some(t)) => {
                sink.fill(rect, radii, color);
                t.backdrop_op(h);
            }
            (_, Some(t)) => t.backdrop_unsupported(),
            _ => {}
        }
    }

    /// A backdrop image goes to the sink, or makes the frame unlayerable without one.
    fn backdrop_image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        let mut h = Hash64::new(14);
        h.u64(data.texture_id().0)
            .rect(mapping)
            .rect(rect)
            .f32(opacity)
            .f32(radii.top_left)
            .f32(radii.top_right)
            .f32(radii.bottom_right)
            .f32(radii.bottom_left);
        match (self.sink.as_deref_mut(), self.tracker.as_deref_mut()) {
            (Some(sink), Some(t)) => {
                sink.image(data, mapping, rect, radii, opacity);
                t.backdrop_op(h);
            }
            (_, Some(t)) => t.backdrop_unsupported(),
            _ => {}
        }
    }

    /// [`Self::track`] for sibling modules.
    fn track_bounds(&mut self, bounds: Rect, op: Hash64) -> bool {
        self.track(bounds, op)
    }

    /// Tracking only: notes a call that reads the pixels beneath it, so the frame is repainted
    /// in full. `true` means the caller must not rasterise.
    #[track_caller]
    fn track_opaque(&mut self) -> bool {
        if self.skip {
            return true;
        }
        match self.tracker.as_deref_mut() {
            Some(t) => {
                t.mark_opaque(std::panic::Location::caller());
                true
            }
            None => false,
        }
    }

    /// Reads back what has been painted at user-space coordinate `pos` (the canvas origin is
    /// honoured). `None` outside the pixmap. Useful for eyedroppers and tests.
    #[must_use]
    #[track_caller]
    pub fn read_pixel(&self, pos: Point) -> Option<Color> {
        if let Some(t) = self.tracker.as_deref() {
            t.mark_opaque(std::panic::Location::caller());
        }
        self.pixmap
            .read_logical(Point::new(pos.x - self.origin.x, pos.y - self.origin.y))
    }

    /// Logical coordinate of the underlying pixmap's top-left corner.
    #[must_use]
    pub fn origin(&self) -> Point {
        self.origin
    }

    /// Returns the underlying pixmap's physical-to-logical scale factor.
    #[must_use]
    pub fn scale_factor(&self) -> f32 {
        self.pixmap.scale_factor
    }

    #[inline]
    fn rel(&self, r: Rect) -> Rect {
        Rect::new(r.x - self.origin.x, r.y - self.origin.y, r.width, r.height)
    }

    #[inline]
    fn rel_pt(&self, p: Point) -> Point {
        Point::new(p.x - self.origin.x, p.y - self.origin.y)
    }

    /// Returns the active clip rectangle in pixmap-local logical pixels.
    fn local_clip(&self) -> Rect {
        let clip = self.widget_clip();
        self.damage_clip
            .map_or(clip, |r| clip.intersection(&r).unwrap_or(Rect::ZERO))
    }

    fn widget_clip(&self) -> Rect {
        self.clip_stack.last().copied().unwrap_or(Rect::ZERO)
    }

    /// Returns the active clip rectangle in logical pixels.
    #[must_use]
    pub fn current_clip(&self) -> Rect {
        let c = self.widget_clip();
        Rect::new(c.x + self.origin.x, c.y + self.origin.y, c.width, c.height)
    }

    /// Pushes a new clip rectangle intersected with the current clip region.
    pub fn push_clip(&mut self, rect: Rect) {
        let rect = self.rel(rect);
        let next = self.widget_clip().intersection(&rect).unwrap_or(Rect::ZERO);
        self.clip_stack.push(next);
    }

    /// Restores the previous clip rectangle.
    pub fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    /// Clears the entire pixmap to `color`.
    pub fn clear(&mut self, color: Color) {
        if self.skip {
            return;
        }
        if let Some(t) = self.tracker.as_deref_mut() {
            if t.in_backdrop {
                t.backdrop_unsupported();
            } else {
                let full = self.clip_stack[0];
                let mut h = Hash64::new(2);
                h.color(color);
                t.record(full, full, h.finish());
            }
            return;
        }
        if let Some(region) = self.damage_clip {
            // Clear ignores widget clips but cannot erase unchanged backing pixels.
            if let Some(bounds) = self.pixel_bounds_unclipped(region) {
                self.clear_bounds(bounds, color);
            }
            return;
        }
        fill_pixels(&mut self.pixmap.data, [color.r, color.g, color.b, color.a]);
    }

    fn pixel_bounds(&self, bounds: Rect) -> Option<PixelBounds> {
        let r = bounds.intersection(&self.local_clip())?;
        let scale = self.pixmap.scale_factor;
        Some(PixelBounds {
            x0: (r.x * scale).floor() as u32,
            y0: (r.y * scale).floor() as u32,
            x1: ((r.right() * scale).ceil() as u32).min(self.pixmap.width),
            y1: ((r.bottom() * scale).ceil() as u32).min(self.pixmap.height),
        })
    }

    /// Physical pixel bounds of a pixmap-local logical rectangle, ignoring the clip.
    fn pixel_bounds_unclipped(&self, r: Rect) -> Option<PixelBounds> {
        let scale = self.pixmap.scale_factor;
        let b = PixelBounds {
            x0: (r.x * scale).floor().max(0.0) as u32,
            y0: (r.y * scale).floor().max(0.0) as u32,
            x1: ((r.right() * scale).ceil().max(0.0) as u32).min(self.pixmap.width),
            y1: ((r.bottom() * scale).ceil().max(0.0) as u32).min(self.pixmap.height),
        };
        (b.x1 > b.x0 && b.y1 > b.y0).then_some(b)
    }

    #[track_caller]
    pub(crate) fn clear_clip(&mut self, color: Color) {
        if self.track_opaque() {
            return;
        }
        if let Some(r) = self.pixel_bounds(self.local_clip()) {
            self.clear_bounds(r, color);
        }
    }

    fn clear_bounds(&mut self, r: PixelBounds, color: Color) {
        let w = self.pixmap.width as usize;
        for y in r.y0..r.y1 {
            let row = y as usize * w;
            let run = (row + r.x0 as usize) * 4..(row + r.x1 as usize) * 4;
            fill_pixels(
                &mut self.pixmap.data[run],
                [color.r, color.g, color.b, color.a],
            );
        }
    }

    pub(crate) fn draw_custom_shadow(&mut self, shadow: &Shadow, offset: Point) {
        let offset = self.rel_pt(offset);
        if self.hooked() {
            let mut h = Hash64::new(3);
            h.rect(shadow.bounds)
                .f32(offset.x)
                .f32(offset.y)
                .f32(shadow.offset.x)
                .f32(shadow.offset.y)
                .f32(shadow.blur_radius)
                .f32(shadow.spread)
                .color(shadow.color);
            let r = shadow.bounds;
            let pad = shadow.blur_radius
                + shadow.spread.abs()
                + shadow.offset.x.abs().max(shadow.offset.y.abs())
                + 2.0;
            let bounds = Rect::new(r.x + offset.x, r.y + offset.y, r.width, r.height).inflate(pad);
            self.track(bounds, h);
            return;
        }
        self.draw_custom_shadow_local(shadow, offset);
    }

    fn draw_custom_shadow_local(&mut self, shadow: &Shadow, offset: Point) {
        if shadow.color.a == 0 || shadow.bounds.is_empty() {
            return;
        }
        let scale = self.pixmap.scale_factor;
        let shadow_rect = Rect::new(
            shadow.bounds.x + offset.x + shadow.offset.x,
            shadow.bounds.y + offset.y + shadow.offset.y,
            shadow.bounds.width,
            shadow.bounds.height,
        )
        .inflate(shadow.spread);
        if shadow_rect.is_empty() {
            return;
        }
        let blur = shadow.blur_radius.max(0.0);
        let expanded = shadow_rect.inflate(blur + 1.0);
        let Some(vis) = self.pixel_bounds(expanded) else {
            return;
        };

        let cx = (shadow_rect.x + shadow_rect.width * 0.5) * scale;
        let cy = (shadow_rect.y + shadow_rect.height * 0.5) * scale;
        let hx = shadow_rect.width * 0.5 * scale;
        let hy = shadow_rect.height * 0.5 * scale;
        let blur_px = blur * scale;
        let max_r = hx.min(hy);
        let r_tl = ((shadow.radii.top_left + shadow.spread).max(0.0) * scale).min(max_r);
        let r_tr = ((shadow.radii.top_right + shadow.spread).max(0.0) * scale).min(max_r);
        let r_br = ((shadow.radii.bottom_right + shadow.spread).max(0.0) * scale).min(max_r);
        let r_bl = ((shadow.radii.bottom_left + shadow.spread).max(0.0) * scale).min(max_r);

        for py in vis.y0..vis.y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in vis.x0..vis.x1 {
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                let falloff = if blur_px <= 0.5 {
                    (0.5 - dist).clamp(0.0, 1.0)
                } else if dist < blur_px {
                    let t = (1.0 - (dist.max(0.0) / blur_px)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                } else {
                    0.0
                };
                if falloff > 0.004 {
                    self.blend_pixel(px, py, shadow.color, falloff);
                }
            }
        }
    }

    /// Samples an RGBA image bilinearly over `mapping`, cropped to the rounded
    /// destination `rect`. The mapping may be larger for center-cropped content.
    pub fn draw_image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        let (mapping, rect) = (self.rel(mapping), self.rel(rect));
        if self.hooked() {
            if self.in_backdrop() {
                self.backdrop_image(data, mapping, rect, radii, opacity);
                return;
            }
            let mut h = Hash64::new(4);
            h.u64(data.texture_id().0)
                .rect(mapping)
                .rect(rect)
                .f32(opacity)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left);
            self.track(rect, h);
            return;
        }
        self.draw_image_local(data, mapping, rect, radii, opacity);
    }

    fn draw_image_local(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        let nothing = data.is_empty() || data.painting().is_some() || mapping.is_empty();
        if nothing || !opacity.is_finite() || opacity <= 0. {
            return;
        }
        let Some(rect) = mapping.intersection(&rect) else {
            return;
        };
        let Some(vis) = self.pixel_bounds(rect) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let dst_x0 = mapping.x * scale;
        let dst_y0 = mapping.y * scale;
        let dst_w = mapping.width * scale;
        let dst_h = mapping.height * scale;
        let cx = rect.center().x * scale;
        let cy = rect.center().y * scale;
        let hx = rect.width * scale * 0.5;
        let hy = rect.height * scale * 0.5;
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);
        let data = data.sized(dst_w, dst_h);
        let src_w = data.width();
        let src_h = data.height();
        let rgba = data.rgba();
        let opacity = opacity.clamp(0.0, 1.0);

        // Opaque sources (backdrops, photos) take an integer bilinear path over the span of
        // each row that the rounded shape fully covers; edges keep the exact analytic path.
        let opaque = data.is_opaque();
        let r_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        let columns: Vec<(usize, usize, u32)> = if opaque {
            (vis.x0..vis.x1)
                .map(|px| {
                    let u = ((px as f32 + 0.5 - dst_x0) / dst_w).clamp(0.0, 1.0);
                    let sx = (u * (src_w as f32) - 0.5).clamp(0.0, (src_w - 1) as f32);
                    let x0 = sx.floor();
                    let x1 = (x0 as u32 + 1).min(src_w - 1);
                    (
                        x0 as usize * 4,
                        x1 as usize * 4,
                        ((sx - x0) * 1024.0).round() as u32,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let op8 = (opacity * 255.0).round() as u32;
        // Rows' fully covered span, `(first, end)` in pixels; empty for edge rows.
        let span = |py: u32| -> (u32, u32) {
            let dy = (py as f32 + 0.5) - cy;
            let reach = inner_reach(dy, hx, hy, r_max, 0.5);
            if opaque && reach >= 0.0 {
                let f0 = ((cx - reach - 0.5).ceil().max(vis.x0 as f32) as u32).min(vis.x1);
                let f1 = (((cx + reach - 0.5).floor() + 1.0).max(f0 as f32) as u32).min(vis.x1);
                (f0, f1)
            } else {
                (vis.x1, vis.x1)
            }
        };
        let job = opaque.then_some(OpaqueBlit {
            rgba,
            src_w,
            src_h,
            columns: &columns,
            x_base: vis.x0,
            dst_y0,
            dst_h,
            op8,
            opacity,
        });
        let width = self.pixmap.width as usize;
        // Whole rows of the pixmap, the first of them row `first`.
        let paint = |region: &mut [u8], first: u32| {
            if let Some(job) = &job {
                job.rows(region, width, first, &span);
            }
            for (py, row) in (first..).zip(region.chunks_exact_mut(width * 4)) {
                let fy = py as f32 + 0.5;
                let dy = fy - cy;
                let v = ((fy - dst_y0) / dst_h).clamp(0.0, 1.0);
                let (f0, f1) = span(py);
                let mut px = vis.x0;
                while px < vis.x1 {
                    if px == f0 && f0 < f1 {
                        // Already drawn by the opaque pass.
                        px = f1;
                        continue;
                    }
                    let fx = px as f32 + 0.5;
                    let dx = fx - cx;
                    let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                    let shape_cov = (0.5 - sd_rounded_box(dx, dy, hx, hy, r)).clamp(0., 1.);
                    if shape_cov > 0.0 {
                        let u = ((fx - dst_x0) / dst_w).clamp(0.0, 1.0);
                        let texel = sample_bilinear(rgba, src_w, src_h, u, v);
                        if texel.a > 0 {
                            let i = px as usize * 4;
                            blend_rgba(&mut row[i..i + 4], texel, opacity * shape_cov);
                        }
                    }
                    px += 1;
                }
            }
        };
        let rows = (vis.y1 - vis.y0) as usize;
        let area = rows * (vis.x1 - vis.x0) as usize;
        let threads = if area >= PARALLEL_BLIT_PIXELS {
            blit_threads().min(rows)
        } else {
            1
        };
        let region =
            &mut self.pixmap.data[vis.y0 as usize * width * 4..vis.y1 as usize * width * 4];
        if threads <= 1 {
            paint(region, vis.y0);
        } else {
            let per = rows.div_ceil(threads);
            std::thread::scope(|scope| {
                for (i, chunk) in region.chunks_mut(per * width * 4).enumerate() {
                    let paint = &paint;
                    scope.spawn(move || paint(chunk, vis.y0 + (i * per) as u32));
                }
            });
        }
    }

    /// Fills an anti-aliased rounded rectangle using an analytical signed distance field.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        let rect = self.rel(rect);
        if self.hooked() {
            if self.in_backdrop() {
                self.backdrop_fill(rect, radii, color);
                return;
            }
            let mut h = Hash64::new(5);
            h.rect(rect)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left)
                .color(color);
            self.track(rect, h);
            return;
        }
        self.fill_rounded_rect_local(rect, radii, color);
    }

    pub(crate) fn fill_rounded_rect_local(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        if color.a == 0 || rect.is_empty() {
            return;
        }
        let Some(visible) = rect.intersection(&self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (rect.x + rect.width * 0.5) * scale;
        let cy = (rect.y + rect.height * 0.5) * scale;
        let hx = rect.width * 0.5 * scale;
        let hy = rect.height * 0.5 * scale;
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);

        // Fast interior: per row, the run of pixels guaranteed 100% inside the rounded rect. A row
        // in a corner's band starts where the corner circle (shrunk by 1.5 device pixels, so
        // every pixel of the run is at least a pixel inside the edge) has its left or right
        // end; only the few anti-aliased pixels beside the run pay for the distance field.
        let inner_y0 = (cy - hy + 1.0).ceil().max(y0 as f32) as u32;
        let inner_y1 = (cy + hy - 1.0).floor().min(y1 as f32).max(inner_y0 as f32) as u32;
        let full_x0 = (cx - hx + 1.0).ceil().max(x0 as f32) as u32;
        let full_x1 = (cx + hx - 1.0).floor().min(x1 as f32).max(full_x0 as f32) as u32;
        // How far in from a straight side the circle of a corner of radius `r` reaches on a row
        // `dy` from the middle: `None` where the row is on the corner's antialiased rim.
        let reach = |dy: f32, r: f32| -> Option<f32> {
            let dv = dy.abs() - (hy - r);
            if r <= 0.0 || dv <= 0.0 {
                return Some(0.0);
            }
            let inner = r - 1.5;
            (dv <= inner).then(|| r - (inner * inner - dv * dv).sqrt())
        };

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let (fast_x0, fast_x1) = if py >= inner_y0 && py < inner_y1 {
                let (rl, rr) = if dy < 0.0 { (r_tl, r_tr) } else { (r_bl, r_br) };
                match (reach(dy, rl), reach(dy, rr)) {
                    (Some(l), Some(r)) => {
                        let start = ((cx - hx + l - 0.5).ceil().max(full_x0 as f32)) as u32;
                        let end = (((cx + hx - r - 0.5).floor() + 1.0).min(full_x1 as f32)) as u32;
                        (start, end.max(start))
                    }
                    _ => (x1, x1),
                }
            } else {
                (x1, x1)
            };

            let mut px = x0;
            while px < x1 {
                if px == fast_x0 && fast_x0 < fast_x1 {
                    self.fill_span(py, fast_x0, fast_x1, color);
                    px = fast_x1;
                    continue;
                }
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                let coverage = (0.5 - dist).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend_pixel(px, py, color, coverage);
                }
                px += 1;
            }
        }
    }

    /// Strokes an inner-aligned anti-aliased rounded rectangle border.
    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        stroke_width: f32,
        color: Color,
    ) {
        let rect = self.rel(rect);
        if self.hooked() {
            let mut h = Hash64::new(6);
            h.rect(rect)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left)
                .f32(stroke_width)
                .color(color);
            self.track(rect.inflate(stroke_width), h);
            return;
        }
        self.stroke_rounded_rect_local(rect, radii, stroke_width, color);
    }

    fn stroke_rounded_rect_local(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        stroke_width: f32,
        color: Color,
    ) {
        if color.a == 0 || stroke_width <= 0.0 || rect.is_empty() {
            return;
        }
        let Some(visible) = rect.intersection(&self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (rect.x + rect.width * 0.5) * scale;
        let cy = (rect.y + rect.height * 0.5) * scale;
        let hx = rect.width * 0.5 * scale;
        let hy = rect.height * 0.5 * scale;
        let sw = (stroke_width * scale).max(1.0);
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);

        // The interior has zero coverage: skip it per row instead of evaluating its distance.
        let r_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let reach = inner_reach(dy, hx, hy, r_max, sw + 1.0);
            let (skip0, skip1) = if reach >= 0.0 {
                let a = ((cx - reach - 0.5).ceil().max(x0 as f32) as u32).min(x1);
                let b = (((cx + reach - 0.5).floor() + 1.0).max(a as f32) as u32).min(x1);
                (a, b)
            } else {
                (x1, x1)
            };
            let mut px = x0;
            while px < x1 {
                if px == skip0 && skip0 < skip1 {
                    px = skip1;
                    continue;
                }
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                // Inner border band lies in [-sw, 0].
                let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
                let inner_cov = (dist + sw + 0.5).clamp(0.0, 1.0);
                let coverage = outer_cov.min(inner_cov);
                if coverage > 0.0 {
                    self.blend_pixel(px, py, color, coverage);
                }
                px += 1;
            }
        }
    }

    /// Draws a subtle layered elevation shadow behind `rect` (`level` in `1..=4`).
    pub fn draw_elevation_shadow(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        level: u8,
        mode: ThemeMode,
    ) {
        let rect = self.rel(rect);
        if self.hooked() {
            let mut h = Hash64::new(7);
            h.rect(rect)
                .f32(radii.top_left)
                .f32(radii.top_right)
                .f32(radii.bottom_right)
                .f32(radii.bottom_left)
                .u64(u64::from(level))
                .u64(mode as u64);
            self.track(rect.inflate(44.0), h);
            return;
        }
        self.draw_elevation_shadow_local(rect, radii, level, mode);
    }

    fn draw_elevation_shadow_local(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        level: u8,
        mode: ThemeMode,
    ) {
        if level == 0 || rect.is_empty() {
            return;
        }
        let (blur, y_offset, alpha_scale) = match level {
            1 => (4.0_f32, 1.0_f32, 0.10_f32),
            2 => (10.0, 3.0, 0.14),
            3 => (18.0, 6.0, 0.20),
            _ => (28.0, 10.0, 0.26),
        };
        let alpha = match mode {
            ThemeMode::Dark => alpha_scale * 1.4,
            ThemeMode::Light => alpha_scale * 0.65,
        };
        let shadow_rect = Rect::new(rect.x, rect.y + y_offset, rect.width, rect.height);
        let expanded = shadow_rect.inflate(blur);
        let Some(visible) = expanded.intersection(&self.local_clip()) else {
            return;
        };

        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = (shadow_rect.x + shadow_rect.width * 0.5) * scale;
        let cy = (shadow_rect.y + shadow_rect.height * 0.5) * scale;
        let hx = shadow_rect.width * 0.5 * scale;
        let hy = shadow_rect.height * 0.5 * scale;
        let blur_px = (blur * scale).max(1.0);
        let max_r = hx.min(hy);
        let r_tl = (radii.top_left * scale).min(max_r);
        let r_tr = (radii.top_right * scale).min(max_r);
        let r_br = (radii.bottom_right * scale).min(max_r);
        let r_bl = (radii.bottom_left * scale).min(max_r);
        let shadow_color = Color::rgba(0, 0, 0, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);

        // Skip the opaque core fully covered by `rect` itself.
        let r_max = r_tl.max(r_tr).max(r_br).max(r_bl);
        let skip_x0 = ((rect.x * scale) + r_max + 1.0).ceil().max(x0 as f32) as u32;
        let skip_x1 = ((rect.right() * scale) - r_max - 1.0)
            .floor()
            .min(x1 as f32)
            .max(skip_x0 as f32) as u32;
        let skip_y0 = ((rect.y * scale) + r_max + 1.0).ceil().max(y0 as f32) as u32;
        let skip_y1 = ((rect.bottom() * scale) - r_max - 1.0)
            .floor()
            .min(y1 as f32)
            .max(skip_y0 as f32) as u32;

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let in_skip_y = py >= skip_y0 && py < skip_y1;
            let mut px = x0;
            while px < x1 {
                if in_skip_y && px == skip_x0 && skip_x0 < skip_x1 {
                    px = skip_x1;
                    continue;
                }
                let dx = (px as f32 + 0.5) - cx;
                let r = select_corner_radius(dx, dy, r_tl, r_tr, r_br, r_bl);
                let dist = sd_rounded_box(dx, dy, hx, hy, r);
                if dist < blur_px {
                    let t = (1.0 - (dist.max(0.0) / blur_px)).clamp(0.0, 1.0);
                    let falloff = t * t * (3.0 - 2.0 * t);
                    if falloff > 0.004 {
                        self.blend_pixel(px, py, shadow_color, falloff);
                    }
                }
                px += 1;
            }
        }
    }

    /// Draws an anti-aliased line segment between `a` and `b`.
    pub fn draw_line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        let (a, b) = (self.rel_pt(a), self.rel_pt(b));
        if self.hooked() {
            let mut h = Hash64::new(8);
            h.f32(a.x)
                .f32(a.y)
                .f32(b.x)
                .f32(b.y)
                .f32(width)
                .color(color);
            let x0 = a.x.min(b.x);
            let y0 = a.y.min(b.y);
            let bounds = Rect::new(x0, y0, (a.x - b.x).abs(), (a.y - b.y).abs());
            self.track(bounds.inflate(width + 1.0), h);
            return;
        }
        self.draw_line_local(a, b, width, color);
    }

    pub(crate) fn draw_line_local(&mut self, a: Point, b: Point, width: f32, color: Color) {
        if color.a == 0 || width <= 0.0 {
            return;
        }
        let pad = width * 0.5 + 1.5;
        let bounds = Rect::new(
            a.x.min(b.x) - pad,
            a.y.min(b.y) - pad,
            (a.x - b.x).abs() + pad * 2.0,
            (a.y - b.y).abs() + pad * 2.0,
        );
        let Some(visible) = bounds.intersection(&self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let ax = a.x * scale;
        let ay = a.y * scale;
        let bx = b.x * scale;
        let by = b.y * scale;
        let half_w = (width * scale * 0.5).max(0.5);
        // A pixel further from the endless line than this gets no color, whatever the segment does. In
        // a row that leaves a band, as wide as the line is flat, with a pixel more for rounding.
        let (along, down) = (bx - ax, by - ay);
        let band = (half_w + 0.5) * length(along, down) / down.abs() + 1.0;

        for py in y0..y1 {
            let y = py as f32 + 0.5;
            let middle = ax + (y - ay) * along / down;
            let (x0, x1) = row_part(x0, x1, middle, band);
            for px in x0..x1 {
                let x = px as f32 + 0.5;
                let dist = sd_segment(x, y, ax, ay, bx, by) - half_w;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, center: Point, radius: f32, color: Color) {
        let center = self.rel_pt(center);
        if self.hooked() {
            let mut h = Hash64::new(9);
            h.f32(center.x).f32(center.y).f32(radius).color(color);
            let r = radius.abs() + 1.0;
            self.track(Rect::new(center.x - r, center.y - r, 2.0 * r, 2.0 * r), h);
            return;
        }
        self.fill_circle_local(center, radius, color);
    }

    fn fill_circle_local(&mut self, center: Point, radius: f32, color: Color) {
        if color.a == 0 || radius <= 0.0 {
            return;
        }
        let bounds = Rect::new(
            center.x - radius - 1.0,
            center.y - radius - 1.0,
            (radius + 1.0) * 2.0,
            (radius + 1.0) * 2.0,
        );
        let Some(visible) = bounds.intersection(&self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let x0 = (visible.x * scale).floor().max(0.0) as u32;
        let y0 = (visible.y * scale).floor().max(0.0) as u32;
        let x1 = (visible.right() * scale)
            .ceil()
            .min(self.pixmap.width as f32) as u32;
        let y1 = (visible.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as u32;

        let cx = center.x * scale;
        let cy = center.y * scale;
        let r = radius * scale;

        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            // The corners around the circle get no color.
            let edge = r + 0.5;
            let half = (edge * edge - dy * dy).max(0.0).sqrt() + 1.0;
            let (x0, x1) = row_part(x0, x1, cx, half);
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let dist = length(dx, dy) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    /// Fills the area between straight edges that join `points`, each moved by `offset`, and the
    /// last one to the first.
    pub(crate) fn fill_polygon_at(&mut self, points: &[Point], offset: Point, color: Color) {
        let bounds = crate::scene::primitive::corners_bounds(points);
        if color.a == 0 || bounds.is_empty() {
            return;
        }
        let shift = self.rel_pt(offset);
        let bounds = Rect::new(
            bounds.x + shift.x,
            bounds.y + shift.y,
            bounds.width,
            bounds.height,
        );
        if self.hooked() {
            let mut h = Hash64::new(15);
            for p in points {
                h.f32(p.x + shift.x).f32(p.y + shift.y);
            }
            h.color(color);
            self.track(bounds.inflate(1.0), h);
            return;
        }
        let Some(visible) = bounds.intersection(&self.local_clip()) else {
            return;
        };
        let scale = self.pixmap.scale_factor;
        let end = |v: f32, max: u32| (v * scale).ceil().min(max as f32) as u32;
        let (x0, y0) = (
            (visible.x * scale).floor().max(0.0) as u32,
            (visible.y * scale).floor().max(0.0) as u32,
        );
        let (x1, y1) = (
            end(visible.right(), self.pixmap.width),
            end(visible.bottom(), self.pixmap.height),
        );
        let corners: Vec<Point> = points
            .iter()
            .map(|p| Point::new((p.x + shift.x) * scale, (p.y + shift.y) * scale))
            .collect();
        crate::graphics::polygon_runs(&corners, (x1, y1), |y, from, to, coverage| {
            let from = from.max(x0);
            if y < y0 || from >= to {
                return;
            }
            if coverage >= 1.0 {
                self.fill_span(y, from, to, color);
            } else {
                for x in from..to {
                    self.blend_pixel(x, y, color, coverage);
                }
            }
        });
    }

    /// Paints glyphs whose places count from `origin`.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn paint_glyphs(
        &mut self,
        glyphs: &[font::RasterPlacement],
        origin: Point,
        color: Color,
    ) {
        let origin = self.rel_pt(origin);
        self.place_glyphs(glyphs, origin, color);
    }

    fn place_glyphs(&mut self, glyphs: &[font::RasterPlacement], origin: Point, color: Color) {
        let scale = self.pixmap.scale_factor;
        let clip = self.local_clip();
        let clip_x0 = (clip.x * scale).floor().max(0.0) as i32;
        let clip_y0 = (clip.y * scale).floor().max(0.0) as i32;
        let clip_x1 = (clip.right() * scale).ceil().min(self.pixmap.width as f32) as i32;
        let clip_y1 = (clip.bottom() * scale)
            .ceil()
            .min(self.pixmap.height as f32) as i32;
        if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
            return;
        }

        let base_x = origin.x * scale;
        let base_y = origin.y * scale;
        for sg in glyphs {
            let g = &sg.raster;
            if g.width == 0 || g.height == 0 {
                continue;
            }
            let gx0 = (base_x + sg.x_px).round() as i32 + g.offset_x;
            let gy0 = (base_y + sg.baseline_y_px).round() as i32 + g.offset_y;
            let gx1 = gx0 + g.width as i32;
            let gy1 = gy0 + g.height as i32;

            let vx0 = gx0.max(clip_x0);
            let vy0 = gy0.max(clip_y0);
            let vx1 = gx1.min(clip_x1);
            let vy1 = gy1.min(clip_y1);
            if vx0 >= vx1 || vy0 >= vy1 {
                continue;
            }

            for py in vy0..vy1 {
                let sy = (py - gy0) as usize;
                let src_row = sy * (g.width as usize);
                for px in vx0..vx1 {
                    let sx = (px - gx0) as usize;
                    let cov_u8 = g.coverage[src_row + sx];
                    if cov_u8 > 0 {
                        self.blend_pixel(px as u32, py as u32, color, f32::from(cov_u8) / 255.0);
                    }
                }
            }
        }
    }

    /// Renders a single line of anti-aliased text starting at top-left `origin`.
    pub fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        if color.a == 0 || text.is_empty() || font_size <= 0.0 {
            return;
        }
        // Reject a line that cannot reach the clip before shaping it. No glyph strays two
        // ems from its line box, and none starts two ems left of the origin.
        {
            let at = self.rel_pt(origin);
            let clip = self.local_clip();
            let reach = font_size * 2.0 + 4.0;
            if clip.is_empty()
                || at.x - reach >= clip.right()
                || at.y - reach >= clip.bottom()
                || at.y + font::line_height(font_size) + reach <= clip.y
            {
                return;
            }
        }
        if self.hooked() {
            let at = self.rel_pt(origin);
            let size = font::measure_text(text, font_size, weight);
            let mut h = Hash64::new(10);
            h.str(text)
                .f32(at.x)
                .f32(at.y)
                .f32(font_size)
                .u64(weight as u64)
                .color(color)
                .u64(font::tracking_key());
            let bounds = Rect::new(
                at.x - 2.0,
                at.y - 2.0,
                size.width + font_size * 0.5 + 4.0,
                size.height.max(font_size * 1.5) + 4.0,
            );
            self.track(bounds, h);
            return;
        }
        let scale = self.pixmap.scale_factor;

        // The mixed-font path re-enters the public drawing methods (user coordinates).
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if font::draw_fallback_line(self, text, origin, font_size, weight, color, scale) {
            return;
        }
        let origin = self.rel_pt(origin);
        let clip = self.local_clip();

        // Primary path: cached analytical TrueType glyph bitmaps. No glyph reaches two ems
        // beyond its advance, so others are not rasterized.
        let margin = font_size * scale * 2.0;
        let visible =
            (clip.x - origin.x) * scale - margin..(clip.right() - origin.x) * scale + margin;
        if let Some(glyphs) = font::shape_truetype_span(text, font_size, scale, weight, visible) {
            self.place_glyphs(&glyphs, origin, color);
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(glyphs) = font::browser::line(text, font_size, scale, weight) {
            self.place_glyphs(&glyphs, origin, color);
            return;
        }

        // Minimal fallback when running without any system TTF files.
        let u = font::unit_scale(font_size);
        let lh = font::line_height(font_size);
        let y_top = origin.y + ((lh - 12.5 * u) * 0.5).max(0.0);
        let stroke_r = (font_size * weight.stroke_factor() * scale).max(0.55);

        let mut pen_x = origin.x;
        for ch in text.chars() {
            let glyph = font::fallback_glyph(ch);
            let adv = glyph.advance * u;
            let glyph_rect = Rect::new(pen_x - 1.5, y_top - 1.5, adv + 3.0, 14.5 * u + 3.0);
            if !glyph.segments.is_empty() {
                if let Some(visible) = glyph_rect.intersection(&clip) {
                    let x0 = (visible.x * scale).floor().max(0.0) as u32;
                    let y0 = (visible.y * scale).floor().max(0.0) as u32;
                    let x1 = (visible.right() * scale)
                        .ceil()
                        .min(self.pixmap.width as f32) as u32;
                    let y1 = (visible.bottom() * scale)
                        .ceil()
                        .min(self.pixmap.height as f32) as u32;

                    let ox = pen_x * scale;
                    let oy = y_top * scale;
                    let us = u * scale;

                    for py in y0..y1 {
                        let y = py as f32 + 0.5;
                        for px in x0..x1 {
                            let x = px as f32 + 0.5;
                            let mut min_d = f32::MAX;
                            for &(sx0, sy0, sx1, sy1) in glyph.segments {
                                let d = sd_segment(
                                    x,
                                    y,
                                    ox + sx0 * us,
                                    oy + sy0 * us,
                                    ox + sx1 * us,
                                    oy + sy1 * us,
                                );
                                if d < min_d {
                                    min_d = d;
                                }
                            }
                            let cov = (0.5 - (min_d - stroke_r)).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                self.blend_pixel(px, py, color, cov);
                            }
                        }
                    }
                }
            }
            pen_x += adv;
        }
    }

    #[inline]
    fn fill_span(&mut self, y: u32, x0: u32, x1: u32, color: Color) {
        if color.a == 255 {
            let row = (y as usize) * (self.pixmap.width as usize);
            let start = (row + x0 as usize) * 4;
            let end = (row + x1 as usize) * 4;
            fill_pixels(
                &mut self.pixmap.data[start..end],
                [color.r, color.g, color.b, 255],
            );
        } else if color.a > 0 {
            let row = (y as usize) * (self.pixmap.width as usize);
            let (start, end) = ((row + x0 as usize) * 4, (row + x1 as usize) * 4);
            let a = u32::from(color.a);
            let inv = 255 - a;
            // Premultiply the source once; opaque backdrops (the common case) then need only
            // an add and a division-free rounding per channel.
            let src = [
                u32::from(color.r) * a + 128,
                u32::from(color.g) * a + 128,
                u32::from(color.b) * a + 128,
            ];
            // Over empty pixels the source is the result; over translucent ones a flat area of
            // equal pixels (a panel over a panel) repeats the previous answer.
            let empty = [color.r, color.g, color.b, color.a];
            let src_rb = src[0] | (src[2] << 16);
            let src_g = src[1];
            let mut last: Option<([u8; 4], [u8; 4])> = None;
            let mut blocks = self.pixmap.data[start..end].chunks_exact_mut(BLOCK * 4);
            for block in blocks.by_ref() {
                Self::blend_block(block, color, &empty, &mut last, inv, src_rb, src_g);
            }
            Self::blend_block(
                blocks.into_remainder(),
                color,
                &empty,
                &mut last,
                inv,
                src_rb,
                src_g,
            );
        }
    }

    /// Source-over of `color` onto a run of pixels. Opaque pixels (the common case: a panel over
    /// the window) take the packed arithmetic of `over_opaque`, which the compiler turns into
    /// vector code; any other mix goes pixel by pixel.
    fn blend_block(
        block: &mut [u8],
        color: Color,
        empty: &[u8; 4],
        last: &mut Option<([u8; 4], [u8; 4])>,
        inv: u32,
        src_rb: u32,
        src_g: u32,
    ) {
        if block.chunks_exact(4).fold(255u8, |acc, p| acc & p[3]) == 255 {
            for chunk in block.chunks_exact_mut(4) {
                let Ok(px) = <[u8; 4]>::try_from(&*chunk) else {
                    continue;
                };
                let out = over_opaque(u32::from_le_bytes(px), inv, src_rb, src_g);
                chunk.copy_from_slice(&out.to_le_bytes());
            }
        } else if let Some(flat) = Self::flat_pixel(block) {
            // A flat area (a panel over a panel, or over nothing) is one blend, stored `n` times.
            let from = flat;
            let to = match last.filter(|(f, _)| *f == from) {
                Some((_, to)) => to,
                None if from[3] == 0 => *empty,
                None => {
                    let out = color.blend_over(Color::rgba(from[0], from[1], from[2], from[3]));
                    [out.r, out.g, out.b, out.a]
                }
            };
            *last = Some((from, to));
            for chunk in block.chunks_exact_mut(4) {
                chunk.copy_from_slice(&to);
            }
        } else {
            Self::blend_run(block, color, empty, last);
        }
    }

    /// The pixel every pixel of `block` equals, when there is one.
    fn flat_pixel(block: &[u8]) -> Option<[u8; 4]> {
        let first = <[u8; 4]>::try_from(block.get(..4)?).ok()?;
        block
            .chunks_exact(4)
            .fold(0u8, |diff, p| {
                diff | (p[0] ^ first[0]) | (p[1] ^ first[1]) | (p[2] ^ first[2]) | (p[3] ^ first[3])
            })
            .eq(&0)
            .then_some(first)
    }

    /// Source-over of `color` onto `run` (4 bytes per pixel) of any mix of pixels.
    fn blend_run(
        run: &mut [u8],
        color: Color,
        empty: &[u8; 4],
        last: &mut Option<([u8; 4], [u8; 4])>,
    ) {
        let a = u32::from(color.a);
        let inv = 255 - a;
        let src = [
            u32::from(color.r) * a + 128,
            u32::from(color.g) * a + 128,
            u32::from(color.b) * a + 128,
        ];
        for chunk in run.chunks_exact_mut(4) {
            if chunk[3] == 255 {
                for c in 0..3 {
                    let t = src[c] + u32::from(chunk[c]) * inv;
                    chunk[c] = ((t + (t >> 8)) >> 8) as u8;
                }
            } else if chunk[3] == 0 {
                chunk.copy_from_slice(empty);
            } else if let Some((_, to)) = last.filter(|(from, _)| from[..] == chunk[..]) {
                chunk.copy_from_slice(&to);
            } else {
                let from = [chunk[0], chunk[1], chunk[2], chunk[3]];
                let out = color.blend_over(Color::rgba(from[0], from[1], from[2], from[3]));
                let to = [out.r, out.g, out.b, out.a];
                chunk.copy_from_slice(&to);
                *last = Some((from, to));
            }
        }
    }

    #[inline]
    fn blend_pixel(&mut self, x: u32, y: u32, color: Color, coverage: f32) {
        let i = ((y as usize) * (self.pixmap.width as usize) + (x as usize)) * 4;
        blend_rgba(&mut self.pixmap.data[i..i + 4], color, coverage);
    }
}

/// Pixels per block of [`Canvas::fill_span`] that are tested for opacity together.
const BLOCK: usize = 32;

/// Source-over onto one opaque pixel packed as little-endian RGBA, exactly as
/// [`Color::blend_over`] does (`round(n / 255)` per channel, no divisions). `src_rb` and `src_g`
/// are the source channels times its alpha plus 128 (red and blue share one word, a lane
/// each), `inv` is `255 - alpha`. Every lane stays under 65536, so the lanes never carry.
#[inline(always)]
fn over_opaque(px: u32, inv: u32, src_rb: u32, src_g: u32) -> u32 {
    const LANES: u32 = 0x00ff_00ff;
    let rb = (px & LANES) * inv + src_rb;
    let rb = ((rb + ((rb >> 8) & LANES)) >> 8) & LANES;
    let g = ((px >> 8) & 0xff) * inv + src_g;
    let g = ((g + (g >> 8)) >> 8) & 0xff;
    rb | (g << 8) | 0xff00_0000
}

/// Source-over blends `color` (scaled by `coverage`) onto one non-premultiplied RGBA pixel.
#[inline(always)]
pub(crate) fn blend_rgba(px: &mut [u8], color: Color, coverage: f32) {
    let src_a = (f32::from(color.a) / 255.0) * coverage;
    if src_a <= 0.0 {
        return;
    }
    if src_a >= 0.999 {
        px[0] = color.r;
        px[1] = color.g;
        px[2] = color.b;
        px[3] = 255;
        return;
    }
    let a = (src_a * 255.0).round().clamp(0.0, 255.0) as u8;
    if px[3] == 255 && a != 0 {
        // Over an opaque pixel (the window): the exact integer source-over of
        // `Color::blend_over`, inline.
        let (a, inv) = (u32::from(a), 255 - u32::from(a));
        for (d, s) in px[..3].iter_mut().zip([color.r, color.g, color.b]) {
            let t = u32::from(s) * a + u32::from(*d) * inv + 128;
            *d = ((t + (t >> 8)) >> 8) as u8;
        }
        return;
    }
    let out = Color::rgba(color.r, color.g, color.b, a)
        .blend_over(Color::rgba(px[0], px[1], px[2], px[3]));
    px.copy_from_slice(&[out.r, out.g, out.b, out.a]);
}

/// Images covering at least this many device pixels are blitted on several threads.
const PARALLEL_BLIT_PIXELS: usize = 256 * 1024;

/// Worker threads for large blits: the machine's parallelism, at most 8.
pub(crate) fn blit_threads() -> usize {
    static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    })
}

/// An opaque source image mapped onto the pixmap, drawn by integer bilinear sampling.
struct OpaqueBlit<'a> {
    rgba: &'a [u8],
    src_w: u32,
    src_h: u32,
    /// Per destination column from `x_base`: byte offsets of the two taps and the 10-bit weight.
    columns: &'a [(usize, usize, u32)],
    x_base: u32,
    dst_y0: f32,
    dst_h: f32,
    op8: u32,
    opacity: f32,
}

impl OpaqueBlit<'_> {
    /// Draws each row's span into `region` (whole pixmap rows starting at row `first`).
    fn rows(&self, region: &mut [u8], width: usize, first: u32, span: &dyn Fn(u32) -> (u32, u32)) {
        let stride = self.src_w as usize * 4;
        for (n, row) in region.chunks_exact_mut(width * 4).enumerate() {
            let py = first + n as u32;
            let (f0, f1) = span(py);
            if f0 >= f1 {
                continue;
            }
            let v = (((py as f32 + 0.5) - self.dst_y0) / self.dst_h).clamp(0.0, 1.0);
            let sy = (v * (self.src_h as f32) - 0.5).clamp(0.0, (self.src_h - 1) as f32);
            let y0 = sy.floor();
            let r0 = &self.rgba[y0 as usize * stride..][..stride];
            let r1 = &self.rgba[(y0 as u32 + 1).min(self.src_h - 1) as usize * stride..][..stride];
            let ty = ((sy - y0) * 1024.0).round() as u32;
            for x in f0..f1 {
                let (c0, c1, tx) = self.columns[(x - self.x_base) as usize];
                let mut out = [0u8; 3];
                for (ch, o) in out.iter_mut().enumerate() {
                    let top = u32::from(r0[c0 + ch]) * (1024 - tx) + u32::from(r0[c1 + ch]) * tx;
                    let bot = u32::from(r1[c0 + ch]) * (1024 - tx) + u32::from(r1[c1 + ch]) * tx;
                    *o = ((top * (1024 - ty) + bot * ty + (1 << 19)) >> 20) as u8;
                }
                let dst = &mut row[x as usize * 4..x as usize * 4 + 4];
                if self.op8 >= 255 {
                    dst[..3].copy_from_slice(&out);
                    dst[3] = 255;
                } else if dst[3] == 255 {
                    let inv = 255 - self.op8;
                    for (d, s) in dst[..3].iter_mut().zip(out) {
                        let t = u32::from(s) * self.op8 + u32::from(*d) * inv + 128;
                        *d = ((t + (t >> 8)) >> 8) as u8;
                    }
                } else {
                    blend_rgba(dst, Color::rgba(out[0], out[1], out[2], 255), self.opacity);
                }
            }
        }
    }
}

/// Drawing surface in logical pixel coordinates with two interchangeable targets.
///
/// * **Pixmap target** ([`Pixmap::canvas`], [`Canvas::new`]) rasterizes immediately on the CPU
///   with analytical SDF anti-aliasing.
/// * **Recording target** ([`Canvas::record`]) appends the equivalent scene
///   [`Primitive`](crate::scene::Primitive)s (`Quad`, `Shadow`, `TextRun`, `Line`, `Circle`,
///   `Image`) to a [`SceneBuilder`] and clip push/pop to scene clips. Replaying that scene
///   with [`CpuRenderer`](crate::renderer::CpuRenderer) reproduces the pixmap output, while GPU
///   backends can consume the primitives directly.
///
/// Widgets use the same API for both; nothing is silently rasterized while recording.
/// The only intentional exception is composite layers a widget builds itself on an offscreen
/// pixmap (for example a cross-fade layer) — those reach the scene as one `Image` primitive.
pub struct Canvas<'a> {
    target: Target<'a>,
}

enum Target<'a> {
    Pixmap(Raster<'a>),
    Record(Recorder<'a>),
}

/// Where a recording first asked for pixels, which it does not have.
struct PixelFlag {
    at: std::cell::Cell<Option<&'static std::panic::Location<'static>>>,
    /// The renderer blurs a backdrop itself.
    blurs: bool,
}

struct Recorder<'a> {
    scene: &'a mut SceneBuilder,
    // Native hosts can replay the widget on a pixel canvas when the scene
    // vocabulary cannot express a drawing operation.
    needs_pixels: Option<&'a PixelFlag>,
    clip_stack: Vec<Rect>,
    /// Physical pixels per logical one where the recording is shown.
    scale: f32,
}

/// Frames a window that needed pixels paints directly before it is recorded again.
#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
const REPROBE_FRAMES: u8 = 60;

/// Which root widgets could not be recorded, and the frames left before trying them again.
#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
#[derive(Default)]
struct PixelMemory(std::collections::HashMap<(crate::WidgetId, usize), u8>);

#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
impl PixelMemory {
    /// Whether this frame should skip recording.
    fn skip(&mut self, key: (crate::WidgetId, usize)) -> bool {
        match self.0.get_mut(&key) {
            Some(left) if *left > 0 => {
                *left -= 1;
                true
            }
            _ => false,
        }
    }

    fn note(&mut self, key: (crate::WidgetId, usize), needed_pixels: bool) {
        if !needed_pixels {
            self.0.remove(&key);
            return;
        }
        if self.0.len() >= 64 {
            self.0.clear();
        }
        self.0.insert(key, REPROBE_FRAMES);
    }
}

/// Records `paint` as a native frame, or says which drawing call needs pixels. `blurs` is whether
/// the renderer blurs backdrops.
pub(crate) fn record_layers(
    (width, height, scale): (f32, f32, f32),
    background: Color,
    blurs: bool,
    paint: impl FnOnce(&mut Canvas<'_>),
) -> Result<crate::scene::Scene, &'static std::panic::Location<'static>> {
    let mut builder = SceneBuilder::with_background(background);
    let needs_pixels = PixelFlag {
        at: std::cell::Cell::new(None),
        blurs,
    };
    let mut canvas = Canvas::record_scaled(&mut builder, width, height, scale);
    if let Target::Record(r) = &mut canvas.target {
        r.needs_pixels = Some(&needs_pixels);
    }
    paint(&mut canvas);
    needs_pixels
        .at
        .get()
        .map_or_else(|| Ok(builder.finish()), Err)
}

/// Record ordinary native frames once. Backdrops, pixel effects and styled
/// runs use the immediate painter, which preserves those operations at device scale.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) fn record_native(
    widget: &dyn crate::Widget,
    ctx: &crate::UiContext<'_>,
    size: crate::Size,
    background: Color,
) -> Option<crate::scene::Scene> {
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *DISABLED.get_or_init(|| std::env::var("RUSTY_GUI_DAMAGE").is_ok_and(|v| v == "0")) {
        return None;
    }
    thread_local! {
        static MEMORY: std::cell::RefCell<PixelMemory> = Default::default();
    }
    let key = (
        widget.id(),
        std::ptr::from_ref(widget).cast::<u8>() as usize,
    );
    if MEMORY.with_borrow_mut(|memory| memory.skip(key)) {
        return None;
    }
    let scene = record_layers(
        (size.width, size.height, ctx.scale_factor),
        background,
        cfg!(target_os = "macos"),
        |c| widget.paint(c, ctx),
    );
    MEMORY.with_borrow_mut(|memory| memory.note(key, scene.is_err()));
    if let Err(at) = &scene {
        static STATS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *STATS.get_or_init(|| std::env::var_os("RUSTY_GUI_FRAME_STATS").is_some()) {
            eprintln!("frame-stats painted on the CPU: pixels needed at {at}");
        }
    }
    scene.ok()
}

impl<'a> Canvas<'a> {
    /// Creates a pixmap canvas using the given logical top-left coordinate.
    pub fn with_origin(pixmap: &'a mut Pixmap, origin: Point) -> Self {
        Self {
            target: Target::Pixmap(Raster::with_origin(pixmap, origin)),
        }
    }
    /// Records paint damage without touching pixels.
    pub fn tracking(pixmap: &'a mut Pixmap, tracker: &'a mut Tracker) -> Self {
        Self {
            target: Target::Pixmap(Raster::tracking(pixmap, tracker)),
        }
    }
    /// Routes backdrop commands to the host while tracking a layered frame.
    pub fn with_sink(self, sink: &'a mut dyn BackdropSink) -> Self {
        match self.target {
            Target::Pixmap(r) => Self {
                target: Target::Pixmap(r.with_sink(sink)),
            },
            Target::Record(_) => self,
        }
    }
    fn limit_replay(&mut self, region: Rect) {
        if let Target::Pixmap(r) = &mut self.target {
            r.damage_clip = Some(region);
        }
    }

    pub(crate) fn set_layered(&mut self, layered: Option<bool>) {
        if let Target::Pixmap(r) = &mut self.target {
            r.set_layered(layered)
        }
    }

    /// Replays this frame's blurs from `cache`.
    fn with_blurs(mut self, cache: &'a mut blur::BlurCache) -> Self {
        cache.rewind();
        if let Target::Pixmap(r) = &mut self.target {
            r.blurs = Some(cache);
        }
        self
    }
    #[track_caller]
    fn require_pixels(&self) -> bool {
        if let Target::Record(r) = &self.target {
            if let Some(flag) = r.needs_pixels {
                flag.at
                    .set(flag.at.get().or(Some(std::panic::Location::caller())));
                return true;
            }
        }
        false
    }

    /// Begins a separately composited backdrop when supported by the host.
    #[track_caller]
    pub fn begin_backdrop(&mut self) {
        if let Target::Pixmap(r) = &mut self.target {
            r.begin_backdrop()
        } else {
            self.require_pixels();
        }
    }
    /// Ends the backdrop section and starts the foreground.
    pub fn begin_foreground(&mut self) {
        if let Target::Pixmap(r) = &mut self.target {
            r.begin_foreground()
        }
    }
    /// Offers the scene to the host. When false, paint the CPU fallback.
    #[track_caller]
    pub fn backdrop_scene(&mut self, scene: &GpuScene, rect: Rect, time: f32) -> bool {
        self.backdrop_textured_scene(scene, rect, time, &[])
    }

    /// Like [`Self::backdrop_scene`], with up to two immutable RGBA inputs (8192 pixels
    /// per side, 64 MiB total). Each adds a `texture2d<float>` parameter after `time`
    /// to `scene_pixel`, in order, with the first row at the top. Keep the program and
    /// parameter count fixed per scene id. A false result asks for the software picture.
    #[track_caller]
    pub fn backdrop_textured_scene(
        &mut self,
        scene: &GpuScene,
        rect: Rect,
        time: f32,
        images: &[&ImageData],
    ) -> bool {
        if !gpu_scene::valid_inputs(images) {
            return false;
        }
        match &mut self.target {
            Target::Pixmap(r) => r.backdrop_textured_scene(scene, rect, time, images),
            // A native probe will be discarded and replayed against the
            // actual sink. Avoid building an expensive CPU substitute here.
            Target::Record(_) => self.require_pixels(),
        }
    }
    /// Offers the Linux or Windows host a full-window OpenGL 3.3 fragment shader.
    /// Use only trusted static source, without a version directive. The host sets
    /// `vec2 extent`, `float moment`, `bool dark`, and up to two `sampler2D` inputs
    /// (`pigment`, `strokes`). The shader writes opaque RGBA with bottom-left origin.
    /// The optional overlay and the inputs are top-down. All frosted regions share
    /// one reduced copy of this exact frame, including the overlay. Pass a strength
    /// from 0 to 100 and an empty slice for no glass. On false, paint the usual
    /// fallback in the same backdrop section.
    pub fn backdrop_gl_scene(
        &mut self,
        source: &'static str,
        rect: Rect,
        time: f32,
        dark: bool,
        textures: (&[&ImageData], Option<&ImageData>),
        frost: (u8, &[(Rect, CornerRadii)]),
    ) -> bool {
        let (inputs, overlay) = textures;
        if source.is_empty()
            || !gpu_scene::valid_inputs(inputs)
            || overlay.is_some_and(|i| !gpu_scene::valid_inputs(&[i]))
        {
            return false;
        }
        let Target::Pixmap(r) = &mut self.target else {
            return false;
        };
        if r.skip {
            return r.scene_taken;
        }
        let scale = r.scale_factor();
        let size = (r.pixmap.width, r.pixmap.height);
        if rect.x != 0.
            || rect.y != 0.
            || (rect.width * scale - size.0 as f32).abs() > 1.
            || (rect.height * scale - size.1 as f32).abs() > 1.
        {
            return false;
        }
        let scene = GlScene {
            source,
            size,
            scale,
            time,
            dark,
            inputs,
            overlay,
            strength: frost.0.min(100),
            panes: frost.1,
        };
        if let (Some(sink), Some(t)) = (r.sink.as_deref_mut(), r.tracker.as_deref_mut()) {
            if t.in_backdrop && sink.gl_scene(&scene) {
                t.backdrop_op(scene.key());
                t.scene_taken = true;
                return true;
            }
        }
        false
    }
    /// Reads a pixel, or returns None for recording canvases and out-of-bounds positions.
    #[track_caller]
    pub fn read_pixel(&self, pos: Point) -> Option<Color> {
        match &self.target {
            Target::Pixmap(r) => r.read_pixel(pos),
            Target::Record(_) => {
                self.require_pixels();
                None
            }
        }
    }
    /// Logical origin of the backing pixmap, zero for scene recording.
    pub fn origin(&self) -> Point {
        match &self.target {
            Target::Pixmap(r) => r.origin(),
            Target::Record(_) => Point::ZERO,
        }
    }
    /// Device scale of the backing pixmap. Scene recordings use logical units.
    pub fn scale_factor(&self) -> f32 {
        match &self.target {
            Target::Pixmap(r) => r.scale_factor(),
            Target::Record(r) => r.scale,
        }
    }
    /// Captures a pixel-only operation as an image for scene replay.
    #[track_caller]
    fn record_pixels(&mut self, bounds: Rect, draw: impl FnOnce(&mut Canvas<'_>)) {
        if self.require_pixels() {
            return;
        }
        let Some(region) = bounds.intersection(&self.current_clip()) else {
            return;
        };
        if let Some((pix, area)) = render_layer(region, fine::scale(self.scale_factor()), draw) {
            if let Some(image) = ImageData::new(pix.width, pix.height, pix.data) {
                self.draw_image(&image, area, area, CornerRadii::all(0.), 1.);
            }
        }
    }
    /// [`Self::draw_text`] using the text system's `role` family and `style` slant.
    pub fn draw_text_styled(
        &mut self,
        text: &str,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
        (role, style): (font::FontRole, font::FontStyle),
    ) {
        font::with_text_style(role, style, || {
            self.draw_text(text, origin, font_size, weight, color);
        });
    }

    /// Starts capturing the primitives recorded from here on. `None` on a pixmap canvas, which
    /// rasterizes immediately and has nothing to capture.
    #[must_use]
    pub fn begin_group(&self) -> Option<GroupMark> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => Some(r.scene.begin_group()),
        }
    }

    /// Finishes the capture started by [`Canvas::begin_group`]. `None` when the group cannot
    /// be replayed later (see [`SceneBuilder::end_group`]).
    #[must_use]
    pub fn end_group(&self, mark: GroupMark) -> Option<SceneFragment> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => r.scene.end_group(mark),
        }
    }

    /// Replays a captured fragment. Returns `false` (nothing drawn) on a pixmap canvas or when
    /// the fragment's capture context (clip, translation, layer) no longer matches.
    pub fn insert_fragment(&mut self, fragment: &SceneFragment) -> bool {
        match &mut self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.insert_fragment(fragment),
        }
    }

    /// Replays a captured fragment moved by `delta`; see
    /// [`SceneBuilder::insert_fragment_translated`]. `false` on a pixmap canvas or when the
    /// fragment cannot be moved exactly.
    pub fn insert_fragment_translated(&mut self, fragment: &SceneFragment, delta: Point) -> bool {
        match &mut self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.insert_fragment_translated(fragment, delta),
        }
    }

    /// Whether `fragment` could be replayed now (recording canvas, same capture context).
    #[must_use]
    pub fn fragment_fits(&self, fragment: &SceneFragment) -> bool {
        match &self.target {
            Target::Pixmap(_) => false,
            Target::Record(r) => r.scene.fragment_fits(fragment),
        }
    }

    /// Commands recorded so far (`None` on a pixmap canvas).
    #[must_use]
    pub fn recorded_commands(&self) -> Option<usize> {
        match &self.target {
            Target::Pixmap(_) => None,
            Target::Record(r) => Some(r.scene.command_count()),
        }
    }

    /// Creates a new canvas bound to `pixmap`.
    pub fn new(pixmap: &'a mut Pixmap) -> Self {
        Self {
            target: Target::Pixmap(Raster::new(pixmap)),
        }
    }

    /// Creates a canvas that records primitives into `scene` instead of rasterizing.
    ///
    /// `width` and `height` are the logical surface size and form the initial clip.
    pub fn record(scene: &'a mut SceneBuilder, width: f32, height: f32) -> Self {
        Self::record_scaled(scene, width, height, 1.0)
    }

    /// [`Self::record`] for a surface with `scale` physical pixels per logical one.
    /// [`Self::scale_factor`] reports it, so what a widget draws or caches per device pixel is as
    /// fine as on a pixmap canvas.
    pub fn record_scaled(scene: &'a mut SceneBuilder, width: f32, height: f32, scale: f32) -> Self {
        Self {
            target: Target::Record(Recorder {
                scene,
                needs_pixels: None,
                clip_stack: vec![Rect::new(0.0, 0.0, width, height)],
                scale,
            }),
        }
    }

    /// Returns `true` when this canvas records scene primitives rather than pixels.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        matches!(self.target, Target::Record(_))
    }

    /// Returns the active clip rectangle in logical pixels.
    #[must_use]
    pub fn current_clip(&self) -> Rect {
        match &self.target {
            Target::Pixmap(r) => r.current_clip(),
            Target::Record(r) => r.clip_stack.last().copied().unwrap_or(Rect::ZERO),
        }
    }

    /// Pushes a new clip rectangle intersected with the current clip region.
    pub fn push_clip(&mut self, rect: Rect) {
        match &mut self.target {
            Target::Pixmap(r) => r.push_clip(rect),
            Target::Record(r) => {
                let current = r.clip_stack.last().copied().unwrap_or(Rect::ZERO);
                r.clip_stack
                    .push(current.intersection(&rect).unwrap_or(Rect::ZERO));
                r.scene.push_clip(rect);
            }
        }
    }

    /// Restores the previous clip rectangle.
    pub fn pop_clip(&mut self) {
        match &mut self.target {
            Target::Pixmap(r) => r.pop_clip(),
            Target::Record(r) => {
                if r.clip_stack.len() > 1 {
                    r.clip_stack.pop();
                    r.scene.pop_clip();
                }
            }
        }
    }

    /// Clears the entire surface to `color`. While recording this discards previously
    /// recorded commands and sets the scene background.
    pub fn clear(&mut self, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.clear(color),
            Target::Record(r) => r.scene.reset(color),
        }
    }

    /// Overwrites the active clip with `color` (pixmap target only; recording scenes carry
    /// their overwrite semantics in the scene background, so this is a no-op there).
    pub(crate) fn clear_clip(&mut self, color: Color) {
        if let Target::Pixmap(r) = &mut self.target {
            r.clear_clip(color);
        }
    }

    pub(crate) fn draw_custom_shadow(&mut self, shadow: &Shadow, offset: Point) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_custom_shadow(shadow, offset),
            Target::Record(r) => {
                let mut shifted = *shadow;
                shifted.bounds.x += offset.x;
                shifted.bounds.y += offset.y;
                r.scene.shadow(shifted);
            }
        }
    }

    /// Samples an RGBA image bilinearly over `mapping`, cropped to the rounded
    /// destination `rect`. The mapping may be larger for center-cropped content.
    ///
    /// While recording, the pixels are copied into a shared buffer; prefer
    /// [`Canvas::draw_shared_image`] when the caller already holds an `Arc<ImageData>`.
    pub fn draw_image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_image(data, mapping, rect, radii, opacity),
            Target::Record(r) if r.needs_pixels.is_some_and(|flag| flag.at.get().is_some()) => {}
            Target::Record(_) => {
                self.draw_shared_image(&Arc::new(data.clone()), mapping, rect, radii, opacity);
            }
        }
    }

    /// Like [`Canvas::draw_image`] for shared pixel data; recording keeps the `Arc` so GPU
    /// backends upload each texture once.
    pub fn draw_shared_image(
        &mut self,
        data: &Arc<ImageData>,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_image(data, mapping, rect, radii, opacity),
            Target::Record(r) => {
                if data.is_empty() || mapping.is_empty() || !opacity.is_finite() || opacity <= 0. {
                    return;
                }
                let Some(visible) = mapping.intersection(&rect) else {
                    return;
                };
                let mut prim = ImagePrim::new(visible, radii, opacity, Arc::clone(data));
                if visible != mapping {
                    prim = prim.with_mapping(mapping);
                }
                r.scene.image(prim);
            }
        }
    }

    /// Fills an axis-aligned rectangle with `color`.
    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.fill_rounded_rect(rect, CornerRadii::ZERO, color);
    }

    /// Fills an anti-aliased rounded rectangle using an analytical signed distance field.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.fill_rounded_rect(rect, radii, color),
            Target::Record(r) => {
                if color.a != 0 && !rect.is_empty() {
                    r.scene.quad(Quad::filled(rect, radii, color));
                }
            }
        }
    }

    /// Strokes an inner-aligned anti-aliased rounded rectangle border.
    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        stroke_width: f32,
        color: Color,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.stroke_rounded_rect(rect, radii, stroke_width, color),
            Target::Record(r) => {
                if color.a != 0 && stroke_width > 0.0 && !rect.is_empty() {
                    r.scene
                        .quad(Quad::stroked(rect, radii, color, stroke_width));
                }
            }
        }
    }

    /// Tells screen readers that the control at `rect` has the keyboard. [`Self::draw_focus_ring`]
    /// does it already. Call this where a control shows its focus in another way, such as a filled
    /// row, a thicker border or a line below.
    pub fn mark_focus(&mut self, rect: Rect) {
        crate::input::ring::note(rect);
    }

    /// Draws a standard accessible focus ring outside `rect` (`offset` gap, `width` stroke). Around
    /// a control at the edge of the window or of a bar it moves inwards, so that no side is cut off.
    pub fn draw_focus_ring(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        offset: f32,
        color: Color,
    ) {
        self.mark_focus(rect);
        let expansion = offset + width;
        let mut outer = rect.inflate(expansion);
        let clip = self.current_clip();
        if let Some(seen) = outer.intersection(&clip) {
            // What is scrolled half away keeps its open side.
            if seen.inflate(0.01).intersection(&rect) == Some(rect) {
                outer = seen;
            }
        }
        let outer_radii = CornerRadii {
            top_left: radii.top_left + expansion,
            top_right: radii.top_right + expansion,
            bottom_right: radii.bottom_right + expansion,
            bottom_left: radii.bottom_left + expansion,
        };
        self.stroke_rounded_rect(outer, outer_radii, width, color);
    }

    /// Draws a subtle layered elevation shadow behind `rect` (`level` in `1..=4`).
    pub fn draw_elevation_shadow(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        level: u8,
        mode: ThemeMode,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_elevation_shadow(rect, radii, level, mode),
            Target::Record(r) => {
                if level != 0 && !rect.is_empty() {
                    r.scene.elevation_shadow(rect, radii, level, mode);
                }
            }
        }
    }

    /// Draws an anti-aliased line segment between `a` and `b`.
    pub fn draw_line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_line(a, b, width, color),
            Target::Record(r) => {
                if color.a != 0 && width > 0.0 {
                    r.scene.line(LinePrim::new(a, b, width, color));
                }
            }
        }
    }

    /// Draws an anti-aliased filled circle.
    pub fn fill_circle(&mut self, center: Point, radius: f32, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.fill_circle(center, radius, color),
            Target::Record(r) => {
                if color.a != 0 && radius > 0.0 {
                    r.scene.circle(CirclePrim::new(center, radius, color));
                }
            }
        }
    }

    /// Fills an anti-aliased area between straight edges.
    ///
    /// The last corner is joined to the first. Edges may cross: whatever the outline winds around
    /// is inside, and a part it winds around twice is filled once. Fewer than three corners, or
    /// one that is not a finite number, draw nothing.
    pub fn fill_polygon(&mut self, points: &[Point], color: Color) {
        self.fill_polygon_at(points, Point::ZERO, color);
    }

    pub(crate) fn fill_polygon_at(&mut self, points: &[Point], offset: Point, color: Color) {
        match &mut self.target {
            Target::Pixmap(r) => r.fill_polygon_at(points, offset, color),
            Target::Record(r) => {
                let moved = points
                    .iter()
                    .map(|p| Point::new(p.x + offset.x, p.y + offset.y));
                let area = PolygonPrim::new(moved.collect::<Vec<_>>(), color);
                if !area.visual_bounds().is_empty() {
                    r.scene.polygon(area);
                }
            }
        }
    }

    /// Renders a single line of anti-aliased text starting at top-left `origin`.
    pub fn draw_text(
        &mut self,
        text: &str,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        match &mut self.target {
            Target::Pixmap(r) => r.draw_text(text, origin, font_size, weight, color),
            Target::Record(r) => {
                if color.a != 0 && !text.is_empty() && font_size > 0.0 {
                    r.scene
                        .text(TextRun::new(text, origin, font_size, weight, color).styled());
                }
            }
        }
    }
}

/// What `f32::hypot` gives, without a call into the system for every pixel. Squares of `f32` lose
/// nothing in an `f64` and cannot overflow there.
#[inline]
fn length(x: f32, y: f32) -> f32 {
    let (x, y) = (f64::from(x), f64::from(y));
    (x * x + y * y).sqrt() as f32
}

/// The pixels of a row from `x0` to `x1` that begin less than `half` and a pixel beside `middle`. All
/// of them where that is no number, as for a level line.
#[inline]
fn row_part(x0: u32, x1: u32, middle: f32, half: f32) -> (u32, u32) {
    let (from, to) = (middle - half - 1.0, middle + half + 1.0);
    if !(from.is_finite() && to.is_finite()) {
        return (x0, x1);
    }
    (
        x0.max(from.max(0.0) as u32),
        x1.min(to.max(0.0).ceil() as u32),
    )
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    // Away from a corner one of the two is zero and the length is the other (exactly what
    // `length` returns for it), so only corner pixels pay for the square root.
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    let outside = if ox > 0.0 && oy > 0.0 {
        length(ox, oy)
    } else {
        ox + oy
    };
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

/// How far to both sides of the middle a row `dy` from the center of a rounded box is at least
/// `depth` inside its edge. `r` is the largest of its corner radii: a box with smaller ones only
/// reaches further. Negative where the row is nowhere that deep.
fn inner_reach(dy: f32, hx: f32, hy: f32, r: f32, depth: f32) -> f32 {
    let dy = dy.abs();
    if dy > hy - depth {
        return -1.0;
    }
    let into = dy - (hy - r);
    if r <= depth || into <= 0.0 {
        return hx - depth;
    }
    // Along the corner's circle, a little less so that rounding never takes an edge pixel.
    let inner = r - depth;
    hx - r + (inner * inner - into * into).max(0.0).sqrt() - 0.01
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    length(pax - bax * h, pay - bay * h)
}

struct PixelBounds {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

#[inline]
fn select_corner_radius(dx: f32, dy: f32, tl: f32, tr: f32, br: f32, bl: f32) -> f32 {
    match (dx >= 0.0, dy >= 0.0) {
        (false, false) => tl,
        (true, false) => tr,
        (true, true) => br,
        (false, true) => bl,
    }
}

#[inline]
fn sample_bilinear(rgba: &[u8], w: u32, h: u32, u: f32, v: f32) -> Color {
    let sx = (u * (w as f32) - 0.5).clamp(0.0, (w - 1) as f32);
    let sy = (v * (h as f32) - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = sx.floor() as u32;
    let y0 = sy.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = sx - (x0 as f32);
    let ty = sy - (y0 as f32);

    let c00 = read_texel(rgba, w, x0, y0);
    let c10 = read_texel(rgba, w, x1, y0);
    let c01 = read_texel(rgba, w, x0, y1);
    let c11 = read_texel(rgba, w, x1, y1);

    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    // Weight in premultiplied space so hidden RGB never bleeds across transparent edges.
    let a = w00 * f32::from(c00[3]);
    let b = w10 * f32::from(c10[3]);
    let c = w01 * f32::from(c01[3]);
    let d = w11 * f32::from(c11[3]);
    let alpha = a + b + c + d;
    if alpha <= 0. {
        return Color::TRANSPARENT;
    }
    let ch = |i: usize| {
        ((f32::from(c00[i]) * a
            + f32::from(c10[i]) * b
            + f32::from(c01[i]) * c
            + f32::from(c11[i]) * d)
            / alpha)
            .round() as u8
    };
    Color::rgba(ch(0), ch(1), ch(2), alpha.round() as u8)
}

#[inline]
fn read_texel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    if idx + 3 < rgba.len() {
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    } else {
        [0, 0, 0, 0]
    }
}

#[cfg(test)]
mod shaping_tests {
    use super::*;

    #[test]
    fn a_focus_ring_at_the_edge_shows_all_its_sides() {
        let ring = |control: Rect, at: Point| {
            let mut pixmap = Pixmap::new(100, 100, 1.);
            let mut canvas = pixmap.canvas();
            canvas.push_clip(Rect::new(0., 0., 100., 40.));
            canvas.draw_focus_ring(control, CornerRadii::ZERO, 2., 2., Color::WHITE);
            drop(canvas);
            pixmap.pixel(at.x as u32, at.y as u32).a > 0
        };
        let button = Rect::new(20., 0., 40., 40.);
        assert!(ring(button, Point::new(40., 0.)) && ring(button, Point::new(40., 39.)));
        // A row that is half scrolled away goes on past the edge.
        let row = Rect::new(20., 20., 40., 40.);
        assert!(ring(row, Point::new(40., 17.)) && !ring(row, Point::new(40., 39.)));
    }

    #[test]
    fn a_line_outside_the_clip_is_never_shaped() {
        let mut pixmap = Pixmap::new(100, 100, 1.);
        let mut canvas = pixmap.canvas();
        canvas.push_clip(Rect::new(0., 0., 100., 50.));
        let before = font::shaped_lines();
        for origin in [
            Point::new(0., 300.),
            Point::new(0., -300.),
            Point::new(400., 10.),
        ] {
            canvas.draw_text(
                "never shaped here",
                origin,
                14.,
                FontWeight::Regular,
                Color::WHITE,
            );
        }
        assert_eq!(font::shaped_lines(), before);
    }

    #[test]
    fn a_recording_reports_the_scale_it_is_shown_at() {
        // Widgets step by device pixel and cache icons at this scale. Reporting 1 made both
        // coarse on a Retina display, but only while the window was drawn on the GPU.
        let scales = std::cell::RefCell::new(Vec::new());
        let note = |c: &Canvas<'_>| scales.borrow_mut().push(c.scale_factor());
        let area = Rect::new(10., 10., 40., 40.);
        let scene = record_layers((100., 80., 2.), Color::WHITE, true, |c| {
            note(c);
            c.draw_with_opacity(area, 0.5, |c| note(c));
        });
        assert!(scene.is_ok());
        assert_eq!(*scales.borrow(), [2., 2.]);
    }

    #[test]
    fn a_window_that_needed_pixels_is_recorded_again_only_rarely() {
        let key = (crate::WidgetId::from_raw(1), 1);
        let mut memory = PixelMemory::default();
        assert!(!memory.skip(key));
        memory.note(key, true);
        assert!((0..REPROBE_FRAMES).all(|_| memory.skip(key)));
        assert!(!memory.skip(key));
        memory.note(key, false);
        assert!(!memory.skip(key));
    }

    #[test]
    fn a_layer_that_moves_scales_and_fades_records_without_pixels() {
        let record = |transform| {
            record_layers((100., 80., 1.), Color::WHITE, true, |c| {
                c.draw_layer(Rect::new(10., 10., 50., 40.), transform, 0.5, |c| {
                    c.fill_rect(Rect::new(10., 10., 30., 20.), Color::rgb(200, 0, 0));
                    c.fill_rect(Rect::new(20., 20., 30., 20.), Color::rgb(200, 0, 0));
                });
            })
        };
        let grown = crate::Transform2D::scale_about(0.95, Point::new(35., 30.))
            .then(crate::Transform2D::translate(0., 8.));
        let scene = record(grown).unwrap_or_default();
        assert_eq!(scene.commands.len(), 1);
        let damage = scene.commands[0].bounds;
        assert!(damage.height < 45. && damage.contains(Point::new(35., 55.)));
        // Replaying the recording in tiles gives the pixels of painting it directly.
        let mut tiled = Pixmap::new(100, 80, 2.);
        let mut whole = tiled.clone();
        crate::renderer::CpuRenderer::replay_to_canvas(&scene, &mut whole.canvas());
        for tile in 0..12_u8 {
            let at = Point::new(f32::from(tile % 4) * 25., f32::from(tile / 4) * 27.);
            let mut canvas = tiled.canvas();
            canvas.push_clip(Rect::new(at.x, at.y, 25., 27.));
            crate::renderer::CpuRenderer::replay_to_canvas(&scene, &mut canvas);
            canvas.pop_clip();
        }
        let mut direct = Pixmap::new(100, 80, 2.);
        direct.canvas().clear(Color::WHITE);
        direct
            .canvas()
            .draw_layer(Rect::new(10., 10., 50., 40.), grown, 0.5, |c| {
                c.fill_rect(Rect::new(10., 10., 30., 20.), Color::rgb(200, 0, 0));
                c.fill_rect(Rect::new(20., 20., 30., 20.), Color::rgb(200, 0, 0));
            });
        let far = |a: &Pixmap, b: &Pixmap| {
            let pairs = a.data.iter().zip(&b.data);
            pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
        };
        assert!(far(&whole, &direct) <= 1 && far(&tiled, &direct) <= 1);
        // A rotation is resampled by the painter.
        assert!(record(crate::Transform2D::rotate(0.2)).is_err());
        // An invisible layer costs nothing.
        let hidden = record_layers((100., 80., 1.), Color::WHITE, true, |c| {
            c.draw_with_opacity(Rect::new(0., 0., 9., 9.), 0., |_| unreachable!());
        });
        assert!(hidden.is_ok_and(|s| s.commands.is_empty()));
    }

    #[test]
    fn code_and_italic_text_records_without_pixels() {
        use font::{FontRole::Mono, FontStyle::Italic, FontWeight::Regular};
        let paint = |c: &mut Canvas<'_>| {
            c.draw_text("plain", Point::new(4., 4.), 14., Regular, Color::BLACK);
            let at = Point::new(4., 30.);
            c.draw_text_styled("il code", at, 14., Regular, Color::BLACK, (Mono, Italic));
        };
        let scene = record_layers((100., 60., 1.), Color::WHITE, true, paint).unwrap_or_default();
        assert_eq!(scene.commands.len(), 2);
        let mut replayed = Pixmap::new(100, 60, 2.);
        crate::renderer::CpuRenderer::replay_to_canvas(&scene, &mut replayed.canvas());
        let mut direct = Pixmap::new(100, 60, 2.);
        direct.canvas().clear(Color::WHITE);
        paint(&mut direct.canvas());
        assert!(replayed.data == direct.data);
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod memory_tests {
    use super::*;

    /// Pages of `bytes` that have memory.
    fn pages_in_memory(bytes: &[u8]) -> usize {
        #[cfg(target_os = "macos")]
        type Flag = std::ffi::c_char;
        #[cfg(target_os = "linux")]
        type Flag = std::ffi::c_uchar;
        unsafe extern "C" {
            fn mincore(at: *const std::ffi::c_void, len: usize, out: *mut Flag) -> std::ffi::c_int;
            fn getpagesize() -> std::ffi::c_int;
        }
        // SAFETY: takes nothing and only answers a constant.
        let page = unsafe { getpagesize() } as usize;
        let start = (bytes.as_ptr() as usize).next_multiple_of(page);
        let len = (bytes.as_ptr() as usize + bytes.len() - start) / page * page;
        let mut flags = vec![0 as Flag; len / page];
        // SAFETY: the pages lie inside `bytes`, and there is one flag for each of them.
        let answer = unsafe { mincore(start as *const _, len, flags.as_mut_ptr()) };
        assert_eq!(answer, 0);
        flags.iter().filter(|f| **f & 1 != 0).count()
    }

    #[test]
    fn a_pixmap_takes_memory_only_where_something_is_drawn() {
        // Larger than what any other test frees: the allocator hands such memory out again, and
        // clears it by writing to it.
        let mut pixmap = Pixmap::new(2000, 7000, 2.);
        assert_eq!(pages_in_memory(&pixmap.data), 0);
        pixmap
            .canvas()
            .fill_rect(Rect::new(0., 0., 2000., 10.), Color::WHITE);
        let drawn = pages_in_memory(&pixmap.data);
        // Some systems give memory in pieces of 2 MB, which is 512 pages. All of it is 54,687.
        assert!(drawn > 0 && drawn < 2000, "{drawn}");
    }
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn a_fill_covers_its_run_and_nothing_beside_it() {
        // Around the lengths where the way it copies changes, and the width of a large window.
        for pixels in [0, 1, 63, 64, 65, 127, 128, 129, 300, 2_048, 2_049, 5_120] {
            let mut data = vec![7; (pixels + 2) * 4];
            fill_pixels(&mut data[4..(pixels + 1) * 4], [1, 2, 3, 4]);
            let filled = &data[4..(pixels + 1) * 4];
            assert!(filled.chunks(4).all(|p| p == [1, 2, 3, 4]), "{pixels}");
            assert_eq!(data[..4], [7; 4], "{pixels}");
            assert_eq!(data[(pixels + 1) * 4..], [7; 4], "{pixels}");
        }
    }

    /// Colors every pixel by its distance from an edge, without leaving any out.
    fn by_distance(picture: &mut Pixmap, distance: impl Fn(f32, f32) -> f32) {
        let (w, h) = (picture.width, picture.height);
        let mut raster = Raster::with_origin(picture, Point::new(0., 0.));
        for y in 0..h {
            for x in 0..w {
                let cover = (0.5 - distance(x as f32 + 0.5, y as f32 + 0.5)).clamp(0., 1.);
                if cover > 0. {
                    raster.blend_pixel(x, y, Color::WHITE, cover);
                }
            }
        }
    }

    #[test]
    fn lines_and_circles_lose_no_pixel_of_their_edges() {
        let ends = [
            (10., 10., 90., 10.),    // level
            (20.5, 5., 20.5, 70.),   // upright
            (5., 60., 95., 58.7),    // nearly level
            (88., 71., 3.25, 2.5),   // back and up
            (30., 30., 30., 30.),    // a dot
            (-40., -9., 140., 90.3), // beyond the picture on both sides
        ];
        for scale in [1., 2.] {
            let empty = || Pixmap::new(100, 80, scale);
            for (ax, ay, bx, by) in ends {
                for width in [0.4, 1., 7.5] {
                    let (a, b) = (Point::new(ax, ay), Point::new(bx, by));
                    let (mut drawn, mut whole) = (empty(), empty());
                    drawn.canvas().draw_line(a, b, width, Color::WHITE);
                    let half = (width * scale * 0.5_f32).max(0.5);
                    by_distance(&mut whole, |x, y| {
                        let (px, py) = (x - ax * scale, y - ay * scale);
                        let (dx, dy) = ((bx - ax) * scale, (by - ay) * scale);
                        let long = dx * dx + dy * dy;
                        let part = if long > 0. {
                            ((px * dx + py * dy) / long).clamp(0., 1.)
                        } else {
                            0.
                        };
                        (px - dx * part).hypot(py - dy * part) - half
                    });
                    assert!(drawn.data == whole.data, "{a:?} {b:?} {width} at {scale}");
                }
            }
            for (cx, cy, r) in [(50., 40., 0.6), (31.3, 40.7, 22.2), (2., 78., 30.)] {
                let (mut drawn, mut whole) = (empty(), empty());
                drawn
                    .canvas()
                    .fill_circle(Point::new(cx, cy), r, Color::WHITE);
                by_distance(&mut whole, |x, y| {
                    (x - cx * scale).hypot(y - cy * scale) - r * scale
                });
                assert!(drawn.data == whole.data, "{cx} {cy} {r} at {scale}");
            }
        }
    }

    #[test]
    fn a_new_picture_is_empty_to_its_last_pixel() {
        for (w, h) in [(1, 1), (64, 64), (65, 64), (333, 77)] {
            let picture = Pixmap::with_physical_size(w, h, 1.);
            assert_eq!(picture.data.len(), (w * h * 4) as usize);
            assert!(picture.data.iter().all(|b| *b == 0), "{w} by {h}");
        }
    }
}
