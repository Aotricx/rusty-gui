//! Retained, demand-driven visibility and view transitions.
//!
//! Merge the response from a setter into the current event response so the
//! host schedules a frame. Layout uses window coordinates throughout, including
//! during a slide, so children see the same geometry for paint, input and IME.
use crate::{
    Animated, Canvas, ClipPolicy, Constraints, CornerRadii, Easing, Event, EventResponse,
    LayoutNode, OverlapPolicy, Pace, Pixmap, Point, Rect, Size, UiContext, Widget, WidgetId,
    WidgetRole, scene::ImageData,
};

struct Visibility {
    id: WidgetId,
    viewport: Rect,
    clipped: bool,
    /// The child holds a pointer press.
    pressed: bool,
    /// The child is following that press as a drag, so it needs real positions.
    dragged: bool,
    shown: bool,
    tween: Animated<f32>,
}

impl Visibility {
    fn new(shown: bool) -> Self {
        Self {
            id: WidgetId::next(),
            viewport: Rect::ZERO,
            clipped: false,
            pressed: false,
            dragged: false,
            shown,
            tween: Animated::new(fraction(shown), Pace::Normal, Easing::EaseInOutCubic),
        }
    }

    fn context<'a>(&self, ctx: &UiContext<'a>, child: WidgetId) -> UiContext<'a> {
        UiContext {
            focused: if ctx.is_focused(self.id) {
                Some(child)
            } else {
                ctx.focused
            },
            ..*ctx
        }
    }

    fn set(&mut self, shown: bool, ctx: &UiContext) -> EventResponse {
        let changed = self.shown != shown;
        let prior = self.tween.value();
        self.shown = shown;
        self.tween.set_target(fraction(shown), &ctx.theme.motion);
        EventResponse {
            needs_repaint: changed || prior != self.tween.value(),
            request_tick: self.tween.active(),
            ..EventResponse::IGNORED
        }
    }

    fn advance(&mut self, event: &Event, ctx: &UiContext) -> EventResponse {
        let dt = match event {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        let prior = self.tween.value();
        let request_tick = self.tween.advance(dt, &ctx.theme.motion);
        EventResponse {
            request_tick,
            needs_repaint: prior != self.tween.value(),
            ..EventResponse::IGNORED
        }
    }

    fn layout(
        &mut self,
        label: &str,
        child: &mut dyn Widget,
        viewport: Rect,
        bounds: Rect,
        ctx: &UiContext,
    ) -> LayoutNode {
        self.viewport = viewport;
        let mut node = LayoutNode::new(self.id, label, WidgetRole::Container, viewport);
        self.clipped = bounds != viewport;
        if self.clipped {
            node.clip_policy = ClipPolicy::ScrollViewport;
        }
        if self.shown || self.tween.active() {
            let ctx = self.context(ctx, child.id());
            node.children.push(child.layout(bounds, &ctx));
        }
        node
    }

    fn paint(&self, child: &dyn Widget, c: &mut Canvas, ctx: &UiContext, fade: bool) {
        let p = self.tween.value();
        if p == 0. || self.viewport.is_empty() {
            return;
        }
        let ctx = self.context(ctx, child.id());
        if p == 1. && !self.clipped {
            // At rest, preserve outer focus rings and elevation shadows.
            child.paint(c, &ctx);
            return;
        }
        c.push_clip(self.viewport);
        child.paint(c, &ctx);
        if fade {
            c.fill_rect(self.viewport, ctx.theme.palette.surface.with_alpha(1. - p));
        }
        c.pop_clip();
    }

    fn event(&mut self, child: &mut dyn Widget, event: &Event, ctx: &UiContext) -> EventResponse {
        let response = self.advance(event, ctx);
        if !self.shown {
            return response;
        }
        let ctx = self.context(ctx, child.id());
        let (viewport, pressed, dragged) = (self.viewport, self.pressed, self.dragged);
        let outside = |pos| !viewport.contains_half_open(pos);
        // A partially revealed child can extend beyond its viewport. Do not
        // activate the clipped portion. A release must still clear capture.
        let child_response = match *event {
            Event::PointerDown { pos, .. }
            | Event::MultiClick { pos, .. }
            | Event::ContextMenu { pos }
            | Event::Scroll { pos, .. }
            | Event::FileDrop { pos, .. }
                if outside(pos) && self.clipped =>
            {
                EventResponse::IGNORED
            }
            Event::PointerMove(pos) if !pressed && outside(pos) && self.clipped => {
                child.handle_event(&Event::PointerMove(Point::new(-1., -1.)), &ctx)
            }
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } if !dragged && outside(pos) && self.clipped => child.handle_event(
                &Event::PointerUp {
                    pos: Point::new(-1., -1.),
                    button,
                    modifiers,
                },
                &ctx,
            ),
            _ => child.handle_event(event, &ctx),
        };
        match event {
            Event::PointerDown { .. } => {
                self.pressed = child_response.handled;
                self.dragged = false;
            }
            Event::PointerMove(_) if self.pressed => self.dragged |= child_response.handled,
            Event::PointerUp { .. } | Event::FocusLost => {
                self.pressed = false;
                self.dragged = false;
            }
            _ => {}
        }
        response.merge(child_response)
    }
}

