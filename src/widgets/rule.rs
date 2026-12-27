//! Horizontal/vertical divider rules and layout spacers.
use super::line_label;
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, LayoutNode,
    Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
    layout_engine::{Axis, Length, Limits, Sizing},
    untrusted::display_text,
};

/// A single physical pixel separator.
pub struct Rule {
    id: WidgetId,
    bounds: Rect,
    axis: Axis,
    label: String,
}
impl Rule {
    /// Creates a horizontal divider.
    pub fn horizontal() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            axis: Axis::Horizontal,
            label: String::new(),
        }
    }
    /// Writes a word in the middle of a horizontal line, as between the days of a conversation or
    /// between two ways to sign in.
    #[must_use]
    pub fn with_label(mut self, label: impl AsRef<str>) -> Self {
        self.label = display_text(label.as_ref()).into_owned();
        self
    }
    fn labelled(&self) -> bool {
        self.axis == Axis::Horizontal && !self.label.is_empty()
    }
    /// Creates a vertical divider.
    pub fn vertical() -> Self {
        Self {
            axis: Axis::Vertical,
            ..Self::horizontal()
        }
    }
}
impl Widget for Rule {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let hair = Length::Fixed(1. / c.scale_factor.max(1.));
        let size = if self.axis == Axis::Horizontal {
            let size = c.theme.type_scale.label;
            let high = if self.labelled() {
                Length::Fixed(font::line_height(size))
            } else {
                hair
            };
            Sizing::new(Length::Fill, high)
        } else {
            Sizing::new(hair, Length::Fill)
        };
        l.constrain(
            Limits::loose(Size::new(l.max_width, l.max_height)).resolve_sizing(size, Size::ZERO),
        )
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        if self.labelled() {
            let p = &c.theme.palette;
            return LayoutNode::new(self.id, self.label.as_str(), WidgetRole::Text, r)
                .with_semantics(Semantics::new(AccessRole::Separator).named(&self.label))
                .with_contrast(p.muted, p.bg, false);
        }
        LayoutNode::new(self.id, "Rule", WidgetRole::Surface, r)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let a = self.axis;
        let r = self.bounds;
        let scale = c.scale_factor.max(1.);
        let cross = a.cross_size(r.size());
        let hair = (1. / scale).min(cross);
        let start = a.cross_origin(r);
        let y = ((start + (cross - hair) * 0.5) * scale).round() / scale;
        let line = a.pack_rect(
            a.main_origin(r),
            y.clamp(start, start + (cross - hair)),
            a.main_size(r.size()),
            hair,
        );
        let t = c.theme;
        if self.labelled() {
            let (size, weight) = (t.type_scale.label, FontWeight::Medium);
            let words = font::measure_text(&self.label, size, weight).width;
            let side = ((r.width - words) * 0.5 - t.spacing.s3).max(0.);
            for x in [r.x, r.right() - side] {
                let part = Rect::new(x, line.y, side, line.height);
                canvas.fill_rounded_rect(part, CornerRadii::ZERO, t.palette.border_subtle);
            }
            line_label(canvas, r, &self.label, size, weight, t.palette.muted, true);
            return;
        }
        canvas.fill_rounded_rect(line, CornerRadii::ZERO, t.palette.border_subtle);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
/// Noninteractive layout space with independent width and height rules.
pub struct Space {
    id: WidgetId,
    sizing: Sizing,
}
impl Space {
    /// Uses explicit length rules.
    pub fn new(sizing: Sizing) -> Self {
        Self {
            id: WidgetId::next(),
            sizing,
        }
    }
    /// Requests a fixed logical size.
    pub fn fixed(width: f32, height: f32) -> Self {
        Self::new(Sizing::fixed(width, height))
    }
    /// Takes all available space.
    pub fn fill() -> Self {
        Self::new(Sizing::fill())
    }
}
impl Widget for Space {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, _: &UiContext<'_>) -> Size {
        l.constrain(
            Limits::loose(Size::new(l.max_width, l.max_height))
                .resolve_sizing(self.sizing, Size::ZERO),
        )
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id, "Space", WidgetRole::Container, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
