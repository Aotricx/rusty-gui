//! Drag to preview volume. The saved value changes once on release.
mod widget_demo;
use rusty_gui::prelude::*;

struct Volume {
    column: Column,
    slider: Shared<Slider>,
    caption: Shared<Text>,
    saved: f32,
}
impl Volume {
    fn new() -> Self {
        let slider = shared(Slider::new(0., 100., 65.).with_label("Volume"));
        let caption = shared(Text::new("Volume 65%   ·   Saved 65%"));
        Self {
            column: Column::new()
                .push(caption.clone())
                .push_sized(slider.clone(), Sizing::new(Length::Fill, Length::Shrink)),
            slider,
            caption,
            saved: 65.,
        }
    }
    fn update(&mut self, response: EventResponse) -> EventResponse {
        if response.handled {
            let mut slider = self.slider.borrow_mut();
            if let Some(v) = slider.take_committed() {
                self.saved = v;
            }
            self.caption.borrow_mut().set_text(format!(
                "Volume {}%   ·   Saved {}%",
                slider.value(),
                self.saved
            ));
        }
        response
    }
}
impl Widget for Volume {
    fn id(&self) -> WidgetId {
        self.column.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.column.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.column.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.column.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let r = self.column.handle_event(e, ctx);
        self.update(r)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &rusty_gui::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.column.handle_accessibility_action(id, a, ctx);
        self.update(r)
    }
}
fn main() -> Result<(), String> {
    widget_demo::show("Volume", 144, |_| Volume::new())
}