fn fraction(on: bool) -> f32 {
    if on { 1. } else { 0. }
}

macro_rules! visibility {
    ($name:ident) => {
        impl<W: Widget> $name<W> {
            /// Sets the initial visibility without playing an entrance.
            #[must_use]
            pub fn with_visible(mut self, visible: bool) -> Self {
                self.state.shown = visible;
                self.state.tween.snap_to(fraction(visible));
                self
            }
            /// Selects the duration token.
            #[must_use]
            pub fn pace(mut self, pace: Pace) -> Self {
                self.state.tween.set_pace(pace);
                self
            }
            /// Whether the child is targeted to be visible.
            pub fn is_visible(&self) -> bool {
                self.state.shown
            }
            /// Current reveal fraction.
            pub fn progress(&self) -> f32 {
                self.state.tween.value()
            }
            /// Starts or reverses the reveal, cancelling input as soon as hiding begins.
            pub fn set_visible(&mut self, visible: bool, ctx: &UiContext) -> EventResponse {
                let hiding = self.state.shown && !visible;
                let mut response = self.state.set(visible, ctx);
                if hiding {
                    let child_ctx = self.state.context(ctx, self.child.id());
                    self.child.handle_event(&Event::FocusLost, &child_ctx);
                    response.release_focus = child_ctx.is_focused(self.child.id());
                }
                response
            }
        }
        impl<W: Widget> Widget for $name<W> {
            fn id(&self) -> WidgetId {
                self.state.id
            }

            fn wants_tick(&self) -> bool {
                // A hidden child receives no ticks, so it cannot ask for them.
                self.state.tween.active() || (self.state.shown && self.child.wants_tick())
            }
            fn handle_accessibility_action(
                &mut self,
                target: WidgetId,
                action: &crate::AccessAction,
                ctx: &UiContext,
            ) -> EventResponse {
                if target == self.state.id {
                    return crate::widget::keyboard_action(self, target, action, ctx);
                }
                if !self.state.shown {
                    return EventResponse::IGNORED;
                }
                let ctx = self.state.context(ctx, self.child.id());
                self.child.handle_accessibility_action(target, action, &ctx)
            }
            fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
                self.desired_size(c, &self.state.context(ctx, self.child.id()))
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext) -> LayoutNode {
                self.state.tween.advance(0., &ctx.theme.motion);
                let (viewport, bounds) = self.geometry(r, ctx);
                self.state
                    .layout(stringify!($name), &mut self.child, viewport, bounds, ctx)
            }
            fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
                self.state.paint(&self.child, c, ctx, Self::FADE);
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
                self.state.event(&mut self.child, e, ctx)
            }
            fn ime_cursor_rect(&self, ctx: &UiContext) -> Option<Rect> {
                if !self.state.shown {
                    return None;
                }
                self.child
                    .ime_cursor_rect(&self.state.context(ctx, self.child.id()))?
                    .intersection(&self.state.viewport)
            }
        }
    };
}

/// Fades a child through the theme surface while retaining its layout space.
pub struct Fade<W> {
    /// Retained content.
    pub child: W,
    state: Visibility,
}
impl<W: Widget> Fade<W> {
    const FADE: bool = true;
    /// Starts with a fully visible child.
    pub fn new(child: W) -> Self {
        Self {
            child,
            state: Visibility::new(true),
        }
    }
    fn desired_size(&self, c: Constraints, ctx: &UiContext) -> Size {
        self.child.measure(c, ctx)
    }
    fn geometry(&self, r: Rect, _: &UiContext) -> (Rect, Rect) {
        (r, r)
    }
}
visibility!(Fade);

