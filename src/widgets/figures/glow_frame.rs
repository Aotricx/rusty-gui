//! A light that runs round the edge of whatever is being worked on.
use crate::{
    AccessAction, AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse,
    Insets, LayoutNode, LivePoliteness, Point, Rect, Semantics, Size, Theme, UiContext, Widget,
    WidgetId, WidgetRole, overlay::is_visible, scene::ImageData,
};
use std::{f32::consts::FRAC_PI_2, sync::Arc};

/// Once round the frame.
const ROUND_MS: f32 = 3_600.;
/// How much of the edge the tail covers, and its greatest length.
const TAIL: f32 = 0.36;
const LONGEST: f32 = 420.;
const HALO: u32 = 48;

/// A card, field or panel with a light that runs round its edge while something works on it.
///
/// Switch it with [`Self::set_active`]. The light fades in and out, and an idle frame is an
/// invisible one that costs nothing. A screen reader hears [`Self::with_status`]. With reduced
/// motion the whole edge shines and stands still.
///
/// ```
/// use rusty_gui::{Button, GlowFrame};
/// let mut card = GlowFrame::new(Button::new("Summarize")).with_status("Summarizing");
/// card.set_active(true);
/// assert!(card.is_active());
/// ```
#[derive(Debug)]
pub struct GlowFrame<W> {
    id: WidgetId,
    bounds: Rect,
    child: W,
    active: bool,
    shown: f32,
    at: f32,
    radius: Option<f32>,
    colors: Option<[Color; 2]>,
    status: String,
    motion: bool,
    visible: bool,
    halo: Option<(Color, Arc<ImageData>)>,
}
impl<W: Widget> GlowFrame<W> {
    /// Puts a frame around `child`. It does not shine yet.
    #[must_use]
    pub fn new(child: W) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            child,
            active: false,
            shown: 0.,
            at: 0.12,
            radius: None,
            colors: None,
            status: "Working".into(),
            motion: true,
            visible: true,
            halo: None,
        }
    }
    /// Sets the initial state.
    #[must_use]
    pub fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self.shown = f32::from(active);
        self
    }
    /// What a screen reader says while it shines, "Working" unless you say otherwise.
    #[must_use]
    pub fn with_status(mut self, status: impl Into<String>) -> Self {
        self.status = status.into();
        self
    }
    /// Says something else from now on, such as the next part of the work.
    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }
    /// The corners of the child, when they are not those of a card.
    #[must_use]
    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius.is_finite().then_some(radius.max(0.));
        self
    }
    /// The color of the light and of its tail instead of the accent and blue.
    #[must_use]
    pub fn with_colors(mut self, light: Color, tail: Color) -> Self {
        self.colors = Some([light, tail]);
        self
    }
    /// Begins or ends the shining.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }
    /// Whether it shines.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// The framed widget.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The framed widget, to change it.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    fn moves(&self) -> bool {
        self.motion && self.visible && (self.active || self.shown > 0.)
    }
    fn room(t: &Theme) -> f32 {
        t.spacing.s2
    }
    fn light(&self, t: &Theme) -> [Color; 2] {
        let colors = [t.palette.accent, crate::data_color(t, 0)];
        self.colors.unwrap_or(colors)
    }
}
fn length(r: Rect, radius: f32) -> f32 {
    let radius = radius.min(r.width * 0.5).min(r.height * 0.5);
    2. * (r.width + r.height) - 8. * radius + 4. * FRAC_PI_2 * radius
}
/// The point `part` of the way round `r`, clockwise from the top left.
fn along(r: Rect, radius: f32, part: f32) -> Point {
    let radius = radius.min(r.width * 0.5).min(r.height * 0.5);
    let bow = FRAC_PI_2 * radius;
    let (w, h) = (r.width - 2. * radius, r.height - 2. * radius);
    let mut d = part.rem_euclid(1.) * (2. * (w + h) + 4. * bow);
    // Each side, and the corner at its end: where the corner turns, and from which angle.
    let sides = [
        (
            w,
            Point::new(r.x + radius, r.y),
            (1., 0.),
            (r.right() - radius, r.y + radius),
        ),
        (
            h,
            Point::new(r.right(), r.y + radius),
            (0., 1.),
            (r.right() - radius, r.bottom() - radius),
        ),
        (
            w,
            Point::new(r.right() - radius, r.bottom()),
            (-1., 0.),
            (r.x + radius, r.bottom() - radius),
        ),
        (
            h,
            Point::new(r.x, r.bottom() - radius),
            (0., -1.),
            (r.x + radius, r.y + radius),
        ),
    ];
    for (i, (long, from, way, turn)) in sides.into_iter().enumerate() {
        if d <= long {
            return Point::new(from.x + way.0 * d, from.y + way.1 * d);
        }
        d -= long;
        if d <= bow {
            let angle = (i as f32 - 1.) * FRAC_PI_2 + d / radius.max(0.01);
            let (sin, cos) = angle.sin_cos();
            return Point::new(turn.0 + radius * cos, turn.1 + radius * sin);
        }
        d -= bow;
    }
    Point::new(r.x + radius, r.y)
}
/// Where the light is brightest, from the end of its tail to its head.
const PEAK: f32 = 0.8;
/// How bright the light is `k` of the way from its tail to its head: a long rise and a short,
/// soft fall, so that neither end is an edge.
fn bright(k: f32) -> f32 {
    let x = if k < PEAK {
        k / PEAK
    } else {
        (1. - k) / (1. - PEAK)
    };
    x * x * (3. - 2. * x)
}
/// A soft round light.
fn halo(color: Color) -> Option<Arc<ImageData>> {
    let mut rgba = Vec::with_capacity((HALO * HALO * 4) as usize);
    for y in 0..HALO {
        for x in 0..HALO {
            let to = |v: u32| (v as f32 + 0.5) / HALO as f32 * 2. - 1.;
            let near = (1. - to(x).hypot(to(y))).max(0.);
            let a = near * near * (3. - 2. * near) * 255.;
            rgba.extend([color.r, color.g, color.b, a as u8]);
        }
    }
    ImageData::new(HALO, HALO, rgba).map(Arc::new)
}
impl<W: Widget> Widget for GlowFrame<W> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.moves() || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.moves() {
            None
        } else {
            self.child.tick_interval_ms()
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let room = Self::room(ctx.theme) * 2.;
        let inner = Constraints {
            min_width: (c.min_width - room).max(0.),
            max_width: (c.max_width - room).max(0.),
            min_height: (c.min_height - room).max(0.),
            max_height: (c.max_height - room).max(0.),
        };
        let size = self.child.measure(inner, ctx);
        c.constrain(Size::new(size.width + room, size.height + room))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.visible = is_visible(r);
        self.motion = !ctx.theme.motion.reduced;
        let [light, _] = self.light(ctx.theme);
        if self.active && self.halo.as_ref().is_none_or(|h| h.0 != light) {
            self.halo = halo(light).map(|h| (light, h));
        }
        let inner = r.inset(Insets::all(Self::room(ctx.theme)));
        let child = self.child.layout(inner, ctx);
        let mut nodes = vec![child];
        let status = LayoutNode::new(
            self.id.derived(1),
            "GlowStatus",
            WidgetRole::Text,
            Rect::new(r.x, r.y, r.width, 0.),
        )
        .with_semantics(
            Semantics::new(AccessRole::Status)
                .named(&self.status)
                .live(LivePoliteness::Polite),
        );
        if self.active {
            nodes.push(status);
        }
        LayoutNode::new(self.id, "GlowFrame", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = if self.motion {
            self.shown
        } else {
            f32::from(self.active)
        };
        if seen <= 0. || self.bounds.is_empty() {
            self.child.paint(c, ctx);
            return;
        }
        let room = Self::room(t);
        let inner = self.bounds.inset(Insets::all(room));
        let radius = self.radius.unwrap_or(t.radii.xl);
        let [light, tail] = self.light(t);
        let all = length(inner, radius);
        let tail_part = TAIL.min(LONGEST / all.max(1.));
        // The light behind the child shows only where it reaches beyond the edge.
        if let Some((_, halo)) = self.halo.as_ref().filter(|_| self.motion) {
            c.push_clip(self.bounds);
            // Close enough together to be one ribbon, which ends where the frame does.
            let d = room * 1.15;
            let count = ((tail_part * all / (d * 0.55)) as usize).clamp(8, 72);
            for i in 1..=count {
                let k = i as f32 / count as f32;
                let at = along(inner, radius, self.at - tail_part * (1. - k));
                let place = Rect::new(at.x - d, at.y - d, d * 2., d * 2.);
                c.draw_shared_image(
                    halo,
                    place,
                    place,
                    CornerRadii::ZERO,
                    0.55 * bright(k) * seen,
                );
            }
            c.pop_clip();
        }
        self.child.paint(c, ctx);
        let thick = t.focus_width;
        if !self.motion {
            c.stroke_rounded_rect(inner, CornerRadii::all(radius), thick, light);
            return;
        }
        let ground = t.palette.border.with_alpha(1.);
        let thin = t.border_width().min(thick);
        // Short enough for round corners.
        let parts = ((tail_part * all / 4.) as usize).clamp(16, 120);
        for i in 1..=parts {
            let k = i as f32 / parts as f32;
            let near = bright(k);
            // As thin as the border at both ends, and always on its outer edge.
            let wide = thin + (thick - thin) * near.sqrt();
            let edge = inner.inset(Insets::all(wide * 0.5));
            let point = |k: f32| {
                let part = self.at - tail_part * (1. - k);
                along(edge, (radius - wide * 0.5).max(0.), part)
            };
            // Opaque, so that no joint shows: out of the border, from the tail to the light, and
            // back into the border.
            let ink = ground.mix(tail.mix(light, (k / PEAK).min(1.)), near);
            let from = point(k - 1. / parts as f32);
            c.draw_line(from, point(k), wide, ink.with_alpha(seen));
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = self.child.handle_event(e, ctx);
        self.motion = !ctx.theme.motion.reduced;
        let goal = f32::from(self.active);
        if !self.motion {
            r.needs_repaint |= self.shown != goal;
            self.shown = goal;
            return r;
        }
        if let Event::Tick { dt_ms } = e {
            if self.moves() && dt_ms.is_finite() && *dt_ms > 0. {
                let step = dt_ms / ctx.theme.motion.slow_ms.max(1.);
                self.shown = if self.active {
                    (self.shown + step).min(1.)
                } else {
                    (self.shown - step).max(0.)
                };
                self.at = (self.at + dt_ms.min(250.) / ROUND_MS).fract();
                r.needs_repaint = true;
            }
        }
        r.request_tick |= self.moves();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_round_is_closed_and_stays_on_the_edge() {
        let r = Rect::new(10., 20., 100., 60.);
        let mut before = along(r, 12., 0.);
        for i in 1..=400 {
            let now = along(r, 12., i as f32 / 400.);
            assert!((now.x - before.x).hypot(now.y - before.y) < 0.8, "{i}");
            assert!(now.x >= 9.99 && now.x <= 110.01 && now.y >= 19.99 && now.y <= 80.01);
            before = now;
        }
    }
}
