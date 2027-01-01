//! Backend-independent 2D scene primitives and shared image resources.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::color::Color;
use crate::font::{self, FontRole, FontStyle, FontWeight};
use crate::geometry::{CornerRadii, Point, Rect};
use crate::scene::composite::CompositePrim;
use crate::scene::reduce::{Allowance, Reduced, reduce};
use crate::theme::ThemeMode;

use crate::platform::portable::drawing::Drawing;

#[derive(Debug, Clone)]
enum Hosted {
    Painting(u32),
    #[cfg(target_os = "macos")]
    Metal(Arc<crate::platform::metal3d::Picture>),
    Drawing(Arc<Drawing>),
}

static NEXT_TEXTURE_ID: AtomicU64 = AtomicU64::new(1);

/// Opaque identifier for a shared image texture resource used during batching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextureId(pub u64);

impl TextureId {
    /// Allocates a fresh unique texture identifier.
    #[must_use]
    pub fn next() -> Self {
        Self(NEXT_TEXTURE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Immutable RGBA8 pixel buffer shared across scene replays via `Arc`.
#[derive(Debug, Clone)]
pub struct ImageData {
    id: TextureId,
    /// Image width in pixels.
    width: u32,
    /// Image height in pixels.
    height: u32,
    /// Row-major RGBA8 pixel bytes (`width * height * 4`).
    rgba: Arc<Vec<u8>>,
    /// Every pixel has full alpha. Found once: the pixels never change.
    opaque: bool,
    /// The host's number of a painting that has the pixels, when they are not here.
    hosted: Option<Hosted>,
    /// One picture of many that follow each other, such as a frame of an animation. A host keeps
    /// its texture only while it is shown.
    passing: bool,
    /// Made when it is first shown that small.
    reduced: Reduced,
}

impl PartialEq for ImageData {
    fn eq(&self, other: &Self) -> bool {
        // Equal ids are clones of one immutable buffer.
        self.id == other.id
            || (self.width == other.width
                && self.height == other.height
                && self.hosted.is_none()
                && other.hosted.is_none()
                && self.rgba == other.rgba)
    }
}

impl Eq for ImageData {}

/// Upper bound for one decoded RGBA image (256 MiB).
pub const MAX_IMAGE_BYTES: usize = 256 * 1024 * 1024;

/// Whether every RGBA pixel is solid. Looks at eight of them at a time.
fn is_opaque(rgba: &[u8]) -> bool {
    let half = |bytes: &[u8]| {
        let mut own = [0; 16];
        own.copy_from_slice(bytes);
        u128::from_ne_bytes(own)
    };
    let mask = u128::from_ne_bytes([0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    let mut blocks = rgba.chunks_exact(32);
    blocks
        .by_ref()
        .all(|b| half(&b[..16]) & half(&b[16..]) & mask == mask)
        && blocks.remainder().chunks_exact(4).all(|p| p[3] == 255)
}

impl ImageData {
    pub(crate) fn byte_len(width: u32, height: u32) -> Option<usize> {
        if width > 32768 || height > 32768 {
            return None;
        }
        (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)
            .filter(|&n| n <= MAX_IMAGE_BYTES)
    }
    /// Validates row-major RGBA8 bytes. Both dimensions must be at most 32768,
    /// with at most [`MAX_IMAGE_BYTES`] bytes. Empty dimensions require empty data.
    #[must_use]
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if Self::byte_len(width, height)? != rgba.len() {
            return None;
        }
        let opaque = is_opaque(&rgba);
        Some(Self {
            id: TextureId::next(),
            width,
            height,
            rgba: Arc::new(rgba),
            opaque,
            hosted: None,
            passing: false,
            reduced: Reduced::default(),
        })
    }
    /// Returns a solid image or an empty no-op image if allocation is unsafe or fails.
    #[must_use]
    pub fn from_solid(width: u32, height: u32, color: Color) -> Self {
        let mut rgba = Vec::new();
        if let Some(len) =
            Self::byte_len(width, height).filter(|&len| rgba.try_reserve_exact(len).is_ok())
        {
            for _ in 0..len / 4 {
                rgba.extend_from_slice(&[color.r, color.g, color.b, color.a]);
            }
            Self {
                id: TextureId::next(),
                width,
                height,
                rgba: Arc::new(rgba),
                opaque: color.a == 255,
                hosted: None,
                passing: false,
                reduced: Reduced::default(),
            }
        } else {
            Self {
                id: TextureId::next(),
                width: 0,
                height: 0,
                rgba: Arc::default(),
                opaque: true,
                hosted: None,
                passing: false,
                reduced: Reduced::default(),
            }
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn metal(
        width: u32,
        height: u32,
        picture: crate::platform::metal3d::Picture,
    ) -> Self {
        let mut image = Self::hosted(width, height, 0);
        image.hosted = Some(Hosted::Metal(Arc::new(picture)));
        image.passing = true;
        image
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn metal_texture(&self) -> Option<&crate::platform::metal3d::Picture> {
        if let Some(Hosted::Metal(p)) = &self.hosted {
            Some(p)
        } else {
            None
        }
    }
    /// A picture whose pixels only the host has.
    pub(crate) fn hosted(width: u32, height: u32, painting: u32) -> Self {
        Self {
            id: TextureId::next(),
            width,
            height,
            rgba: Arc::default(),
            opaque: true,
            hosted: Some(Hosted::Painting(painting)),
            passing: false,
            reduced: Reduced::default(),
        }
    }
    /// An empty picture for an animation that is painted again and again into the same memory.
    pub(crate) fn passing(width: u32, height: u32, opaque: bool) -> Self {
        let mut image = Self::from_solid(width, height, Color::BLACK);
        image.opaque = opaque;
        image.passing = true;
        image
    }
    /// The pixels, to paint the next picture. It counts as another one from now on. `opaque`
    /// promises full alpha everywhere.
    pub(crate) fn repaint(&mut self, opaque: bool) -> &mut [u8] {
        self.id = TextureId::next();
        self.opaque = opaque;
        self.reduced = Reduced::default();
        Arc::<Vec<u8>>::make_mut(&mut self.rgba)
    }
    /// Whether a host should let go of its texture as soon as it is not shown.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) const fn is_passing(&self) -> bool {
        self.passing
    }
    /// The number of the host's painting that has the pixels.
    pub(crate) const fn painting(&self) -> Option<u32> {
        match &self.hosted {
            Some(Hosted::Painting(id)) => Some(*id),
            _ => None,
        }
    }
    pub(crate) fn drawing(drawing: Drawing) -> Self {
        let mut data = Self::hosted(1, 1, 0);
        data.hosted = Some(Hosted::Drawing(Arc::new(drawing)));
        data.opaque = false;
        data
    }
    pub(crate) fn browser_drawing(&self) -> Option<&Drawing> {
        match &self.hosted {
            Some(Hosted::Drawing(drawing)) => Some(drawing),
            _ => None,
        }
    }
    /// Its pixels, to paint on.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn into_rgba(self) -> Vec<u8> {
        #[cfg(target_os = "macos")]
        if self.metal_texture().is_some() {
            return self.rgba().to_vec();
        }
        Arc::unwrap_or_clone(self.rgba)
    }
    /// Its pixels with half the width and height, `halvings` times.
    pub(super) fn reduced(&self, halvings: u32) -> Self {
        let size = (self.width, self.height);
        let (width, height, rgba) = reduce(self.rgba(), size, self.opaque, halvings);
        self.with_pixels((width, height), rgba)
    }
    /// Some of its pixels, at most `w` by `h` and few enough to take at once.
    pub(super) fn rough(&self, (mut w, mut h): (usize, usize)) -> Self {
        while w * h > 256 * 1024 {
            (w, h) = (w.div_ceil(2), h.div_ceil(2));
        }
        let (width, height) = (self.width as usize, self.height as usize);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let at =
                    ((y * 2 + 1) * height / (h * 2) * width + (x * 2 + 1) * width / (w * 2)) * 4;
                rgba.extend_from_slice(&self.rgba()[at..at + 4]);
            }
        }
        self.with_pixels((w as u32, h as u32), rgba)
    }
    /// A version of this picture.
    pub(super) fn with_pixels(&self, (width, height): (u32, u32), rgba: Vec<u8>) -> Self {
        Self {
            id: TextureId::next(),
            width,
            height,
            rgba: Arc::new(rgba),
            opaque: self.opaque,
            hosted: None,
            passing: self.passing,
            reduced: Reduced::default(),
        }
    }
    /// What to draw when the whole picture covers `width` by `height` pixels of the screen.
    pub(crate) fn sized(&self, width: f32, height: f32) -> &Self {
        (self.reduced.version(self, (width, height))).map_or(self, |version| &**version)
    }
    /// The same for a host that has to give its frame in time.
    pub(crate) fn sized_within(&self, width: f32, height: f32, allowance: &Allowance) -> Self {
        (self
            .reduced
            .version_within(self, (width, height), allowance))
        .unwrap_or_else(|| self.clone())
    }
    /// Source width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }
    /// Source height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }
    /// Immutable, tightly packed straight-alpha RGBA8 pixels.
    pub fn rgba(&self) -> &[u8] {
        #[cfg(target_os = "macos")]
        if let Some(p) = self.metal_texture() {
            return p.pixels();
        }
        &self.rgba
    }
    /// Whether either dimension is zero. Empty images never draw.
    pub fn is_empty(&self) -> bool {
        self.rgba.is_empty() && self.hosted.is_none()
    }
    /// Whether every pixel has full alpha.
    pub(crate) const fn is_opaque(&self) -> bool {
        self.opaque
    }
    /// Number of bytes of pixel storage in use.
    pub fn size_bytes(&self) -> usize {
        #[cfg(target_os = "macos")]
        if self.metal_texture().is_some() {
            return self.width as usize * self.height as usize * 4;
        }
        self.rgba.len()
    }

    /// Returns the opaque texture identifier shared by clones of this `Arc<ImageData>`.
    #[must_use]
    pub const fn texture_id(&self) -> TextureId {
        self.id
    }
}

/// Anti-aliased rounded rectangle with optional fill and inner-aligned border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    /// Logical bounding rectangle.
    pub bounds: Rect,
    /// Per-corner radii in logical pixels.
    pub radii: CornerRadii,
    /// Interior fill color (`Color::TRANSPARENT` skips filling).
    pub fill: Color,
    /// Inner-aligned border stroke color (`Color::TRANSPARENT` skips stroking).
    pub border: Color,
    /// Border stroke width in logical pixels (`<= 0.0` skips stroking).
    pub border_width: f32,
}

impl Quad {
    /// Creates a rounded rectangle with both fill and border parameters.
    #[must_use]
    pub const fn new(
        bounds: Rect,
        radii: CornerRadii,
        fill: Color,
        border: Color,
        border_width: f32,
    ) -> Self {
        Self {
            bounds,
            radii,
            fill,
            border,
            border_width,
        }
    }

    /// Creates a filled rounded rectangle with no border.
    #[must_use]
    pub const fn filled(bounds: Rect, radii: CornerRadii, fill: Color) -> Self {
        Self {
            bounds,
            radii,
            fill,
            border: Color::TRANSPARENT,
            border_width: 0.0,
        }
    }

    /// Creates a hollow inner-aligned stroked rounded rectangle border.
    #[must_use]
    pub const fn stroked(
        bounds: Rect,
        radii: CornerRadii,
        border: Color,
        border_width: f32,
    ) -> Self {
        Self {
            bounds,
            radii,
            fill: Color::TRANSPARENT,
            border,
            border_width,
        }
    }

    /// Computes conservative logical visual bounds in local coordinates.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if !rect_is_finite(self.bounds) || self.bounds.is_empty() {
            return Rect::ZERO;
        }
        let has_fill = self.fill.a > 0;
        let has_border =
            self.border.a > 0 && self.border_width.is_finite() && self.border_width > 0.0;
        if !has_fill && !has_border {
            return Rect::ZERO;
        }
        self.bounds
    }
}

