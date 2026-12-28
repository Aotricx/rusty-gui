//! Labeled choices with vector indicators and full-row hit targets.
use super::{
    Control,
    button::{animate, fast_animation},
    caption, copy_size,
};
use crate::{
    AccessRole, Animated, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Insets, LayoutNode, Point, Rect, Semantics, Size, Toggled, UiContext, Widget, WidgetId,
    WidgetRole, font,
    platform::{Haptic, haptic},
};

#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind {
    Check,
    Switch,
    Radio,
}

macro_rules! choice {
    ($name:ident,$kind:ident,$doc:literal $(, $slide:ident)?) => {
        #[doc=$doc]
        #[derive(Debug)]
        pub struct $name {
            control: Control,
            label: String,
            checked: bool,
            mixed: bool,
            trailing: bool,
            $($slide: Animated<f32>,)?
        }
        impl $name {
            /// Creates an inactive choice with the supplied label.
            #[must_use]
            pub fn new(label: impl Into<String>) -> Self {
                Self {
                    control: Control::new(),
                    label: label.into(),
                    checked: false,
                    mixed: false,
                    trailing: false,
                    $($slide: fast_animation(0.),)?
                }
            }
            control_accessors!();
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.control.id
            }
            fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
                let text = font::measure_text(&self.label, copy_size(ctx), FontWeight::Medium);
                let mut width = indicator_size(Kind::$kind, ctx).width;
                if !self.label.is_empty() {
                    width += ctx.theme.spacing.s2 * 3. + text.width;
                }
                c.constrain(Size::new(
                    width.max(ctx.control_height()),
                    ctx.control_height(),
                ))
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                self.control.bounds = r;
                let (fg, bg) = colors(&self.control, ctx);
                let role = match Kind::$kind {
                    Kind::Check => AccessRole::Checkbox,
                    Kind::Switch => AccessRole::Switch,
                    Kind::Radio => AccessRole::Radio,
                };
                let checked = if self.mixed {
                    Toggled::Mixed
                } else {
                    Toggled::from(self.checked)
                };
                LayoutNode::new(self.id(), &self.label, WidgetRole::Control, r)
                    .with_semantics(
                        Semantics::new(role)
                            .named(&self.label)
                            .checked(checked)
                            .disabled(self.is_disabled()),
                    )
                    .with_interactive(!self.is_disabled())
                    .with_contrast(fg, bg, false)
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let position = f32::from(self.checked || self.mixed);
                $(let position = super::button::sample(&self.$slide,position,ctx.theme);)?
                paint_choice(
                    c,
                    ctx,
                    &self.control,
                    Kind::$kind,
                    &self.label,
                    position,
                    (self.mixed, self.trailing),
                );
            }
            fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
                let (response, clicked) = self.control.handle(event, ctx);
                if clicked {
                    if Kind::$kind == Kind::Switch && matches!(event, Event::PointerUp { .. }) {
                        haptic(Haptic::Selection);
                    }
                    self.checked = Kind::$kind == Kind::Radio || self.mixed || !self.checked;
                    self.mixed = false;
                }
                $(let response = response.merge(animate(
                    &mut self.$slide,
                    f32::from(self.checked),
                    event,
                    ctx,
                    self.control.disabled || matches!(event, Event::KeyDown { .. } | Event::FocusLost),
                ));)?
                response
            }
            $(
                fn wants_tick(&self) -> bool {
                    self.$slide.value() != f32::from(self.checked)
                }
            )?
        }
    };
}
choice!(
    Checkbox,
    Check,
    "A tri-state checkbox. Activating a mixed checkbox checks it."
);
choice!(
    Switch,
    Switch,
    "An on/off switch with a sliding indicator.",
    slide
);
choice!(
    Radio,
    Radio,
    "A radio choice. Its container clears other choices when it is selected."
);

macro_rules! checked {
    ($name:ident $(, $slide:ident)?) => {
        impl $name {
            /// Sets the initial on/off state.
            #[must_use]
            pub fn with_checked(mut self, value: bool) -> Self {
                self.set_checked(value);
                $(self.$slide = fast_animation(f32::from(value));)?
                self
            }
            /// Sets a definite on/off state.
            pub fn set_checked(&mut self, value: bool) {
                self.checked = value;
                self.mixed = false;
            }
            /// Whether the choice is checked.
            #[must_use]
            pub fn is_checked(&self) -> bool {
                self.checked
            }
        }
    };
}
checked!(Checkbox);
checked!(Switch, slide);

impl Switch {
    /// Puts the words first and the switch at the far end, as in a list of settings.
    #[must_use]
    pub fn with_trailing(mut self) -> Self {
        self.trailing = true;
        self
    }
    /// Whether the switch is on, independent of the visual thumb position.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.is_checked()
    }
}

