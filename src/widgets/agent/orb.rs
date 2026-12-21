//! Agent presence orb driven by a conversational state and an audio level.
use super::kit::ink_on;
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    LayoutNode, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
    data_color, font, widgets::label,
};
use std::f32::consts::TAU;

/// What the agent is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbState {
    /// Waiting; the orb is still.
    #[default]
    Idle,
    /// Receiving the user's voice; the level drives ripples.
    Listening,
    /// Working on a reply; satellites orbit the core.
    Thinking,
    /// Talking; the core swells with the output level.
    Speaking,
}
impl OrbState {
    /// Short state word, also shown beneath the orb.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Listening => "Listening",
            Self::Thinking => "Thinking",
            Self::Speaking => "Speaking",
        }
    }
    fn animated(self) -> bool {
        self != Self::Idle
    }
    /// Data-color indices blended for the core; `None` means a neutral orb.
    fn hues(self) -> Option<(usize, usize)> {
        match self {
            Self::Idle => None,
            Self::Listening => Some((2, 5)),
            Self::Thinking => Some((6, 0)),
            Self::Speaking => Some((0, 4)),
        }
    }
}

/// Orb diameter in token multiples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbSize {
    /// 48 logical pixels.
    Sm,
    /// 96 logical pixels.
    #[default]
    Md,
    /// 160 logical pixels.
    Lg,
}
impl OrbSize {
    fn diameter(self, t: &Theme) -> f32 {
        match self {
            Self::Sm => t.spacing.s8 * 1.5,
            Self::Md => t.spacing.s8 * 3.,
            Self::Lg => t.spacing.s8 * 5.,
        }
    }
}