/// Soft analytical rounded-rectangle drop shadow.
///
/// Created either via [`Shadow::elevation`] (matching `Canvas::draw_elevation_shadow` exactly)
/// or [`Shadow::custom`] for explicit offset, blur, spread, and color parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Logical bounding rectangle of the casting surface.
    pub bounds: Rect,
    /// Per-corner radii of the casting surface.
    pub radii: CornerRadii,
    /// Shadow offset in logical pixels relative to `bounds`.
    pub offset: Point,
    /// Soft blur radius in logical pixels.
    pub blur_radius: f32,
    /// Outward spread in logical pixels before blurring.
    pub spread: f32,
    /// Shadow tint and peak opacity.
    pub color: Color,
    /// Optional theme elevation parameters when created via [`Shadow::elevation`].
    pub elevation: Option<(u8, ThemeMode)>,
}

impl Shadow {
    /// Creates a theme-calibrated elevation shadow (`level` in `1..=4`, `0` draws nothing).
    #[must_use]
    pub fn elevation(bounds: Rect, radii: CornerRadii, level: u8, mode: ThemeMode) -> Self {
        if level == 0 {
            return Self {
                bounds,
                radii,
                offset: Point::ZERO,
                blur_radius: 0.0,
                spread: 0.0,
                color: Color::TRANSPARENT,
                elevation: Some((0, mode)),
            };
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
        let color = Color::rgba(0, 0, 0, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
        Self {
            bounds,
            radii,
            offset: Point::new(0.0, y_offset),
            blur_radius: blur,
            spread: 0.0,
            color,
            elevation: Some((level, mode)),
        }
    }

    /// Creates a custom drop shadow with explicit offset, blur radius, spread, and color.
    #[must_use]
    pub const fn custom(
        bounds: Rect,
        radii: CornerRadii,
        offset: Point,
        blur_radius: f32,
        spread: f32,
        color: Color,
    ) -> Self {
        Self {
            bounds,
            radii,
            offset,
            blur_radius,
            spread,
            color,
            elevation: None,
        }
    }

    /// Computes conservative logical visual bounds including offset, spread, and blur.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if !rect_is_finite(self.bounds)
            || self.bounds.is_empty()
            || !point_is_finite(self.offset)
            || !self.blur_radius.is_finite()
            || !self.spread.is_finite()
        {
            return Rect::ZERO;
        }
        if let Some((0, _)) = self.elevation {
            return Rect::ZERO;
        }
        if self.color.a == 0 {
            return Rect::ZERO;
        }
        let shifted = Rect::new(
            self.bounds.x + self.offset.x,
            self.bounds.y + self.offset.y,
            self.bounds.width,
            self.bounds.height,
        );
        let expand = self.spread.max(0.0) + self.blur_radius.max(0.0) + 1.0;
        shifted.inflate(expand)
    }
}

/// Owned single-line text run in logical coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// Owned UTF-8 text content.
    pub text: String,
    /// Top-left logical origin of the line box.
    pub origin: Point,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Typographic weight.
    pub weight: FontWeight,
    /// Foreground text color.
    pub color: Color,
    /// Font family role.
    pub role: FontRole,
    /// Upright or italic slant.
    pub slant: FontStyle,
    /// A family of its own, instead of that of the role.
    pub family: Option<font::FamilyId>,
    /// Extra room after every letter.
    pub spacing: f32,
}

