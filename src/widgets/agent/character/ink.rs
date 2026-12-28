//! Drawing tools shared by the characters and the reactions: colors derived from the theme,
//! smooth outlines and one retained picture per drawing.
use crate::{
    Canvas, Color, CornerRadii, Oklch, Point, Rect, Size, Theme, ThemeMode, UiContext, data_color,
    graphics::{
        CacheKey, Fill, Frame, GeometryCache, LineCap, LineJoin, Path, PathBuilder, Stroke,
        Transform2D,
    },
};
use std::f32::consts::TAU;

/// Tones of one drawing. Every one starts from a theme color, so presets, both appearances and
/// custom surfaces carry over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inks {
    /// Main fill.
    pub body: Color,
    /// Fill on the side away from the light.
    pub shade: Color,
    /// Lighter patch.
    pub light: Color,
    /// Outline around a filled shape.
    pub line: Color,
    /// Second hue: leaves, wings, ears.
    pub accent: Color,
    /// Its shaded side.
    pub accent_shade: Color,
    /// Eyes and mouth.
    pub face: Color,
    /// Highlights.
    pub shine: Color,
    /// Cheeks and hearts.
    pub blush: Color,
    /// Tongue.
    pub tongue: Color,
    /// Lamp light.
    pub glow: Color,
    /// Strokes that stand directly on the surface.
    pub mark: Color,
    /// Paper of small props.
    pub paper: Color,
    /// Contact shadow.
    pub ground: Color,
}

/// `color` at another lightness and chroma, keeping its hue.
pub(crate) fn tone(color: Color, lightness: f32, chroma: f32) -> Color {
    let hue = color.to_oklch().h;
    Color::from_oklch(Oklch::new(lightness, chroma, hue))
}

impl Inks {
    /// Tones for the data hues `primary` and `secondary`.
    pub fn new(t: &Theme, primary: usize, secondary: usize) -> Self {
        let (a, b) = (data_color(t, primary), data_color(t, secondary));
        let dark = t.mode == ThemeMode::Dark;
        let red = data_color(t, 7);
        let line = tone(a, if dark { 0.33 } else { 0.42 }, 0.085);
        Self {
            body: tone(a, if dark { 0.80 } else { 0.83 }, 0.105),
            shade: tone(a, if dark { 0.71 } else { 0.75 }, 0.115),
            light: tone(a, if dark { 0.90 } else { 0.93 }, 0.05),
            line,
            accent: tone(b, if dark { 0.76 } else { 0.79 }, 0.12),
            accent_shade: tone(b, if dark { 0.64 } else { 0.67 }, 0.125),
            face: tone(a, 0.24, 0.035),
            shine: tone(a, 0.985, 0.008),
            blush: tone(red, 0.74, 0.13),
            tongue: tone(red, 0.70, 0.15),
            glow: tone(data_color(t, 3), 0.91, 0.13),
            mark: if dark { tone(a, 0.84, 0.08) } else { line },
            paper: t.palette.surface,
            ground: t.palette.text.with_alpha(if dark { 0.16 } else { 0.10 }),
        }
    }
}

/// Shorthand for a point.
pub(crate) const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Linear blend.
pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth closed outline through `points`.
pub(crate) fn blob(points: &[(f32, f32)]) -> Path {
    let n = points.len();
    let mut path = PathBuilder::new();
    if n < 3 {
        return path.build();
    }
    let at = |i: usize| points[i % n];
    path.move_to(pt(at(0).0, at(0).1));
    for i in 0..n {
        let (before, from, to, after) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
        path.cubic_to(
            pt(
                from.0 + (to.0 - before.0) / 6.,
                from.1 + (to.1 - before.1) / 6.,
            ),
            pt(
                to.0 - (after.0 - from.0) / 6.,
                to.1 - (after.1 - from.1) / 6.,
            ),
            pt(to.0, to.1),
        );
    }
    path.close();
    path.build()
}

