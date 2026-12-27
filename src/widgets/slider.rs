//! Stepped slider and passive progress indicator.
use super::{Control, data_viz::Fill};
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, Insets, Key, LayoutNode, MouseButton, Rect, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole,
    platform::{Haptic, haptic},
    widget::keyboard_action,
};

fn track<const VERTICAL: bool>(
    c: &mut Canvas<'_>,
    ctx: &UiContext<'_>,
    r: Rect,
    fraction: f32,
    color: Color,
) {
    let t = ctx.theme;
    let h = t.spacing.s2.min(if VERTICAL { r.width } else { r.height });
    let pill = if VERTICAL {
        Rect::new(r.center().x - h * 0.5, r.y, h, r.height)
    } else {
        Rect::new(r.x, r.center().y - h * 0.5, r.width, h)
    };
    let radii = CornerRadii::all(h * 0.5);
    c.fill_rounded_rect(pill, radii, t.palette.surface_sunken);
    let inset = t.border_width();
    c.stroke_rounded_rect(pill, radii, inset, t.palette.border);
    let mut fill = pill.inset(Insets::all(inset));
    if VERTICAL {
        fill.y += fill.height * (1. - fraction);
        fill.height *= fraction;
    } else {
        fill.width *= fraction;
    }
    if !fill.is_empty() {
        c.fill_rounded_rect(fill, radii.inner(inset), color);
    }
}

fn visible_on_track(color: Color, ctx: &UiContext<'_>) -> Color {
    let p = &ctx.theme.palette;
    if color.contrast_ratio(p.surface_sunken) >= 3. {
        color
    } else {
        p.text
    }
}

/// How far the thumb reaches around its place. A finger hides a small one.
pub(super) fn reach(ctx: &UiContext<'_>) -> f32 {
    ctx.theme.spacing.s2 * if ctx.compact { 1.5 } else { 1. }
}

/// The rail filled up to `fraction`, and the thumb.
pub(super) fn draw<const VERTICAL: bool>(
    c: &mut Canvas<'_>,
    ctx: &UiContext<'_>,
    rail: Rect,
    fraction: f32,
    [disabled, hot, held]: [bool; 3],
) {
    let t = ctx.theme;
    let p = &t.palette;
    let fill = if disabled { p.muted } else { p.accent };
    track::<VERTICAL>(c, ctx, rail, fraction, visible_on_track(fill, ctx));
    let radius = reach(ctx);
    let thumb = Rect::new(
        if VERTICAL {
            rail.center().x
        } else {
            rail.x + rail.width * fraction
        } - radius,
        if VERTICAL {
            rail.bottom() - rail.height * fraction
        } else {
            rail.center().y
        } - radius,
        radius * 2.,
        radius * 2.,
    );
    let radii = CornerRadii::all(t.radii.pill);
    if !disabled {
        c.draw_elevation_shadow(thumb, radii, 1, t.mode);
    }
    let bg = if disabled {
        p.bg
    } else if held {
        p.press
    } else {
        p.surface_raised
    };
    c.fill_rounded_rect(thumb, radii, bg);
    let weight = if hot { t.focus_width } else { t.border_width() };
    c.stroke_rounded_rect(thumb, radii, weight, if hot { p.text } else { p.muted });
}

/// A horizontal value control with drag capture and discrete keyboard steps.
pub type Slider = OrientedSlider<false>;

/// Shared slider implementation, parameterized by vertical orientation.
#[derive(Debug)]
pub struct OrientedSlider<const VERTICAL: bool> {
    control: Control,
    min: f32,
    max: f32,
    value: f32,
    step: f32,
    label: Option<String>,
    drag_start: Option<f32>,
    committed: Option<f32>,
}