impl TextRun {
    /// Creates an owned text run from any string-like value.
    #[must_use]
    pub fn new(
        text: impl Into<String>,
        origin: Point,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) -> Self {
        Self {
            text: text.into(),
            origin,
            font_size,
            weight,
            color,
            role: FontRole::Ui,
            slant: FontStyle::Normal,
            family: None,
            spacing: 0.,
        }
    }

    /// The run in the look that [`font::with_text_style`] and its relatives set on this thread.
    #[must_use]
    pub(crate) fn styled(mut self) -> Self {
        (self.role, self.slant, self.family, self.spacing) = font::text_style();
        self
    }

    /// Runs `f` in the role and slant of this run.
    pub(crate) fn with_style<R>(&self, f: impl FnOnce() -> R) -> R {
        font::with_style((self.role, self.slant, self.family, self.spacing), f)
    }

    /// Computes conservative logical visual bounds including glyph overhang padding.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if self.color.a == 0
            || self.text.is_empty()
            || !point_is_finite(self.origin)
            || !self.font_size.is_finite()
            || self.font_size <= 0.0
        {
            return Rect::ZERO;
        }
        let measured =
            self.with_style(|| font::measure_text(&self.text, self.font_size, self.weight));
        // Pad conservatively for glyph left/right overhangs, bold stem dilation, and ascenders/descenders.
        let pad_x = (self.font_size * 0.35).max(4.0);
        let pad_y = (self.font_size * 0.25).max(4.0);
        Rect::new(
            self.origin.x - pad_x,
            self.origin.y - pad_y,
            measured.width + pad_x * 2.0,
            measured.height + pad_y * 2.0,
        )
    }
}