/// Direction of travel **on entrance**. Exit retraces the same path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideDirection {
    /// Enters from below.
    Up,
    /// Enters from above.
    Down,
    /// Enters from the right.
    Left,
    /// Enters from the left.
    Right,
}

/// Slides a child by one theme spacing step, clipping to its allocated viewport.
pub struct Slide<W> {
    /// Retained content.
    pub child: W,
    state: Visibility,
    direction: SlideDirection,
}
impl<W: Widget> Slide<W> {
    const FADE: bool = true;
    /// Starts at rest, with the requested entrance direction.
    pub fn new(child: W, direction: SlideDirection) -> Self {
        Self {
            child,
            direction,
            state: Visibility::new(true),
        }
    }
    fn desired_size(&self, c: Constraints, ctx: &UiContext) -> Size {
        self.child.measure(c, ctx)
    }
    fn geometry(&self, r: Rect, ctx: &UiContext) -> (Rect, Rect) {
        let mut bounds = r;
        let offset = (1. - self.progress()) * ctx.theme.spacing.s4;
        match self.direction {
            SlideDirection::Up => bounds.y += offset,
            SlideDirection::Down => bounds.y -= offset,
            SlideDirection::Left => bounds.x += offset,
            SlideDirection::Right => bounds.x -= offset,
        }
        (r, bounds)
    }
}
visibility!(Slide);

/// A vertical accordion. The child keeps its full intrinsic height while
/// the measured and visible height of the wrapper changes.
pub struct Collapse<W> {
    /// Retained content.
    pub child: W,
    state: Visibility,
}
impl<W: Widget> Collapse<W> {
    const FADE: bool = false;
    /// Starts expanded.
    pub fn new(child: W) -> Self {
        Self {
            child,
            state: Visibility::new(true),
        }
    }
    /// Sets the initial expansion without animation.
    #[must_use]
    pub fn with_expanded(self, expanded: bool) -> Self {
        self.with_visible(expanded)
    }
    /// Expands or collapses the panel.
    pub fn set_expanded(&mut self, expanded: bool, ctx: &UiContext) -> EventResponse {
        self.set_visible(expanded, ctx)
    }
    fn desired_size(&self, c: Constraints, ctx: &UiContext) -> Size {
        let mut size = self.child.measure(c, ctx);
        let progress = if ctx.theme.motion.reduced {
            fraction(self.is_visible())
        } else {
            self.progress()
        };
        size.height *= progress;
        c.constrain(size)
    }
    fn geometry(&self, r: Rect, ctx: &UiContext) -> (Rect, Rect) {
        let full = self
            .child
            .measure(
                Constraints {
                    min_width: r.width,
                    max_width: r.width,
                    min_height: 0.,
                    max_height: f32::INFINITY,
                },
                ctx,
            )
            .height;
        let height = if full.is_finite() { full } else { r.height };
        let bounds = Rect { height, ..r };
        let viewport = Rect {
            height: r.height.min(height * self.progress()),
            ..r
        };
        (viewport, bounds)
    }
}
visibility!(Collapse);

/// Blends two retained views. Only the destination receives input and IME.
/// The larger measured size is reserved throughout, avoiding layout shifts.
pub struct Crossfade<A, B> {
    /// View selected at progress zero.
    pub first: A,
    /// View selected at progress one.
    pub second: B,
    state: Visibility,
}

impl<A: Widget, B: Widget> Crossfade<A, B> {
    /// Starts on the first view.
    pub fn new(first: A, second: B) -> Self {
        Self {
            first,
            second,
            state: Visibility::new(false),
        }
    }
    /// Current contribution of the second view.
    pub fn progress(&self) -> f32 {
        self.state.tween.value()
    }
    /// Whether the second view is the current input destination.
    pub fn is_second(&self) -> bool {
        self.state.shown
    }
    /// Selects a view, preserving the current blend when reversed.
    pub fn set_second(&mut self, second: bool, ctx: &UiContext) -> EventResponse {
        if self.is_second() != second {
            let outgoing: &mut dyn Widget = if self.is_second() {
                &mut self.second
            } else {
                &mut self.first
            };
            outgoing.handle_event(&Event::FocusLost, &self.state.context(ctx, outgoing.id()));
        }
        self.state.set(second, ctx)
    }
    /// Switches to the other view.
    pub fn toggle(&mut self, ctx: &UiContext) -> EventResponse {
        self.set_second(!self.is_second(), ctx)
    }

