//! SVG image widget: renders an [`SvgDocument`] through the retained vector engine, tinted by a
//! theme token, with a per-(size, scale, tint) raster cache.
use crate::graphics::{CacheKey, GeometryCache};
use crate::svg::SvgDocument;
use crate::{
    AccessRole, Canvas, Color, Constraints, Event, EventResponse, LayoutNode, Point, Rect,
    Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
};
use std::sync::Arc;

/// Theme token that replaces `currentColor` in the SVG source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SvgTint {
    /// Primary text color.
    #[default]
    Text,
    /// Quiet secondary text color.
    Muted,
    /// Accent ink. Reserve for the primary or active state.
    Accent,
    /// Success indicator.
    Success,
    /// Warning indicator.
    Warning,
    /// Danger indicator.
    Danger,
    /// Informational indicator.
    Info,
}

impl SvgTint {
    /// Resolves the token against a theme.
    #[must_use]
    pub fn color(self, theme: &Theme) -> Color {
        let p = &theme.palette;
        match self {
            Self::Text => p.text,
            Self::Muted => p.muted,
            Self::Accent => p.accent_ink,
            Self::Success => p.success,
            Self::Warning => p.warning,
            Self::Danger => p.danger,
            Self::Info => p.info,
        }
    }
}

/// Non-interactive vector image. Requires either an accessible label ([`Svg::new`]) or an explicit
/// decorative flag ([`Svg::decorative`]).
#[derive(Debug)]
pub struct Svg {
    id: WidgetId,
    doc: Arc<SvgDocument>,
    alt: Option<String>,
    tint: SvgTint,
    size: Option<Size>,
    bounds: Rect,
    cache: GeometryCache,
    rasters: Option<crate::SvgRasterLayer>,
    labels: Option<crate::SvgLabels>,
}

impl Svg {
    /// Creates an informative image with its accessible label.
    pub fn new(doc: Arc<SvgDocument>, alt: impl Into<String>) -> Self {
        Self::build(doc, Some(alt.into()))
    }
    /// Creates a purely decorative image that assistive technology ignores.
    pub fn decorative(doc: Arc<SvgDocument>) -> Self {
        Self::build(doc, None)
    }
    fn build(doc: Arc<SvgDocument>, alt: Option<String>) -> Self {
        Self {
            id: WidgetId::next(),
            doc,
            alt,
            tint: SvgTint::default(),
            size: None,
            bounds: Rect::ZERO,
            cache: GeometryCache::new(),
            rasters: None,
            labels: None,
        }
    }
    /// Adds simple labels above all shapes. Supply a complete image description as well.
    #[must_use]
    pub fn with_labels(mut self, labels: crate::SvgLabels) -> Self {
        self.labels = Some(labels);
        self
    }
    /// Adds approved local pictures above shapes and below labels.
    #[must_use]
    pub fn with_rasters(mut self, rasters: crate::SvgRasterLayer) -> Self {
        self.rasters = Some(rasters);
        self
    }
    /// Selects the token that `currentColor` resolves to.
    #[must_use]
    pub fn with_tint(mut self, tint: SvgTint) -> Self {
        self.tint = tint;
        self
    }
    /// Overrides the natural size taken from the document.
    #[must_use]
    pub fn with_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }
    /// The accessible label, `None` for decorative images.
    #[must_use]
    pub fn alt(&self) -> Option<&str> {
        self.alt.as_deref()
    }
    /// The backing raster cache, for inspecting hit and miss counts.
    #[must_use]
    pub fn cache(&self) -> &GeometryCache {
        &self.cache
    }
    fn natural(&self) -> Size {
        self.size.unwrap_or_else(|| self.doc.size())
    }
}

impl Widget for Svg {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        let s = self.natural();
        // Shrink uniformly to fit tight constraints, keeping the aspect ratio.
        let fit = (c.max_width / s.width).min(c.max_height / s.height).min(1.);
        let fit = if fit.is_finite() { fit } else { 1. };
        c.constrain(Size::new(s.width * fit, s.height * fit))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let p = &ctx.theme.palette;
        let mut semantics = Semantics::new(AccessRole::Image);
        let label = match &self.alt {
            Some(alt) => {
                semantics = semantics.named(alt.clone());
                alt.clone()
            }
            None => {
                semantics = Semantics::new(AccessRole::Group);
                semantics.states.hidden = true;
                "Decorative image".to_string()
            }
        };
        LayoutNode::new(self.id, label, WidgetRole::Surface, r)
            .with_semantics(semantics)
            .with_contrast(self.tint.color(ctx.theme), p.bg, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let tint = self.tint.color(ctx.theme);
        let packed = u64::from(tint.r) << 24
            | u64::from(tint.g) << 16
            | u64::from(tint.b) << 8
            | u64::from(tint.a);
        let key = CacheKey::new(
            self.bounds.size(),
            (ctx.scale_factor * 10.).round() as u32,
            packed,
            0,
        );
        let local = Rect::from_origin_size(Point::ZERO, self.bounds.size());
        let geometry = self
            .cache
            .draw(key, |frame| self.doc.draw(frame, local, tint));
        geometry.paint(c, Point::new(self.bounds.x, self.bounds.y));
        if let Some(rasters) = &self.rasters {
            c.push_clip(self.bounds);
            rasters.draw(c, self.doc.view_transform(self.bounds));
            c.pop_clip();
        }
        if let Some(labels) = &self.labels {
            c.push_clip(self.bounds);
            labels.draw(c, self.doc.view_transform(self.bounds), ctx.theme, tint);
            c.pop_clip();
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