/// Anti-aliased line segment between two logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinePrim {
    /// Start point in logical pixels.
    pub a: Point,
    /// End point in logical pixels.
    pub b: Point,
    /// Stroke width in logical pixels.
    pub width: f32,
    /// Stroke color.
    pub color: Color,
}

impl LinePrim {
    /// Creates a new line primitive.
    #[must_use]
    pub const fn new(a: Point, b: Point, width: f32, color: Color) -> Self {
        Self { a, b, width, color }
    }

    /// Computes conservative logical visual bounds matching `Canvas::draw_line`.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if self.color.a == 0
            || !point_is_finite(self.a)
            || !point_is_finite(self.b)
            || !self.width.is_finite()
            || self.width <= 0.0
        {
            return Rect::ZERO;
        }
        let pad = self.width * 0.5 + 1.5;
        Rect::new(
            self.a.x.min(self.b.x) - pad,
            self.a.y.min(self.b.y) - pad,
            (self.a.x - self.b.x).abs() + pad * 2.0,
            (self.a.y - self.b.y).abs() + pad * 2.0,
        )
    }
}

/// Anti-aliased filled circle primitive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CirclePrim {
    /// Center point in logical pixels.
    pub center: Point,
    /// Radius in logical pixels.
    pub radius: f32,
    /// Fill color.
    pub color: Color,
}

