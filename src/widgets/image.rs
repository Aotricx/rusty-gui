//! Image display widget supporting content-fit modes, opacity, and nested corner clipping.
use crate::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, LayoutNode, Rect, Size, UiContext,
    Widget, WidgetId, WidgetRole, scene::ImageData,
};
use std::sync::Arc;

/// How the source is centered and sized inside the image frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentFit {
    /// Preserve aspect ratio and show all pixels.
    #[default]
    Contain,
    /// Preserve aspect ratio and crop to cover the frame.
    Cover,
    /// Stretch independently along each axis.
    Fill,
    /// Like contain, without upscaling.
    ScaleDown,
    /// Use one logical pixel per source pixel, cropping any overflow.
    None,
}
impl ContentFit {
    /// Centered source mapping before clipping to the destination.
    pub fn bounds(self, size: Size, frame: Rect) -> Rect {
        if frame.is_empty() || size.width <= 0. || size.height <= 0. {
            return Rect::ZERO;
        }
        let x = frame.width / size.width;
        let y = frame.height / size.height;
        let scale = match self {
            Self::Fill => return frame,
            Self::Contain => x.min(y),
            Self::Cover => x.max(y),
            Self::ScaleDown => x.min(y).min(1.),
            Self::None => 1.,
        };
        let (w, h) = (size.width * scale, size.height * scale);
        Rect::new(frame.center().x - w * 0.5, frame.center().y - h * 0.5, w, h)
    }
}

/// Non-interactive image surface backed by shared RGBA pixels.
#[derive(Debug)]
pub struct Image {
    id: WidgetId,
    pub(super) data: Arc<ImageData>,
    pub(super) bounds: Rect,
    fit: ContentFit,
    opacity: f32,
    radii: Option<CornerRadii>,
    alt: Option<String>,
}
impl Image {
    /// Shows the full image at natural size, or smaller in the same shape where less room is.
    pub fn new(data: Arc<ImageData>) -> Self {
        Self {
            id: WidgetId::next(),
            data,
            bounds: Rect::ZERO,
            fit: ContentFit::default(),
            opacity: 1.,
            radii: None,
            alt: None,
        }
    }
    /// Selects the sizing and cropping policy.
    #[must_use]
    pub fn with_fit(mut self, fit: ContentFit) -> Self {
        self.fit = fit;
        self
    }
    /// Scales source alpha by a factor between zero and one.
    #[must_use]
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0., 1.);
        self
    }
    /// Overrides the default theme tile radii.
    #[must_use]
    pub fn with_radii(mut self, radii: CornerRadii) -> Self {
        self.radii = Some(radii);
        self
    }
    /// Supplies an accessible label, also displayed when the source is empty.
    #[must_use]
    pub fn with_alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }
    fn natural(&self) -> Size {
        Size::new(self.data.width() as f32, self.data.height() as f32)
    }
}
impl Widget for Image {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = self.natural();
        let border = 2. * ctx.theme.border_width();
        // Where it has to be smaller it keeps its shape, so that no empty frame is left around it.
        let fits = |room: f32, natural: f32| ((room - border).max(0.) / natural.max(1.)).min(1.);
        let scale = match self.fit {
            ContentFit::None => 1.,
            _ => fits(c.max_width, s.width).min(fits(c.max_height, s.height)),
        };
        c.constrain(Size::new(
            s.width * scale + border,
            s.height * scale + border,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let inner = r.inflate(-t.border_width());
        let mut node = LayoutNode::new(
            self.id,
            self.alt.as_deref().unwrap_or("Image"),
            WidgetRole::Surface,
            r,
        );
        if self.data.is_empty() {
            node = node.with_contrast(t.palette.text, t.palette.surface_sunken, false);
        }
        if let Some(visible) = inner.intersection(&self.fit.bounds(self.natural(), inner)) {
            node = node.with_content_bounds(visible);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let border = t.border_width();
        let radii = self.radii.unwrap_or(CornerRadii::all(t.radii.lg));
        let inner = self.bounds.inflate(-border);
        c.fill_rounded_rect(self.bounds, radii, t.palette.surface_sunken);
        if self.data.is_empty() {
            if let Some(alt) = &self.alt {
                super::label(
                    c,
                    inner.inflate(-t.spacing.s2),
                    alt,
                    t.type_scale.label,
                    t.palette.text,
                    true,
                );
            }
        } else {
            c.draw_shared_image(
                &self.data,
                self.fit.bounds(self.natural(), inner),
                inner,
                radii.inner(border),
                self.opacity,
            );
        }
        c.stroke_rounded_rect(self.bounds, radii, border, t.palette.border);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