impl<const VERTICAL: bool> OrientedSlider<VERTICAL> {
    /// Creates a slider with unit steps. A reversed range collapses at the minimum.
    #[must_use]
    pub fn new(min: f32, max: f32, value: f32) -> Self {
        let min = if min.is_finite() { min } else { 0. };
        let max = if (max - min).is_finite() {
            max.max(min)
        } else {
            min
        };
        Self {
            control: Control::new(),
            min,
            max,
            value: value.max(min).min(max),
            step: 1.,
            label: None,
            drag_start: None,
            committed: None,
        }
    }
    /// Sets the accessible name announced by assistive technology.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Sets the step size for pointer snapping and arrow navigation.
    #[must_use]
    pub fn with_step(mut self, step: f32) -> Self {
        if step.is_finite() && step > 0. {
            self.step = step;
        }
        self.set_value(self.value);
        self
    }
    /// Current value.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
    /// Snaps to the nearest step, allowing both endpoints.
    pub fn set_value(&mut self, v: f32) {
        self.value = if v >= self.max {
            self.max
        } else {
            let steps = ((v - self.min) / self.step).round();
            let snapped = (self.min + steps * self.step).max(self.min).min(self.max);
            if self.max - v < (v - snapped).abs() {
                self.max
            } else {
                snapped
            }
        };
    }
    /// Drains the last changed value from a completed drag, key step or assistive edit.
    /// Read after dispatch. Programmatic updates and cancelled drags do not commit.
    pub fn take_committed(&mut self) -> Option<f32> {
        self.committed.take()
    }
    fn commit_change(&mut self, previous: f32) {
        if previous != self.value {
            self.committed = Some(self.value);
        }
    }
    fn discrete(&mut self, next: f32) {
        let previous = self.value;
        self.set_value(next);
        self.commit_change(previous);
    }
    control_accessors!();

    fn rail(&self, ctx: &UiContext<'_>) -> Rect {
        self.control.bounds.inset(if VERTICAL {
            Insets::symmetric(0., reach(ctx))
        } else {
            Insets::symmetric(reach(ctx), 0.)
        })
    }
    fn update(&mut self, pos: crate::Point, ctx: &UiContext<'_>) {
        let rail = self.rail(ctx);
        let fraction = if VERTICAL {
            (rail.bottom() - pos.y) / rail.height.max(1.)
        } else {
            (pos.x - rail.x) / rail.width.max(1.)
        }
        .clamp(0., 1.);
        let before = self.value;
        self.set_value(self.min + fraction * (self.max - self.min));
        // The finger covers the thumb, so it feels an end, and the steps when they are few.
        let end = self.value == self.min || self.value == self.max;
        let few = self.max - self.min <= self.step * 20.;
        if self.value != before && (end || few) {
            haptic(Haptic::Selection);
        }
    }
}