/// A vector-drawn presence orb. Under reduced motion it is a static disc with a state glyph;
/// the state label is always visible, so state never relies on motion or color alone.
#[derive(Debug)]
pub struct Orb {
    id: WidgetId,
    bounds: Rect,
    state: OrbState,
    size: OrbSize,
    level: f32,
    shown: f32,
    phase: f32,
    caption: bool,
    /// Whether the last layout had motion enabled.
    motion: bool,
}
impl Default for Orb {
    fn default() -> Self {
        Self::new()
    }
}
impl Orb {
    /// An idle medium orb with its state caption.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            state: OrbState::Idle,
            size: OrbSize::Md,
            level: 0.,
            shown: 0.,
            phase: 0.,
            caption: true,
            motion: false,
        }
    }
    /// Chooses the diameter.
    #[must_use]
    pub fn with_size(mut self, size: OrbSize) -> Self {
        self.size = size;
        self
    }
    /// Sets the initial state.
    #[must_use]
    pub fn with_state(mut self, state: OrbState) -> Self {
        self.state = state;
        self
    }
    /// Shows or hides the state caption beneath the orb.
    #[must_use]
    pub fn with_caption(mut self, caption: bool) -> Self {
        self.caption = caption;
        self
    }
    /// Changes the state.
    pub fn set_state(&mut self, state: OrbState) {
        self.state = state;
    }
    /// Current state.
    #[must_use]
    pub fn state(&self) -> OrbState {
        self.state
    }
    /// Feeds the audio level; values are clamped to `0.0..=1.0` and NaN counts as silence.
    pub fn set_level(&mut self, level: f32) {
        self.level = if level.is_nan() {
            0.
        } else {
            level.clamp(0., 1.)
        };
    }
    /// Requested audio level.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.level
    }
    /// Smoothed level currently drawn.
    #[must_use]
    pub fn displayed_level(&self) -> f32 {
        self.shown
    }
    fn moving(&self, t: &Theme) -> bool {
        self.state.animated() && !t.motion.reduced
    }
    fn caption_h(&self, t: &Theme) -> f32 {
        if self.caption {
            t.spacing.s2 + t.spacing.s5
        } else {
            0.
        }
    }
    fn disc(&self, t: &Theme) -> Rect {
        let d = self
            .size
            .diameter(t)
            .min(self.bounds.width)
            .min(self.bounds.height - self.caption_h(t));
        let d = d.max(0.);
        Rect::new(self.bounds.center().x - d * 0.5, self.bounds.y, d, d)
    }
    /// Layer colors from outer rim to inner highlight.
    fn layers(&self, t: &Theme) -> [Color; 5] {
        let p = &t.palette;
        let (a, b) = match self.state.hues() {
            Some((a, b)) => (data_color(t, a), data_color(t, b)),
            None => (p.border_strong, p.muted),
        };
        let mut out = [a; 5];
        for (k, slot) in out.iter_mut().enumerate() {
            *slot = a.mix(b, k as f32 / 4.);
        }
        out
    }
    fn glyph(&self, c: &mut Canvas<'_>, center: Point, side: f32, ink: Color, t: &Theme) {
        let w = (side * 0.1).max(t.focus_width);
        match self.state {
            OrbState::Idle => c.stroke_rounded_rect(
                Rect::new(
                    center.x - side * 0.3,
                    center.y - side * 0.3,
                    side * 0.6,
                    side * 0.6,
                ),
                CornerRadii::all(side * 0.3),
                w,
                ink,
            ),
            OrbState::Listening => {
                for (i, k) in [0.5_f32, 1., 0.5].iter().enumerate() {
                    let x = center.x + (i as f32 - 1.) * side * 0.3;
                    c.draw_line(
                        Point::new(x, center.y - side * 0.3 * k),
                        Point::new(x, center.y + side * 0.3 * k),
                        w,
                        ink,
                    );
                }
            }
            OrbState::Thinking => {
                for i in 0..3 {
                    let x = center.x + (i as f32 - 1.) * side * 0.3;
                    c.fill_circle(Point::new(x, center.y), w * 0.8, ink);
                }
            }
            OrbState::Speaking => {
                for (i, k) in [0.35_f32, 0.7, 1., 0.7, 0.35].iter().enumerate() {
                    let x = center.x + (i as f32 - 2.) * side * 0.2;
                    c.draw_line(
                        Point::new(x, center.y - side * 0.3 * k),
                        Point::new(x, center.y + side * 0.3 * k),
                        w,
                        ink,
                    );
                }
            }
        }
    }
}
impl Widget for Orb {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.motion && self.state.animated()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let d = self.size.diameter(t);
        let w = if self.caption {
            d.max(font::measure_text("Listening", t.type_scale.copy, FontWeight::Medium).width)
        } else {
            d
        };
        c.constrain(Size::new(w, d + self.caption_h(t)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        self.motion = !t.motion.reduced;
        let center_color = self.layers(t)[2];
        LayoutNode::new(self.id, "Orb", WidgetRole::Surface, r)
            .with_contrast(ink_on(center_color, t), center_color, true)
            .with_semantics(
                Semantics::new(AccessRole::Image)
                    .named(format!("Agent {}", self.state.label().to_lowercase())),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let disc = self.disc(t);
        if disc.is_empty() {
            return;
        }
        c.push_clip(self.bounds);
        let center = disc.center();
        let base = disc.width * 0.3;
        let live = self.moving(t);
        let level = if live { self.shown } else { 0. };
        let layers = self.layers(t);
        let phase = if live { self.phase } else { 0. };
        // Soft halo and listening ripples sit behind the core and fade into the surface.
        c.fill_circle(
            center,
            base * (1.3 + 0.3 * level),
            p.surface.mix(layers[0], 0.12),
        );
        c.fill_circle(
            center,
            base * (1.15 + 0.15 * level),
            p.surface.mix(layers[0], 0.22),
        );
        if live && self.state == OrbState::Listening {
            for k in 0..2 {
                let f = (phase + k as f32 * 0.5).fract();
                let r = base * (1.05 + 0.45 * f);
                c.stroke_rounded_rect(
                    Rect::new(center.x - r, center.y - r, r * 2., r * 2.),
                    CornerRadii::all(r),
                    t.focus_width * 0.75,
                    p.surface.mix(layers[1], (1. - f) * (0.35 + 0.65 * level)),
                );
            }
        }
        let swell = match self.state {
            OrbState::Speaking | OrbState::Listening => 1. + 0.14 * level,
            OrbState::Thinking if live => 1. + 0.03 * (TAU * phase).sin(),
            _ => 1.,
        };
        for (k, color) in layers.iter().enumerate() {
            let k = k as f32;
            let r = base * swell * (1. - k * 0.17);
            let shift = Point::new(center.x + base * 0.05 * k, center.y - base * 0.06 * k);
            c.fill_circle(shift, r, *color);
        }
        if live && self.state == OrbState::Thinking {
            for i in 0..3 {
                let a = TAU * (phase + i as f32 / 3.);
                let r = base * 1.38;
                c.fill_circle(
                    Point::new(center.x + r * a.cos(), center.y + r * a.sin()),
                    t.spacing.s1,
                    layers[1],
                );
            }
        }
        let ink = ink_on(layers[2], t);
        self.glyph(c, center, base * 1.1, ink, t);
        if self.caption {
            let r = Rect::new(
                self.bounds.x,
                disc.bottom() + t.spacing.s2,
                self.bounds.width,
                t.spacing.s5,
            );
            label(c, r, self.state.label(), t.type_scale.copy, p.text, true);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let t = ctx.theme;
        if !self.moving(t) {
            // A static orb settles instantly and never asks for frames.
            let changed = self.shown != 0.;
            self.shown = 0.;
            return EventResponse {
                needs_repaint: changed,
                ..EventResponse::IGNORED
            };
        }
        let mut r = EventResponse {
            request_tick: true,
            ..EventResponse::IGNORED
        };
        if let Event::Tick { dt_ms } = e {
            if dt_ms.is_finite() && *dt_ms > 0. {
                let k = (dt_ms / t.motion.fast_ms.max(1.)).clamp(0., 1.);
                self.shown += (self.level - self.shown) * k;
                let period = match self.state {
                    OrbState::Thinking => t.motion.slow_ms * 8.,
                    _ => t.motion.slow_ms * 6.,
                };
                self.phase = (self.phase + dt_ms / period).fract();
                r.needs_repaint = true;
            }
        }
        r
    }
}