/// Symmetric closed outline from its right half, listed from the top center to the bottom center.
pub(crate) fn mirrored(half: &[(f32, f32)]) -> Path {
    let mut points = half.to_vec();
    let inner = half.len().saturating_sub(1);
    points.extend(
        half.get(1..inner)
            .unwrap_or_default()
            .iter()
            .rev()
            .map(|p| (-p.0, p.1)),
    );
    blob(&points)
}

/// Ellipse.
pub(crate) fn oval(x: f32, y: f32, rx: f32, ry: f32) -> Path {
    let k = 0.552_285;
    let (kx, ky) = (rx * k, ry * k);
    let mut path = PathBuilder::new();
    path.move_to(pt(x + rx, y))
        .cubic_to(pt(x + rx, y + ky), pt(x + kx, y + ry), pt(x, y + ry))
        .cubic_to(pt(x - kx, y + ry), pt(x - rx, y + ky), pt(x - rx, y))
        .cubic_to(pt(x - rx, y - ky), pt(x - kx, y - ry), pt(x, y - ry))
        .cubic_to(pt(x + kx, y - ry), pt(x + rx, y - ky), pt(x + rx, y))
        .close();
    path.build()
}

/// Open curve through one control point.
pub(crate) fn bow(from: Point, control: Point, to: Point) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(from).quad_to(control, to);
    path.build()
}

/// Open polyline.
pub(crate) fn polyline(points: &[(f32, f32)]) -> Path {
    let mut path = PathBuilder::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(pt(x, y));
        } else {
            path.line_to(pt(x, y));
        }
    }
    path.build()
}

/// Circular arc in radians, clockwise from the right.
pub(crate) fn arc(center: Point, radius: f32, start: f32, sweep: f32) -> Path {
    let mut path = PathBuilder::new();
    path.arc(center, radius, start, sweep);
    path.build()
}

/// Rounded rectangle.
pub(crate) fn slab(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Path {
    let mut path = PathBuilder::new();
    path.rounded_rect(Rect::new(x, y, w, h), radius);
    path.build()
}

/// Star with `points` rounded tips, between the radii `outer` and `inner`.
pub(crate) fn star(center: Point, outer: f32, inner: f32, points: usize, turn: f32) -> Path {
    let mut path = PathBuilder::new();
    let at = |i: usize, r: f32| {
        let (s, c) = (turn + TAU * i as f32 / (2 * points) as f32).sin_cos();
        pt(center.x + s * r, center.y - c * r)
    };
    path.move_to(at(0, outer));
    for i in 0..points {
        path.quad_to(at(2 * i + 1, inner), at(2 * i + 2, outer));
    }
    path.close();
    path.build()
}

/// Heart around `center`, `size` wide.
pub(crate) fn heart(center: Point, size: f32) -> Path {
    let s = size * 0.5;
    let p = |x: f32, y: f32| pt(center.x + x * s, center.y + y * s);
    let mut path = PathBuilder::new();
    path.move_to(p(0., 0.92))
        .cubic_to(p(-0.38, 0.62), p(-1., 0.22), p(-1., -0.30))
        .cubic_to(p(-1., -0.96), p(-0.24, -1.02), p(0., -0.42))
        .cubic_to(p(0.24, -1.02), p(1., -0.96), p(1., -0.30))
        .cubic_to(p(1., 0.22), p(0.38, 0.62), p(0., 0.92))
        .close();
    path.build()
}

/// Leaf from `root` along the direction `angle` (0 points up, positive clockwise).
pub(crate) fn leaf(root: Point, angle: f32, length: f32, width: f32) -> Path {
    let (s, c) = angle.sin_cos();
    let p = |along: f32, side: f32| {
        pt(
            root.x + s * along * length + c * side * width,
            root.y - c * along * length + s * side * width,
        )
    };
    let mut path = PathBuilder::new();
    path.move_to(p(0., 0.))
        .cubic_to(p(0.15, -0.55), p(0.62, -0.72), p(1., 0.))
        .cubic_to(p(0.72, 0.50), p(0.22, 0.58), p(0., 0.))
        .close();
    path.build()
}

/// Records fills and outlines of one weight.
pub(crate) struct Pen<'a> {
    pub frame: &'a mut Frame,
    /// Outline width in local units.
    pub weight: f32,
}
impl Pen<'_> {
    pub fn fill(&mut self, path: &Path, color: Color) {
        self.frame.fill(path, Fill::new(color));
    }
    /// Stroke with round ends and joints.
    pub fn stroke(&mut self, path: &Path, width: f32, color: Color) {
        self.frame.stroke(
            path,
            Stroke {
                width,
                color,
                join: LineJoin::Round,
                cap: LineCap::Round,
            },
        );
    }
    /// Filled shape with an outline that lies outside the fill, so detail inside stays open.
    pub fn shape(&mut self, path: &Path, fill: Color, line: Color) {
        self.stroke(path, self.weight * 2., line);
        self.fill(path, fill);
    }
    /// Runs `draw` with an additional transform, and the outline weight unchanged.
    pub fn with(&mut self, transform: Transform2D, draw: impl FnOnce(&mut Pen<'_>)) {
        let weight = self.weight;
        self.frame
            .with_transform(transform, |frame| draw(&mut Pen { frame, weight }));
    }
    /// Runs `draw` with an outline `k` times as heavy, for marks that grow from nothing.
    pub fn slim(&mut self, k: f32, draw: impl FnOnce(&mut Pen<'_>)) {
        let weight = self.weight * k;
        draw(&mut Pen {
            frame: self.frame,
            weight,
        });
    }
}

/// Running digest of what a picture depends on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Digest(pub u64);
impl Digest {
    pub fn new(seed: u64) -> Self {
        Self(0xcbf2_9ce4_8422_2325 ^ seed)
    }
    pub fn add(&mut self, value: u64) {
        self.0 = (self.0 ^ value)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .rotate_left(29);
    }
    pub fn color(&mut self, c: Color) {
        self.add(u64::from(u32::from_be_bytes([c.r, c.g, c.b, c.a])));
    }
    pub fn inks(&mut self, i: &Inks) {
        for c in [
            i.body, i.shade, i.light, i.line, i.accent, i.glow, i.mark, i.paper, i.ground, i.blush,
        ] {
            self.color(c);
        }
    }
}

/// Repeatable value in `0.0..1.0` for the `index`-th draw of `seed`.
pub(crate) fn chance(seed: u64, index: u64) -> f32 {
    let mut h = seed ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 40) as f32 / (1_u64 << 24) as f32
}