impl<const VERTICAL: bool> Widget for OrientedSlider<VERTICAL> {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let len = ctx.theme.spacing.s8 * 6.;
        c.constrain(if VERTICAL {
            Size::new(ctx.control_height(), len)
        } else {
            Size::new(len, ctx.control_height())
        })
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let p = &ctx.theme.palette;
        let default = if VERTICAL { "VerticalSlider" } else { "Slider" };
        LayoutNode::new(self.id(), default, WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(self.label.as_deref().unwrap_or(default))
                    .with_range(
                        f64::from(self.value),
                        f64::from(self.min),
                        f64::from(self.max),
                        f64::from(self.step),
                    )
                    .disabled(self.is_disabled()),
            )
            .with_interactive(!self.is_disabled())
            .with_contrast(p.muted, p.surface, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.control.focus(c, ctx);
        let rail = self.rail(ctx);
        let fraction = if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.
        };
        let held = self.is_pressed();
        let hot = held || self.is_hovered();
        draw::<VERTICAL>(c, ctx, rail, fraction, [self.is_disabled(), hot, held]);
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.id() || self.is_disabled() {
            return EventResponse::IGNORED;
        }
        match action {
            AccessAction::SetValueNumber(v) if v.is_finite() => {
                self.discrete(*v as f32);
                EventResponse::HANDLED_REPAINT
            }
            _ => keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.is_disabled() {
            return EventResponse::IGNORED;
        }
        if let Event::KeyDown { key, .. } = event {
            if !ctx.is_focused(self.id()) {
                return EventResponse::IGNORED;
            }
            let next = match key {
                Key::ArrowLeft | Key::ArrowDown if self.value == self.max => {
                    // An unaligned maximum is an extra stop after the last full step.
                    let full_steps = ((self.max - self.min) / self.step).floor();
                    let last = self.min + full_steps * self.step;
                    if last < self.max {
                        last
                    } else {
                        self.max - self.step
                    }
                }
                Key::ArrowLeft | Key::ArrowDown => self.value - self.step,
                Key::ArrowRight | Key::ArrowUp => self.value + self.step,
                Key::PageUp => self.value + self.step * 10.,
                Key::PageDown => self.value - self.step * 10.,
                Key::Home => self.min,
                Key::End => self.max,
                _ => return EventResponse::IGNORED,
            };
            self.discrete(next);
            return EventResponse::HANDLED_REPAINT;
        }
        let dragging = self.is_pressed();
        if matches!(event, Event::FocusLost) {
            self.drag_start = None;
        }
        let (response, _) = self.control.handle(event, ctx);
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.is_pressed() => {
                self.drag_start = Some(self.value);
                self.update(*pos, ctx);
            }
            Event::PointerMove(pos)
            | Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if dragging => {
                // The touch host ends cancelled presses with a synthetic release at
                // OUTSIDE. A real mouse release beyond the rail still sets an endpoint.
                if matches!(event, Event::PointerUp { .. })
                    && *pos == crate::Point::new(-1., -1.)
                    && event
                        .pointer_info()
                        .is_some_and(|p| p.kind == crate::input::PointerKind::Touch)
                {
                    self.drag_start = None;
                    return EventResponse::HANDLED_REPAINT;
                }
                self.update(*pos, ctx);
                if matches!(event, Event::PointerUp { .. }) {
                    if let Some(start) = self.drag_start.take() {
                        self.commit_change(start);
                    }
                }
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        response
    }
}

/// Semantic fill of a progress bar.
#[derive(Debug, Clone, Copy, Default)]
pub enum ProgressTone {
    /// Live progress.
    #[default]
    Accent,
    /// Completed successfully.
    Success,
    /// Needs attention.
    Warning,
    /// Failed operation.
    Danger,
}

/// Non-interactive progress in the range zero to maximum.
#[derive(Debug)]
pub struct ProgressBar {
    id: WidgetId,
    bounds: Rect,
    value: Fill,
    max: f32,
    tone: ProgressTone,
    label: Option<String>,
}
impl ProgressBar {
    /// Creates a bar. Zero or invalid maximum displays an empty track.
    #[must_use]
    pub fn new(value: f32, max: f32) -> Self {
        let max = if max.is_finite() { max.max(0.) } else { 0. };
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            value: Fill::new(value.max(0.).min(max)),
            max,
            tone: ProgressTone::default(),
            label: None,
        }
    }
    /// Sets the accessible name describing what is progressing (`"Upload"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Chooses a semantic fill.
    #[must_use]
    pub fn with_tone(mut self, tone: ProgressTone) -> Self {
        self.tone = tone;
        self
    }
    /// Returns the clamped progress.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value.target
    }
    /// Sets progress within the configured range.
    pub fn set_value(&mut self, value: f32) {
        self.value.target = value.max(0.).min(self.max);
    }
    fn color(&self, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        visible_on_track(
            match self.tone {
                ProgressTone::Accent => p.accent,
                ProgressTone::Success => p.success,
                ProgressTone::Warning => p.warning,
                ProgressTone::Danger => p.danger,
            },
            ctx,
        )
    }
}
impl Widget for ProgressBar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(ctx.theme.spacing.s8 * 6., ctx.theme.spacing.s2))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Progress", WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::ProgressBar)
                    .named(self.label.as_deref().unwrap_or("Task progress"))
                    .with_value(AccessValue::Number {
                        now: f64::from(self.value.target),
                        min: 0.,
                        max: f64::from(self.max.max(f32::EPSILON)),
                        step: 0.,
                        text: Some(format!(
                            "{:.0}%",
                            self.value.target / self.max.max(f32::EPSILON) * 100.
                        )),
                    }),
            )
            .with_contrast(self.color(ctx), ctx.theme.palette.surface_sunken, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let fraction = if self.max > 0. {
            self.value.value(ctx.theme) / self.max
        } else {
            0.
        };
        track::<false>(c, ctx, self.bounds, fraction, self.color(ctx));
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.value.tick(event, ctx)
    }
    fn wants_tick(&self) -> bool {
        self.value.pending()
    }
}
