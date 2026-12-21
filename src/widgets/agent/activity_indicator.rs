//! Calm busy indicators: dots, bars, pulse and ring.
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, LayoutNode,
    Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    widgets::{data_viz::arc, label},
};
use std::f32::consts::TAU;

/// Visual vocabulary of an [`ActivityIndicator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndicatorStyle {
    /// Three dots whose size ripples left to right.
    #[default]
    Dots,
    /// Four bars that rise and fall.
    Bars,
    /// A core with a soft expanding ring.
    Pulse,
    /// A short arc travelling around a track.
    Ring,
}

/// Indicator glyph size, resolved from spacing tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndicatorSize {
    /// 16 logical pixels.
    Sm,
    /// 24 logical pixels.
    #[default]
    Md,
    /// 32 logical pixels.
    Lg,
}
impl IndicatorSize {
    fn side(self, t: &Theme) -> f32 {
        match self {
            Self::Sm => t.spacing.s4,
            Self::Md => t.spacing.s6,
            Self::Lg => t.spacing.s8,
        }
    }
}

/// A passive busy indicator. Motion is opt-in ([`Self::with_animation`]), runs only while
/// active, requests frames only while it animates, and is fully static under reduced motion.
#[derive(Debug)]
pub struct ActivityIndicator {
    id: WidgetId,
    bounds: Rect,
    style: IndicatorStyle,
    size: IndicatorSize,
    text: Option<String>,
    active: bool,
    animated: bool,
    phase: f32,
    /// Whether the last layout found it moving.
    armed: bool,
}
impl ActivityIndicator {
    /// A busy indicator in the given style.
    #[must_use]
    pub fn new(style: IndicatorStyle) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            style,
            size: IndicatorSize::Md,
            text: None,
            active: true,
            animated: false,
            phase: 0.,
            armed: false,
        }
    }
    /// Chooses the glyph size.
    #[must_use]
    pub fn with_size(mut self, size: IndicatorSize) -> Self {
        self.size = size;
        self
    }
    /// Adds a caption such as `Thinking`; it doubles as the accessible name.
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
    /// Opts into ambient motion while active.
    #[must_use]
    pub fn with_animation(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }
    /// Starts or stops the busy state; stopped indicators render muted and static.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            self.phase = 0.;
        }
    }
    /// Whether the indicator reports busy.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// Current animation phase in `0.0..1.0`.
    #[must_use]
    pub fn phase(&self) -> f32 {
        self.phase
    }
    fn moving(&self, t: &Theme) -> bool {
        self.active && self.animated && !t.motion.reduced
    }
    fn caption(&self) -> &str {
        self.text.as_deref().unwrap_or("Working")
    }
    fn glyph(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let ink = if self.active { p.accent_ink } else { p.muted };
        let phase = if self.moving(t) {
            Some(self.phase)
        } else {
            None
        };
        let wave = |offset: f32| match phase {
            Some(ph) => 0.5 - 0.5 * (TAU * (ph - offset)).cos(),
            None => 1.,
        };
        let center = r.center();
        let side = r.width.min(r.height);
        match self.style {
            IndicatorStyle::Dots => {
                let dot = side * 0.16;
                let pitch = side * 0.34;
                for i in 0..3 {
                    let k = wave(i as f32 / 3.);
                    let radius = dot * (0.6 + 0.4 * k);
                    let x = center.x + (i as f32 - 1.) * pitch;
                    c.fill_circle(
                        Point::new(x, center.y),
                        radius,
                        p.surface.mix(ink, 0.45 + 0.55 * k),
                    );
                }
            }
            IndicatorStyle::Bars => {
                let w = side * 0.14;
                let pitch = side * 0.24;
                let still = [0.5, 0.9, 0.65, 0.4];
                for (i, base) in still.iter().enumerate() {
                    let k = match phase {
                        Some(_) => 0.3 + 0.7 * wave(i as f32 / 4.),
                        None => *base,
                    };
                    let h = side * 0.8 * k;
                    let x = center.x + (i as f32 - 1.5) * pitch - w * 0.5;
                    c.fill_rounded_rect(
                        Rect::new(x, center.y - h * 0.5, w, h),
                        CornerRadii::all(w * 0.5),
                        ink,
                    );
                }
            }
            IndicatorStyle::Pulse => {
                let core = side * 0.2;
                let expand = phase.unwrap_or(0.45);
                let ring_r = side * (0.25 + 0.25 * expand);
                let fade = match phase {
                    Some(ph) => 1. - ph,
                    None => 0.8,
                };
                c.stroke_rounded_rect(
                    Rect::new(
                        center.x - ring_r,
                        center.y - ring_r,
                        ring_r * 2.,
                        ring_r * 2.,
                    ),
                    CornerRadii::all(ring_r),
                    t.focus_width * 0.75,
                    p.surface.mix(ink, fade),
                );
                c.fill_circle(center, core, ink);
            }
            IndicatorStyle::Ring => {
                let w = t.focus_width;
                arc(c, r, w, 0., 1., p.border_subtle);
                match phase {
                    Some(ph) => arc(c, r, w, ph, 0.28, ink),
                    None => arc(c, r, w, 0., 0.28, ink),
                }
            }
        }
    }
    fn label_size(t: &Theme) -> f32 {
        t.type_scale.copy
    }
}
impl Widget for ActivityIndicator {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.armed && self.active
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let side = self.size.side(t);
        let text = self.text.as_ref().map_or(0., |s| {
            font::measure_text(s, Self::label_size(t), FontWeight::Medium).width + t.spacing.s2
        });
        c.constrain(Size::new(side + text, side.max(t.control_heights.xs)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.armed = self.moving(ctx.theme);
        let p = &ctx.theme.palette;
        let ink = if self.active { p.accent_ink } else { p.muted };
        LayoutNode::new(self.id, "ActivityIndicator", WidgetRole::Surface, r)
            .with_contrast(ink, p.surface, true)
            .with_semantics(
                Semantics::new(AccessRole::ProgressBar)
                    .named(self.caption())
                    .with_text_value(if self.active { "Busy" } else { "Idle" }),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.bounds;
        if r.is_empty() {
            return;
        }
        c.push_clip(r);
        let side = self.size.side(t).min(r.height).min(r.width);
        let glyph = Rect::new(r.x, r.center().y - side * 0.5, side, side);
        self.glyph(c, glyph, t);
        if let Some(text) = &self.text {
            let x = glyph.right() + t.spacing.s2;
            label(
                c,
                Rect::new(x, r.y, (r.right() - x).max(0.), r.height),
                text,
                Self::label_size(t),
                if self.active {
                    t.palette.text
                } else {
                    t.palette.muted
                },
                false,
            );
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.moving(ctx.theme) {
            return EventResponse::IGNORED;
        }
        let mut response = EventResponse {
            request_tick: true,
            ..EventResponse::IGNORED
        };
        if let Event::Tick { dt_ms } = e {
            let period = ctx.theme.motion.slow_ms * 5.;
            if dt_ms.is_finite() && *dt_ms > 0. && period > 0. {
                self.phase = (self.phase + dt_ms / period).fract();
                response.needs_repaint = true;
            }
        }
        response
    }
}