    fn context<'a>(&self, second: bool, ctx: &UiContext<'a>) -> UiContext<'a> {
        let id = if second {
            self.second.id()
        } else {
            self.first.id()
        };
        if second == self.is_second() {
            self.state.context(ctx, id)
        } else {
            UiContext {
                focused: None,
                ..*ctx
            }
        }
    }
}

impl<A: Widget, B: Widget> Widget for Crossfade<A, B> {
    fn id(&self) -> WidgetId {
        self.state.id
    }

    fn wants_tick(&self) -> bool {
        let shown = if self.is_second() {
            self.second.wants_tick()
        } else {
            self.first.wants_tick()
        };
        self.state.tween.active() || shown
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext,
    ) -> EventResponse {
        if target == self.state.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        let second = self.is_second();
        let ctx = self.context(second, ctx);
        if second {
            self.second
                .handle_accessibility_action(target, action, &ctx)
        } else {
            self.first.handle_accessibility_action(target, action, &ctx)
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
        let a = self.first.measure(c, &self.context(false, ctx));
        let b = self.second.measure(c, &self.context(true, ctx));
        Size::new(a.width.max(b.width), a.height.max(b.height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext) -> LayoutNode {
        self.state.viewport = r;
        self.state.tween.advance(0., &ctx.theme.motion);
        let mut node = LayoutNode::new(self.id(), "Crossfade", WidgetRole::Container, r)
            .with_overlap_policy(OverlapPolicy::AllowIntentional);
        let a = self.first.layout(r, &self.context(false, ctx));
        let b = self.second.layout(r, &self.context(true, ctx));
        if !self.is_second() || self.state.tween.active() {
            node.children.push(a);
        }
        if self.is_second() || self.state.tween.active() {
            node.children.push(b);
        }
        node
    }
    fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
        let p = self.progress();
        let first = self.context(false, ctx);
        let second = self.context(true, ctx);
        if p == 0. {
            self.first.paint(c, &first);
            return;
        }
        if p == 1. {
            self.second.paint(c, &second);
            return;
        }
        let Some(clip) = self.state.viewport.intersection(&c.current_clip()) else {
            return;
        };
        c.push_clip(clip);
        self.first.paint(c, &first);
        // The incoming view is one composited layer. Fading each primitive
        // separately would show the outgoing view through its text and fills.
        let scale = ctx.scale_factor.clamp(1., 4.);
        let (origin, width, height) = layer_area(clip, scale);
        if let Some(len) = ImageData::byte_len(width, height) {
            let mut layer = Pixmap {
                width,
                height,
                scale_factor: scale,
                data: vec![0; len],
            };
            let mut canvas = layer.canvas_at(origin);
            canvas.push_clip(clip);
            canvas.fill_rect(clip, ctx.theme.palette.surface);
            self.second.paint(&mut canvas, &second);
            if let Some(image) = ImageData::new(width, height, layer.data).map(std::sync::Arc::new)
            {
                let mapping = Rect::new(
                    origin.x,
                    origin.y,
                    width as f32 / scale,
                    height as f32 / scale,
                );
                c.draw_shared_image(&image, mapping, clip, CornerRadii::ZERO, p);
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let response = self.state.advance(e, ctx);
        let second = self.is_second();
        let ctx = self.context(second, ctx);
        let child = if second {
            self.second.handle_event(e, &ctx)
        } else {
            self.first.handle_event(e, &ctx)
        };
        response.merge(child)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext) -> Option<Rect> {
        if self.is_second() {
            self.second.ime_cursor_rect(&self.context(true, ctx))
        } else {
            self.first.ime_cursor_rect(&self.context(false, ctx))
        }
    }
}

/// The top-left corner and pixel size of an offscreen layer covering only `clip`,
/// snapped outwards to device pixels.
fn layer_area(clip: Rect, scale: f32) -> (Point, u32, u32) {
    let (x, y) = ((clip.x * scale).floor(), (clip.y * scale).floor());
    (
        Point::new(x / scale, y / scale),
        ((clip.right() * scale).ceil() - x).max(0.) as u32,
        ((clip.bottom() * scale).ceil() - y).max(0.) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_covers_its_clip_not_the_window_above_and_left_of_it() {
        let (origin, width, height) = layer_area(Rect::new(600., 400., 40., 20.), 2.);
        assert_eq!((origin.x, origin.y, width, height), (600., 400., 80, 40));
        let (origin, width, height) = layer_area(Rect::new(10.25, 10.25, 4., 4.), 2.);
        assert_eq!((origin.x, origin.y, width, height), (10., 10., 9, 9));
    }
}
