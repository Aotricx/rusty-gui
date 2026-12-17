//! Horizontal/vertical divider rules and layout spacers.
use crate::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, LayoutNode, Rect, Size, UiContext,
    Widget, WidgetId, WidgetRole,
    layout_engine::{Axis, Length, Limits, Sizing},
};

/// A single physical pixel separator.
pub struct Rule {
    id: WidgetId,
    bounds: Rect,
    axis: Axis,
}
impl Rule {
    /// Creates a horizontal divider.
    pub fn horizontal() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            axis: Axis::Horizontal,
        }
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
            Sizing::new(Length::Fill, hair)
        } else {
            Sizing::new(hair, Length::Fill)
        };
        l.constrain(
            Limits::loose(Size::new(l.max_width, l.max_height)).resolve_sizing(size, Size::ZERO),
        )
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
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
        canvas.fill_rounded_rect(line, CornerRadii::ZERO, c.theme.palette.border_subtle);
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
