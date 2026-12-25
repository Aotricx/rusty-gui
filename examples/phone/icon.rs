//! The icons of the two apps, which `mobile/` builds in. Run with `--icon phone` or `--icon gallery`.
use rusty_gui::prelude::*;

/// A symbol on the color of the app. `size` is how much of the width the symbol takes, since a phone
/// of one kind cuts more off the edge than one of the other.
pub struct Icon {
    id: WidgetId,
    gallery: bool,
    size: f32,
    bounds: Rect,
}
impl Icon {
    pub fn new(gallery: bool, size: f32) -> Self {
        Self {
            id: WidgetId::next(),
            gallery,
            size,
            bounds: Rect::ZERO,
        }
    }
}
impl Widget for Icon {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Icon", WidgetRole::Surface, r)
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (p, r) = (&ctx.theme.palette, self.bounds);
        let (back, ink) = (p.accent, p.accent_text);
        c.fill_rect(r, back);
        let w = r.width * self.size;
        let at = |x: f32, y: f32, wide: f32, high: f32| {
            let (left, top) = (r.center().x - w * 0.5, r.center().y - w * 0.5);
            Rect::new(left + x * w, top + y * w, wide * w, high * w)
        };
        let round = |part: f32| CornerRadii::all(part * w);
        if self.gallery {
            c.fill_rounded_rect(at(0., 0., 0.46, 0.46), round(0.12), ink);
            c.fill_circle(at(0.54, 0., 0.46, 0.46).center(), 0.23 * w, ink);
            c.fill_rounded_rect(at(0., 0.62, 1., 0.3), round(0.15), ink);
            c.fill_circle(at(0.7, 0.62, 0.3, 0.3).center(), 0.1 * w, back);
            return;
        }
        // Something said, and an answer.
        let mut said = round(0.17);
        said.bottom_left = 0.04 * w;
        c.fill_rounded_rect(at(0., 0.06, 0.8, 0.5), said, ink);
        let mut answer = round(0.17);
        answer.bottom_right = 0.04 * w;
        c.fill_rounded_rect(at(0.28, 0.38, 0.8, 0.56).inflate(0.02 * w), answer, back);
        c.fill_rounded_rect(at(0.32, 0.44, 0.68, 0.48), answer, ink);
        for i in 0..3 {
            let dot = at(0.46 + 0.14 * i as f32, 0.63, 0.1, 0.1);
            c.fill_circle(dot.center(), 0.05 * w, back);
        }
    }
}
