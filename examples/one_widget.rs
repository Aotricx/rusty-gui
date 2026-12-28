//! One widget of the gallery alone in a browser, to measure what it costs there. It is no page to
//! publish: `scripts/speed.sh` builds it and runs `tests/browser-speed.mjs`.
//!
//! The route is the name of a sample, such as `metronome`. Without one it says all names.
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
mod gallery;
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
#[path = "docs/shots.rs"]
mod shots;

#[cfg(target_arch = "wasm32")]
mod only {
    use super::{gallery::glance, shots};
    use rusty_gui::{
        AccessAction, Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, Size, Theme,
        UiContext, Widget, WidgetId, WidgetRole, platform::portable::PortableHost,
    };

    /// A widget at the top of the window, as high as it wants to be there.
    pub struct Only {
        id: WidgetId,
        names: String,
        widget: Option<Box<dyn Widget>>,
    }
    impl Only {
        fn new(name: &str) -> Self {
            let all = shots::widgets().into_iter().map(|(n, make)| {
                let make: Box<dyn Fn() -> Box<dyn Widget>> = Box::new(make);
                (n, make)
            });
            let cards = glance::samples().into_iter().map(|(n, make)| {
                let card: Box<dyn Fn() -> Box<dyn Widget>> =
                    Box::new(move || glance::Board::of(make));
                (n, card)
            });
            let mut names = Vec::new();
            let mut widget = None;
            for (n, make) in all.chain(cards) {
                if n == name {
                    widget = Some(make());
                }
                names.push(n);
            }
            Self {
                id: WidgetId::next(),
                names: names.join(" "),
                widget,
            }
        }
    }
    impl Widget for Only {
        fn id(&self) -> WidgetId {
            self.id
        }
        fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
            let widget = self.widget.as_ref();
            widget.map_or(Size::ZERO, |w| w.measure(c, ctx))
        }
        fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
            let Some(widget) = &mut self.widget else {
                return LayoutNode::new(self.id, self.names.as_str(), WidgetRole::Text, r);
            };
            let room = Constraints::loose(Size::new(r.width, f32::INFINITY));
            let size = widget.measure(room, ctx);
            let wide = if widget.fills_width() {
                r.width
            } else {
                size.width
            };
            let high = if size.height.is_finite() {
                size.height
            } else {
                r.height
            };
            let node = widget.layout(Rect::new(r.x, r.y, wide.min(r.width), high), ctx);
            LayoutNode::new(self.id, "Widget", WidgetRole::Container, r).with_children(vec![node])
        }
        fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
            if let Some(widget) = &self.widget {
                widget.paint(c, ctx);
            }
        }
        fn wants_tick(&self) -> bool {
            self.widget.as_ref().is_some_and(|w| w.wants_tick())
        }
        fn tick_interval_ms(&self) -> Option<f32> {
            self.widget.as_ref()?.tick_interval_ms()
        }
        fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
            let widget = self.widget.as_mut();
            widget.map_or(EventResponse::IGNORED, |w| w.handle_event(e, ctx))
        }
        fn handle_accessibility_action(
            &mut self,
            id: WidgetId,
            action: &AccessAction,
            ctx: &UiContext<'_>,
        ) -> EventResponse {
            let widget = self.widget.as_mut();
            widget.map_or(EventResponse::IGNORED, |w| {
                w.handle_accessibility_action(id, action, ctx)
            })
        }
    }
    pub fn create(dark: bool, reduced: bool, route: &str) -> PortableHost<Only> {
        let mut theme = if dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        };
        theme.motion.reduced = reduced;
        PortableHost::new(Only::new(route), theme)
    }
}
#[cfg(target_arch = "wasm32")]
rusty_gui::export_portable!(only::Only, only::create);