/// Seed of a name.
pub(crate) fn seed_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Paints a retained picture of `area`, drawing it again only when `digest` changes.
pub(crate) fn picture(
    c: &mut Canvas<'_>,
    cache: &GeometryCache,
    area: Rect,
    digest: Digest,
    ctx: &UiContext<'_>,
    build: impl FnOnce(&mut Frame),
) {
    faded_picture(c, cache, area, digest, 1., ctx, build);
}

/// [`picture`] shown at `opacity`. Fading or moving one does not draw it again.
pub(crate) fn faded_picture(
    c: &mut Canvas<'_>,
    cache: &GeometryCache,
    area: Rect,
    digest: Digest,
    opacity: f32,
    ctx: &UiContext<'_>,
    build: impl FnOnce(&mut Frame),
) {
    if area.is_empty() || area.intersection(&c.current_clip()).is_none() {
        return;
    }
    let scale = ctx.scale_factor.clamp(1., 4.);
    let key = CacheKey::new(
        Size::new(area.width, area.height),
        (scale * 10.).round() as u32,
        0,
        digest.0,
    );
    let x = (area.x * scale).round() / scale;
    let y = (area.y * scale).round() / scale;
    if opacity == 1. && c.browser_draws() {
        let image = cache.paths(key, scale, build);
        let at = Rect::new(x, y, area.width, area.height);
        c.draw_shared_image(&image, at, at, CornerRadii::ZERO, opacity);
        return;
    }
    let image = cache.draw_at(key, scale, build).image();
    // One texel per pixel: a picture between two pixels would be blurred.
    let at = Rect::new(
        x,
        y,
        image.width() as f32 / scale,
        image.height() as f32 / scale,
    );
    c.draw_shared_image(&image, at, at, CornerRadii::ZERO, opacity);
}