impl Checkbox {
    /// Sets the initial mixed state.
    #[must_use]
    pub fn with_indeterminate(mut self, value: bool) -> Self {
        self.set_indeterminate(value);
        self
    }
    /// Shows a dash in place of the stored checked state.
    pub fn set_indeterminate(&mut self, value: bool) {
        self.mixed = value;
    }
    /// Whether the mixed indicator is visible.
    #[must_use]
    pub fn is_indeterminate(&self) -> bool {
        self.mixed
    }
}
impl Radio {
    /// Sets initial selection.
    #[must_use]
    pub fn with_selected(mut self, value: bool) -> Self {
        self.set_selected(value);
        self
    }
    /// Updates selection from the owning group.
    pub fn set_selected(&mut self, value: bool) {
        self.checked = value;
    }
    /// Whether the inner dot is shown.
    #[must_use]
    pub fn is_selected(&self) -> bool {
        self.checked
    }
}

fn indicator_size(kind: Kind, ctx: &UiContext<'_>) -> Size {
    let h = ctx.theme.control_heights;
    let (d, wide) = if ctx.compact {
        (h.xs, h.touch)
    } else {
        (h.lg * 0.5, h.md)
    };
    Size::new(if kind == Kind::Switch { wide } else { d }, d)
}

fn colors(state: &Control, ctx: &UiContext<'_>) -> (crate::Color, crate::Color) {
    let p = &ctx.theme.palette;
    if state.disabled {
        (p.muted, p.bg)
    } else if state.pressed && state.hovered {
        (p.text, p.press)
    } else if state.hovered {
        (p.text, p.hover)
    } else {
        (p.text, p.surface)
    }
}

fn paint_choice(
    c: &mut Canvas<'_>,
    ctx: &UiContext<'_>,
    state: &Control,
    kind: Kind,
    text: &str,
    position: f32,
    (mixed, trailing): (bool, bool),
) {
    let t = ctx.theme;
    let p = &t.palette;
    let r = state.bounds;
    let inset = t.spacing.s0_5;
    let gap = t.spacing.s2;
    let (ink, bg) = colors(state, ctx);
    state.focus(c, ctx);
    if state.hovered && !state.disabled {
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.md), bg);
    }
    let size = indicator_size(kind, ctx);
    let x = if text.is_empty() {
        r.center().x - size.width * 0.5
    } else if trailing {
        r.right() - size.width - t.spacing.s0_5
    } else {
        r.x + gap
    };
    let mark = Rect::new(x, r.center().y - size.height * 0.5, size.width, size.height);
    let on = position >= 0.5;
    let selected = on && !state.disabled;
    let fill = if state.disabled {
        p.surface_sunken
    } else {
        p.surface_sunken.mix(p.accent, position)
    };
    let mut symbol = if selected { p.accent_text } else { p.muted };
    if kind == Kind::Switch && symbol.contrast_ratio(fill) < 3. {
        symbol = if p.text.contrast_ratio(fill) >= 3. {
            p.text
        } else {
            p.accent_text
        };
    }
    let edge = if selected && fill.contrast_ratio(bg) >= 3. {
        fill
    } else {
        p.muted
    };
    let radius = if kind == Kind::Check {
        t.radii.xs
    } else {
        size.height * 0.5
    };
    let radii = CornerRadii::all(radius);
    c.fill_rounded_rect(mark, radii, fill);
    c.stroke_rounded_rect(mark, radii, t.focus_width * 0.5, edge);
    match kind {
        Kind::Switch => {
            let inner = mark.inset(Insets::all(inset));
            let x = inner.x + (inner.width - inner.height) * position;
            c.fill_rounded_rect(
                Rect::new(x, inner.y, inner.height, inner.height),
                radii.inner(inset),
                symbol,
            );
        }
        Kind::Radio if on => c.fill_circle(mark.center(), mark.height * 0.25, symbol),
        Kind::Check if on => {
            let pt = |x, y| Point::new(mark.x + x * mark.width, mark.y + y * mark.height);
            if mixed {
                c.draw_line(pt(0.24, 0.5), pt(0.76, 0.5), t.focus_width, symbol);
            } else {
                let joint = pt(0.43, 0.71);
                c.draw_line(pt(0.22, 0.5), joint, t.focus_width, symbol);
                c.draw_line(joint, pt(0.8, 0.29), t.focus_width, symbol);
            }
        }
        _ => {}
    }
    let (start, end) = if trailing {
        (r.x, mark.x - gap)
    } else {
        (mark.right() + gap, r.right() - gap)
    };
    caption(
        c,
        Rect::new(start, r.y, end - start, r.height),
        text,
        copy_size(ctx),
        ink,
        false,
        t,
    );
}
