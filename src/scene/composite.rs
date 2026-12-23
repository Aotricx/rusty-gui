//! Groups composited as one unit.

use std::sync::Arc;

use crate::geometry::{CornerRadii, Point, Rect};
use crate::graphics::Transform2D;
use crate::scene::primitive::{Primitive, rect_is_finite};
use crate::scene::recorder::Scene;

/// A group of commands drawn offscreen and composited as one unit, so its overlapping parts never
/// blend with each other under partial opacity. See [`crate::Canvas::draw_layer`].
///
/// The group is kept as commands instead of pixels: a renderer rasterizes it at its own scale and
/// can keep the result while only the transform and the opacity change, as in an entrance.
#[derive(Debug, Clone)]
pub struct CompositePrim {
    source: Rect,
    transform: Transform2D,
    opacity: f32,
    blur: f32,
    radii: CornerRadii,
    scene: Arc<Scene>,
}

impl PartialEq for CompositePrim {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.transform == other.transform
            && self.opacity == other.opacity
            && self.blur == other.blur
            && self.radii == other.radii
            && (Arc::ptr_eq(&self.scene, &other.scene) || self.scene == other.scene)
    }
}

impl CompositePrim {
    /// Shows the region `source` of `scene` through `transform` at `opacity`. `None` when the
    /// transform rotates, mirrors or flattens, or a value is not finite.
    #[must_use]
    pub fn new(
        source: Rect,
        transform: Transform2D,
        opacity: f32,
        scene: Arc<Scene>,
    ) -> Option<Self> {
        (Self::takes(source, transform) && opacity.is_finite()).then(|| Self {
            source,
            transform,
            opacity: opacity.clamp(0.0, 1.0),
            blur: 0.0,
            radii: CornerRadii::all(0.0),
            scene,
        })
    }

    /// The region `source` of `beneath`, everything drawn before this command, blurred by `blur`
    /// and shaped by `radii`. See [`crate::Canvas::blur_backdrop`].
    pub(crate) fn blurred(
        source: Rect,
        radii: CornerRadii,
        blur: f32,
        beneath: Arc<Scene>,
    ) -> Option<Self> {
        let group = Self::new(source, Transform2D::IDENTITY, 1.0, beneath)?;
        (blur.is_finite() && blur > 0.0).then_some(Self {
            blur,
            radii,
            ..group
        })
    }

    /// Whether `transform` only moves and enlarges or shrinks `source`.
    pub(crate) fn takes(source: Rect, transform: Transform2D) -> bool {
        let [a, b, c, d, e, f] = transform.0;
        rect_is_finite(source)
            && [a, d, e, f].iter().all(|v| v.is_finite())
            && (b, c) == (0.0, 0.0)
            && a > 0.0
            && d > 0.0
    }

    /// The region of the group that shows, in the coordinates it was recorded in.
    #[must_use]
    pub fn source(&self) -> Rect {
        self.source
    }

    /// Where the group's coordinates land: a scale and a translation.
    #[must_use]
    pub fn transform(&self) -> Transform2D {
        self.transform
    }

    /// Opacity of the finished group, `0.0..=1.0`.
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// Blur radius applied to the finished group; `0.0` keeps it sharp.
    #[must_use]
    pub fn blur(&self) -> f32 {
        self.blur
    }

    /// Corners of a blurred region.
    #[must_use]
    pub fn radii(&self) -> CornerRadii {
        self.radii
    }

    /// The commands of the group.
    #[must_use]
    pub fn scene(&self) -> &Arc<Scene> {
        &self.scene
    }

    /// Where `rect` of the group lands.
    #[must_use]
    pub fn map(&self, rect: Rect) -> Rect {
        let [a, _, _, d, ..] = self.transform.0;
        let at = self.transform.transform_point(Point::new(rect.x, rect.y));
        Rect::new(at.x, at.y, rect.width * a, rect.height * d)
    }

    /// Whether text is drawn anywhere in the group.
    pub(crate) fn has_text(&self) -> bool {
        self.scene.commands.iter().any(|c| match &c.primitive {
            Primitive::TextRun(_) => true,
            Primitive::Composite(group) => group.has_text(),
            _ => false,
        })
    }

    /// The group moved by `delta`. With `exact`, `None` when rounding would shift it.
    pub(crate) fn shifted(&self, delta: Point, exact: bool) -> Option<Self> {
        let [a, b, c, d, e, f] = self.transform.0;
        let (x, y) = (e + delta.x, f + delta.y);
        let lossless = x - delta.x == e && y - delta.y == f;
        (x.is_finite() && y.is_finite() && (lossless || !exact)).then(|| Self {
            transform: Transform2D([a, b, c, d, x, y]),
            ..self.clone()
        })
    }

    /// Computes conservative logical visual bounds in local coordinates.
    #[must_use]
    pub fn visual_bounds(&self) -> Rect {
        if self.source.is_empty() || self.opacity <= 0.0 || self.scene.commands.is_empty() {
            return Rect::ZERO;
        }
        // The region grows to whole device pixels and its edge is anti-aliased.
        let [a, _, _, d, ..] = self.transform.0;
        self.map(self.source).inflate(1.0 + a.max(d))
    }
}
