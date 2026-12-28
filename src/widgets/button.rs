//! Action buttons with pointer cancellation and keyboard activation.
use super::{Control, caption, copy_size};
use crate::{
    AccessRole, Animated, Canvas, Color, Constraints, CornerRadii, Easing, Event, EventResponse,
    FontWeight, Insets, LayoutNode, Pace, Rect, Semantics, Size, Theme, UiContext, Widget,
    WidgetId, WidgetRole, font,
};

// A host replaces its tick request on every event, including pointer moves.
// Keep active transitions armed and repaint the last sample without another tick.
pub(super) fn animate(
    anim: &mut Animated<f32>,
    target: f32,
    event: &Event,
    ctx: &UiContext<'_>,
    instant: bool,
) -> EventResponse {
    let mut motion = ctx.theme.motion;
    motion.reduced |= instant;
    let before = anim.value();
    anim.set_target(target, &motion);
    if let Event::Tick { dt_ms } = event {
        anim.advance(*dt_ms, &motion);
    }
    EventResponse {
        needs_repaint: before != anim.value(),
        request_tick: anim.active(),
        ..EventResponse::IGNORED
    }
}

// Theme changes and programmatic setters can precede the next event.
pub(super) fn sample(anim: &Animated<f32>, target: f32, theme: &Theme) -> f32 {
    if theme.motion.reduced {
        target
    } else {
        anim.value()
    }
}

pub(super) fn fast_animation(value: f32) -> Animated<f32> {
    Animated::new(value, Pace::Fast, Easing::EaseInOutCubic)
}

pub(super) fn animate_hover(
    control: &Control,
    anim: &mut Animated<f32>,
    event: &Event,
    ctx: &UiContext<'_>,
) -> EventResponse {
    animate(
        anim,
        f32::from(control.hovered),
        event,
        ctx,
        control.disabled
            || control.pressed
            || matches!(event, Event::FocusLost | Event::KeyDown { .. }),
    )
}

/// Visual priority of an action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Main action in this view.
    Primary,
    /// Neutral bordered action.
    #[default]
    Secondary,
    /// Minimal chrome until hovered.
    Ghost,
    /// Destructive action with a status outline.
    Danger,
}

impl ButtonVariant {
    pub(super) fn fill(self, t: &Theme, hover: f32, down: bool, selected: bool) -> Color {
        let p = &t.palette;
        if self == Self::Primary {
            let fill = p
                .accent
                .mix(p.accent_scale.step(10), if down { 1. } else { hover });
            return if p.accent_text.contrast_ratio(fill) >= 4.5 {
                fill
            } else {
                p.accent
            };
        }
        if down {
            return p.press;
        }
        if selected {
            return p.selected.mix(p.hover, hover * 0.25);
        }
        if self == Self::Ghost {
            // Fade over the actual parent surface.
            return p.hover.with_alpha(hover);
        }
        // Some palettes share a step between raised controls and hover.
        let over = if p.surface_control == p.hover {
            p.hover.mix(p.press, 0.5)
        } else {
            p.hover
        };
        p.surface_control.mix(over, hover)
    }
}

/// Desktop button height. Compact layouts always use the touch target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    /// Small action.
    Sm,
    /// Standard action.
    #[default]
    Md,
    /// Large action.
    Lg,
}

/// A labeled button. Read [`Self::was_clicked`] to consume an activation.
#[derive(Debug)]
pub struct Button {
    control: Control,
    hover_anim: Animated<f32>,
    label: String,
    variant: ButtonVariant,
    size: ButtonSize,
    clicked: bool,
    round: bool,
}

impl Button {
    /// Creates a neutral medium button.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            hover_anim: fast_animation(0.),
            label: label.into(),
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            clicked: false,
            round: false,
        }
    }
    /// Chooses the action's emphasis.
    #[must_use]
    pub fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }
    /// Changes the emphasis of an existing button, e.g. to show a toggle's state.
    pub fn set_variant(&mut self, variant: ButtonVariant) {
        self.variant = variant;
    }
    /// Changes the visible words without losing focus, identity or a press that is under way.
    pub fn set_label(&mut self, label: &str) {
        label.clone_into(&mut self.label);
    }
    /// Force semicircular ends independently of the global corner style.
    #[must_use]
    pub fn with_round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }
    /// Chooses the desired desktop size.
    #[must_use]
    pub fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
    /// Returns and clears the pending activation flag.
    pub fn was_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }
    control_accessors!();

    fn colors(&self, ctx: &UiContext<'_>) -> (Color, Color, Option<Color>) {
        let p = &ctx.theme.palette;
        if self.is_disabled() {
            return (p.muted, p.bg, Some(p.border_subtle));
        }
        let active = self.is_pressed() && self.is_hovered();
        let bg = self.variant.fill(
            ctx.theme,
            sample(&self.hover_anim, f32::from(self.is_hovered()), ctx.theme),
            active,
            false,
        );
        let border = p.control_border(self.is_hovered());
        match self.variant {
            ButtonVariant::Primary => (
                p.accent_text,
                bg,
                self.is_hovered().then_some(p.accent_text),
            ),
            ButtonVariant::Ghost if !self.is_hovered() => (p.text, bg, None),
            ButtonVariant::Danger => (
                if p.danger.contrast_ratio(bg) >= 4.5 {
                    p.danger
                } else {
                    p.text
                },
                bg,
                Some(p.danger),
            ),
            _ => (p.text, bg, Some(border)),
        }
    }
}

impl Widget for Button {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let h = ctx.theme.control_heights;
        let height = if ctx.compact {
            h.touch
        } else {
            match self.size {
                ButtonSize::Sm => h.sm,
                ButtonSize::Md => h.md,
                ButtonSize::Lg => h.lg,
            }
        };
        let width = font::measure_text(&self.label, copy_size(ctx), FontWeight::Medium).width
            + ctx.theme.spacing.s3 * 2.;
        c.constrain(Size::new(width.max(height), height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let (ink, fill, _) = self.colors(ctx);
        LayoutNode::new(self.id(), &self.label, WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(&self.label)
                    .disabled(self.is_disabled()),
            )
            .with_interactive(!self.is_disabled())
            .with_contrast(ink, fill, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.control.visual(ctx);
        let t = ctx.theme;
        let radii = CornerRadii::all(if self.round {
            t.radii.pill
        } else {
            t.radii.control()
        });
        self.control.focus_shape(c, ctx, radii);
        let (ink, fill, border) = self.colors(ctx);
        if fill.a != 0 {
            c.fill_rounded_rect(r, radii, fill);
        }
        if let Some(color) = border {
            let width = if self.is_pressed() && self.is_hovered() {
                t.focus_width
            } else {
                t.border_width()
            };
            c.stroke_rounded_rect(r, radii, width, color);
        }
        caption(
            c,
            r.inset(Insets::symmetric(t.spacing.s2, 0.)),
            &self.label,
            copy_size(ctx),
            ink,
            true,
            t,
        );
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, clicked) = self.control.interact(event, ctx);
        self.clicked |= clicked;
        response.merge(animate_hover(
            &self.control,
            &mut self.hover_anim,
            event,
            ctx,
        ))
    }
}
