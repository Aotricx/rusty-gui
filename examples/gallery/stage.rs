//! What the samples that do something share: widgets below each other, and a script.
use rusty_gui::{AccessAction, Router, input::RouteItem, prelude::*};

/// Widgets below each other, and the script that ties them together.
pub struct Stage<S> {
    id: WidgetId,
    pub parts: S,
    rects: Vec<Rect>,
    router: Router<usize>,
    play: fn(&mut S, f32) -> bool,
    runs: fn(&S) -> bool,
}
/// The widgets of a [`Stage`], in the order they are shown.
pub trait Parts {
    fn all(&self) -> Vec<&dyn Widget>;
    fn all_mut(&mut self) -> Vec<&mut dyn Widget>;
    /// The one that has something open above the others.
    fn front(&self) -> Option<usize> {
        None
    }
}
impl<S: Parts> Stage<S> {
    pub fn new(parts: S, play: fn(&mut S, f32) -> bool, runs: fn(&S) -> bool) -> Self {
        Self {
            id: WidgetId::next(),
            parts,
            rects: Vec::new(),
            router: Router::new(),
            play,
            runs,
        }
    }
    /// Runs the script once, so that a still picture shows something.
    #[allow(dead_code)]
    pub fn started(mut self) -> Self {
        (self.play)(&mut self.parts, 0.);
        self
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let all = self.parts.all();
        let front = self.parts.front();
        let focus = (front.as_ref().or(self.router.focused())).and_then(|i| all.get(*i));
        self.router.paint_ctx(self.id, focus.map(|w| w.id()), ctx)
    }
    fn after(&mut self, mut r: EventResponse, dt: f32) -> EventResponse {
        r.needs_repaint |= (self.play)(&mut self.parts, dt);
        r.request_tick |= self.wants_tick();
        r
    }
    fn sizes(&self, width: f32, ctx: &UiContext<'_>) -> Vec<Size> {
        let room = Constraints::loose(Size::new(width, f32::INFINITY));
        (self.parts.all().iter())
            .map(|w| w.measure(room, ctx))
            .collect()
    }
}
impl<S: Parts> Widget for Stage<S> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        (self.runs)(&self.parts) || self.parts.all().iter().any(|w| w.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let sizes = self.sizes(c.max_width, ctx);
        let gap = ctx.theme.spacing.s4 * sizes.len().saturating_sub(1) as f32;
        let wide = sizes.iter().fold(0_f32, |m, s| m.max(s.width));
        let high = sizes.iter().map(|s| s.height).sum::<f32>();
        c.constrain(Size::new(wide, high + gap))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut y = r.y;
        self.rects.clear();
        for size in self.sizes(r.width, ctx) {
            let x = r.x + (r.width - size.width) * 0.5;
            self.rects.push(Rect::new(x, y, size.width, size.height));
            y += size.height + ctx.theme.spacing.s4;
        }
        let child = self.child(ctx);
        let nodes = (self.parts.all_mut().into_iter().zip(&self.rects))
            .map(|(w, r)| w.layout(*r, &child))
            .collect();
        LayoutNode::new(self.id, "Stage", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        let all = self.parts.all();
        for w in &all {
            w.paint(c, &child);
        }
        if let Some(w) = self.parts.front().and_then(|i| all.get(i)) {
            w.paint(c, &child);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let dt = match e {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        if let (Some(i), false) = (self.parts.front(), matches!(e, Event::Tick { .. })) {
            let child = self.child(ctx);
            let r = (self.parts.all_mut().into_iter().nth(i))
                .map_or(EventResponse::IGNORED, |w| w.handle_event(e, &child));
            return self.after(r, dt);
        }
        let mut items: Vec<RouteItem<'_, usize>> = (self.parts.all_mut().into_iter())
            .zip(&self.rects)
            .enumerate()
            .map(|(i, (w, r))| RouteItem::leaf(i, *r, w))
            .collect();
        let r = self.router.route(self.id, &mut items, e, ctx);
        self.after(r, dt)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        let mut response = EventResponse::IGNORED;
        for (i, w) in self.parts.all_mut().into_iter().enumerate() {
            let r = w.handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.router.set_focused(Some(i));
                }
                response = r;
                break;
            }
        }
        self.after(response, 0.)
    }
}
