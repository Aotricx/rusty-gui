//! Calm transition widget respecting `theme.motion.reduced`.
use crate::{
    animation::{Easing, Pace, SpringlessTransition},
    core::Invalidation,
    error::LayoutError,
    event::{Event, EventResponse},
    geometry::{Constraints, CornerRadii, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::{UiContext, Widget, WidgetId},
};
use std::any::{Any, TypeId};

/// Animated progress fill with a moving, fading endpoint. Works as a classic
/// widget or as a persistent declarative [`Element`] via [`Self::element`].
pub struct Transition {
    id: WidgetId,
    bounds: Rect,
    tween: SpringlessTransition,
}
fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}
impl Transition {
    /// Initializes a settled fraction in the unit interval.
    pub fn new(progress: f32) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::default(),
            tween: SpringlessTransition::new(unit(progress), Pace::Normal, Easing::default()),
        }
    }
    /// Selects the duration, preserving any in-flight destination.
    #[must_use]
    pub fn pace(mut self, pace: Pace) -> Self {
        self.tween.set_pace(pace);
        self
    }
    /// Current normalized progress.
    pub fn progress(&self) -> f32 {
        self.tween.value()
    }
    /// Starts or redirects the transition.
    pub fn set_target(&mut self, target: f32, ctx: &UiContext) -> EventResponse {
        let prior = self.progress();
        self.tween.set_target(unit(target), &ctx.theme.motion);
        EventResponse {
            needs_repaint: prior != self.progress() || self.tween.active(),
            request_tick: self.tween.active(),
            ..EventResponse::IGNORED
        }
    }
    /// Creates a declarative progress widget that animates subsequent target changes.
    pub fn element<M: 'static>(target: f32, pace: Pace) -> Element<'static, M> {
        Element::new(Progress { target, pace })
    }
    fn paint_in(&self, r: Rect, c: &mut Canvas, ctx: &UiContext) {
        let theme = ctx.theme;
        let h = theme.spacing.s2.min(r.height).min(r.width);
        if h <= 0. {
            return;
        }
        let radius = CornerRadii::all(h / 2.);
        let bar = Rect::new(r.x, r.center().y - h / 2., r.width, h);
        c.fill_rounded_rect(bar, radius, theme.palette.border);
        let p = self.progress();
        let offset = (bar.width - h) * p;
        if p > 0. {
            c.fill_rounded_rect(
                Rect::new(bar.x, bar.y, h + offset, h),
                radius,
                theme.palette.accent,
            );
            c.fill_circle(
                Point::new(bar.x + h / 2. + offset, bar.center().y),
                h / 4.,
                theme.palette.accent_text.with_alpha(p),
            );
        }
    }
}
impl Widget for Transition {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.tween.active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
        c.constrain(Size::new(c.max_width, ctx.theme.spacing.s2))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext) -> LayoutNode {
        self.bounds = bounds;
        self.tween.advance(0., &ctx.theme.motion);
        LayoutNode::new(self.id, "Progress", WidgetRole::Surface, bounds)
    }
    fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
        self.paint_in(self.bounds, c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let active = self.tween.active();
        let dt = match e {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        let more = self.tween.advance(dt, &ctx.theme.motion);
        EventResponse {
            request_tick: more,
            needs_repaint: active && (dt > 0. || !more),
            ..EventResponse::IGNORED
        }
    }
}
struct Progress {
    target: f32,
    pace: Pace,
}
impl<M> DeclarativeWidget<M> for Progress {
    fn tag(&self) -> TypeId {
        TypeId::of::<Transition>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(Transition::new(self.target).pace(self.pace))
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let Some(widget) = t.state_mut::<Transition>() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: 0,
            });
        };
        widget.tween.set_pace(self.pace);
        let active = widget.set_target(self.target, ctx).request_tick;
        let size = widget.measure(c, ctx);
        t.request_tick(active);
        Ok(LayoutNode::new(
            t.id(),
            "Progress",
            WidgetRole::Surface,
            Rect::from_origin_size(Point::ZERO, size),
        ))
    }
    fn event(
        &self,
        t: &mut Tree,
        _: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        _: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        if let Some(widget) = t.state_mut::<Transition>() {
            let response = widget.handle_event(e, ctx);
            t.request_tick(response.request_tick);
            if response.needs_repaint {
                t.mark_dirty(Invalidation::PAINT);
            }
        }
        EventStatus::Ignored
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        if let Some(w) = t.state::<Transition>() {
            w.paint_in(l.bounds, c, ctx);
        }
    }
}