impl CirclePrim {
    /// Creates a new filled circle primitive.
    #[must_use]
    pub const fn new(center: Point, radius: f32, color: Color) -> Self {
        Self {
            center,
            radius,
            color,
        }
    }

    /// Computes conservative logical visual bounds matching `Canvas::fill_circle`.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if self.color.a == 0
            || !point_is_finite(self.center)
            || !self.radius.is_finite()
            || self.radius <= 0.0
        {
            return Rect::ZERO;
        }
        let pad = self.radius + 1.0;
        Rect::new(
            self.center.x - pad,
            self.center.y - pad,
            pad * 2.0,
            pad * 2.0,
        )
    }
}

/// Anti-aliased filled area between straight edges.
///
/// The last corner is joined to the first. Edges may cross: whatever the outline winds around is
/// inside, and a part it winds around twice is filled once.
#[derive(Debug, Clone, PartialEq)]
pub struct PolygonPrim {
    /// Corners in logical pixels, at least three.
    pub points: Arc<[Point]>,
    /// Fill color.
    pub color: Color,
}

impl PolygonPrim {
    /// Creates a new filled area.
    #[must_use]
    pub fn new(points: impl Into<Arc<[Point]>>, color: Color) -> Self {
        Self {
            points: points.into(),
            color,
        }
    }

    /// Computes the logical bounds of the corners. Empty when the area draws nothing.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if self.color.a == 0 {
            return Rect::ZERO;
        }
        corners_bounds(&self.points)
    }
}

/// The box around the corners of a filled area. Empty when they do not enclose anything.
pub(crate) fn corners_bounds(points: &[Point]) -> Rect {
    if points.len() < 3 || !points.iter().all(|p| point_is_finite(*p)) {
        return Rect::ZERO;
    }
    let (mut x0, mut y0) = (f32::INFINITY, f32::INFINITY);
    let (mut x1, mut y1) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in points {
        (x0, y0) = (x0.min(p.x), y0.min(p.y));
        (x1, y1) = (x1.max(p.x), y1.max(p.y));
    }
    let bounds = Rect::new(x0, y0, x1 - x0, y1 - y0);
    if bounds.is_empty() || !rect_is_finite(bounds) {
        return Rect::ZERO;
    }
    bounds
}

/// Textured RGBA8 image quad with optional rounded corners and opacity.
#[derive(Debug, Clone)]
pub struct ImagePrim {
    /// Logical destination rectangle (the visible, rounded crop of the image).
    pub bounds: Rect,
    /// Per-corner clip radii in logical pixels.
    pub radii: CornerRadii,
    /// Normalized opacity multiplier (`0.0..=1.0`).
    pub opacity: f32,
    /// Shared immutable RGBA8 pixel buffer.
    pub data: Arc<ImageData>,
    /// Logical rectangle the full image is stretched over, when it differs from
    /// [`ImagePrim::bounds`] (for example center-cropped `cover` content).
    /// `None` maps the image exactly onto `bounds`.
    pub mapping: Option<Rect>,
}

impl PartialEq for ImagePrim {
    fn eq(&self, other: &Self) -> bool {
        self.bounds == other.bounds
            && self.radii == other.radii
            && self.opacity == other.opacity
            && self.mapping == other.mapping
            && (Arc::ptr_eq(&self.data, &other.data) || self.data == other.data)
    }
}

impl ImagePrim {
    /// Creates a new image primitive referencing a shared `Arc<ImageData>`.
    #[must_use]
    pub fn new(bounds: Rect, radii: CornerRadii, opacity: f32, data: Arc<ImageData>) -> Self {
        Self {
            bounds,
            radii,
            opacity: if opacity.is_finite() {
                opacity.clamp(0.0, 1.0)
            } else {
                0.0
            },
            data,
            mapping: None,
        }
    }

    /// Stretches the image over `mapping` while only `bounds` stays visible.
    #[must_use]
    pub fn with_mapping(mut self, mapping: Rect) -> Self {
        self.mapping = Some(mapping);
        self
    }

    /// Rectangle the whole image is stretched over (`bounds` unless a mapping is set).
    #[must_use]
    pub fn mapped_rect(&self) -> Rect {
        self.mapping.unwrap_or(self.bounds)
    }

    /// Computes conservative logical visual bounds in local coordinates.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if !rect_is_finite(self.bounds)
            || self.bounds.is_empty()
            || !self.opacity.is_finite()
            || self.opacity <= 0.0
            || self.data.is_empty()
        {
            return Rect::ZERO;
        }
        self.bounds
    }
}

/// Backend-independent 2D drawing primitive stored inside a `DrawCommand`.
#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    /// Filled and/or bordered rounded rectangle.
    Quad(Quad),
    /// Analytical soft drop shadow.
    Shadow(Shadow),
    /// Single-line owned text run.
    TextRun(TextRun),
    /// Anti-aliased line segment.
    Line(LinePrim),
    /// Anti-aliased filled circle.
    Circle(CirclePrim),
    /// Anti-aliased filled area between straight edges.
    Polygon(PolygonPrim),
    /// Textured RGBA8 image quad.
    Image(ImagePrim),
    /// A group of commands composited as one unit.
    Composite(CompositePrim),
}

impl Primitive {
    /// Computes conservative logical visual bounds in local (pre-transform) coordinates.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        match self {
            Self::Quad(q) => q.visual_bounds(),
            Self::Shadow(s) => s.visual_bounds(),
            Self::TextRun(t) => t.visual_bounds(),
            Self::Line(l) => l.visual_bounds(),
            Self::Circle(c) => c.visual_bounds(),
            Self::Polygon(p) => p.visual_bounds(),
            Self::Image(i) => i.visual_bounds(),
            Self::Composite(c) => c.visual_bounds(),
        }
    }
}

#[inline]
pub(crate) fn point_is_finite(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

#[inline]
pub(crate) fn rect_is_finite(r: Rect) -> bool {
    r.x.is_finite() && r.y.is_finite() && r.width.is_finite() && r.height.is_finite()
}

#[inline]
pub(crate) fn translate_rect(r: Rect, offset: Point) -> Rect {
    if r.is_empty() || !rect_is_finite(r) || !point_is_finite(offset) {
        return Rect::ZERO;
    }
    Rect::new(r.x + offset.x, r.y + offset.y, r.width, r.height)
}

#[cfg(test)]
mod image_tests {
    use super::*;

    #[test]
    fn opacity_is_known_from_construction() {
        assert!(ImageData::new(1, 2, vec![255; 8]).is_some_and(|i| i.is_opaque()));
        assert!(ImageData::new(1, 1, vec![9, 9, 9, 254]).is_some_and(|i| !i.is_opaque()));
        assert!(ImageData::from_solid(2, 2, Color::WHITE).is_opaque());
        assert!(!ImageData::from_solid(2, 2, Color::TRANSPARENT).is_opaque());
    }

    #[test]
    fn equal_ids_compare_equal_without_reading_pixels() {
        let a = ImageData::from_solid(2, 2, Color::WHITE);
        let mut b = a.clone();
        // Impossible through the public API; shows the pixels are never looked at.
        b.rgba = Arc::new(vec![0; 16]);
        assert!(a == b);
        assert!(a != ImageData::from_solid(2, 2, Color::BLACK));
    }
}

#[cfg(test)]
mod opacity_tests {
    use super::*;

    #[test]
    fn one_see_through_pixel_anywhere_is_noticed() {
        // Up to more than two blocks, with every length of what is left behind them.
        for pixels in 1..=20_usize {
            let solid = [0, 9, 0, 255].repeat(pixels);
            let image = |rgba| ImageData::new(pixels as u32, 1, rgba).map(|i| i.opaque);
            assert_eq!(image(solid.clone()), Some(true), "{pixels}");
            for at in 0..pixels {
                let mut rgba = solid.clone();
                rgba[at * 4 + 3] = 254;
                assert_eq!(image(rgba), Some(false), "pixel {at} of {pixels}");
            }
        }
    }
}
