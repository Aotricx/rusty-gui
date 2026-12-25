//! Stars to give and to read.
use crate::widgets::{Control, line_label};
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
};
use std::f32::consts::TAU;

/// A rating with stars, to give or only to read.
///
/// Point, tap or drag to choose, or use the arrow keys and the digits. Pressing the chosen star
/// again takes the rating back. Empty stars are hollow, so a rating does not depend on color.
///
/// ```
/// use rusty_gui::StarRating;
/// let mut stars = StarRating::new(4.).with_halves(true).with_note("128 reviews");
/// stars.set_value(4.3);
/// assert_eq!(stars.value(), 4.5);
/// ```
#[derive(Debug)]
pub struct StarRating {
    control: Control,
    value: f32,
    /// The value as it was set, before it was rounded.
    exact: f32,
    max: u8,
    halves: bool,
    read_only: bool,
    label: String,
    note: String,
    preview: Option<f32>,
    /// The value a press began with, to take it back when it ends on the same star.
    before: Option<f32>,
    changed: Option<f32>,
}
impl StarRating {
    /// Five stars, of which `value` are given.
    #[must_use]
    pub fn new(value: f32) -> Self {
        let mut stars = Self {
            control: Control::new(),
            value: 0.,
            exact: 0.,
            max: 5,
            halves: false,
            read_only: false,
            label: "Rating".into(),
            note: String::new(),
            preview: None,
            before: None,
            changed: None,
        };
        stars.set_value(value);
        stars
    }
    /// How many stars there are, one to ten.
    #[must_use]
    pub fn with_max(mut self, max: u8) -> Self {
        self.max = max.clamp(1, 10);
        self.set_value(self.exact);
        self
    }
    /// Whether half a star can be given.
    #[must_use]
    pub fn with_halves(mut self, halves: bool) -> Self {
        self.halves = halves;
        self.set_value(self.exact);
        self
    }
    /// Only shows the rating. It then takes any part of a star, such as 4.3.
    #[must_use]
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self.set_value(self.exact);
        self
    }
    /// What is rated, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Text behind the stars, such as how many people rated.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    /// The rating, zero when there is none.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
    /// Sets the rating, rounded to what can be given.
    pub fn set_value(&mut self, value: f32) {
        let value = if value.is_finite() { value } else { 0. };
        self.exact = value;
        let value = value.clamp(0., f32::from(self.max));
        self.value = if self.read_only {
            value
        } else {
            (value / self.step()).round() * self.step()
        };
    }
    /// The new rating, once after the person changed it.
    pub fn take_changed(&mut self) -> Option<f32> {
        self.changed.take()
    }
    fn step(&self) -> f32 {
        if self.halves { 0.5 } else { 1. }
    }
    fn give(&mut self, value: f32) {
        let before = self.value;
        self.set_value(value);
        if self.value != before {
            self.changed = Some(self.value);
        }
    }
    /// Side of a star and the way from one to the next. Together they fill the touch target.
    fn sizes(&self, ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        if self.read_only {
            (s.s4, s.s5)
        } else if ctx.compact {
            (s.s6, ctx.theme.control_heights.touch)
        } else {
            (s.s5, s.s6 + s.s0_5)
        }
    }
    fn at(&self, x: f32, ctx: &UiContext<'_>) -> f32 {
        let (_, pitch) = self.sizes(ctx);
        let stars = ((x - self.control.bounds.x) / pitch).clamp(0., f32::from(self.max));
        // Anywhere on a star gives that star.
        ((stars / self.step()).floor() + 1.).min(f32::from(self.max) / self.step()) * self.step()
    }
    fn text(&self) -> String {
        let value = (self.value * 10.).round() / 10.;
        format!("{value} of {} stars", self.max)
    }
}
/// A star with its points on a circle of radius `r`.
fn star(center: Point, r: f32) -> [Point; 10] {
    std::array::from_fn(|i| {
        let far = if i % 2 == 0 { r } else { r * 0.47 };
        let (sin, cos) = (TAU * i as f32 / 10.).sin_cos();
        Point::new(center.x + far * sin, center.y - far * cos)
    })
}
impl Widget for StarRating {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let (_, pitch) = self.sizes(ctx);
        let mut wide = pitch * f32::from(self.max);
        if !self.note.is_empty() {
            let size = t.type_scale.copy;
            wide += t.spacing.s2 + font::measure_text(&self.note, size, FontWeight::Regular).width;
        }
        let high = if self.read_only {
            t.spacing.s6
        } else {
            ctx.control_height()
        };
        c.constrain(Size::new(wide.ceil(), high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let p = &ctx.theme.palette;
        let semantics = if self.read_only {
            Semantics::new(AccessRole::Image).with_text_value(self.text())
        } else {
            Semantics::new(AccessRole::Slider)
                .with_role_description("rating")
                .with_value(AccessValue::Number {
                    now: f64::from(self.value),
                    min: 0.,
                    max: f64::from(self.max),
                    step: f64::from(self.step()),
                    text: Some(self.text()),
                })
                .disabled(self.control.disabled)
        };
        let semantics = semantics.named(&self.label).described(&self.note);
        LayoutNode::new(self.id(), "StarRating", WidgetRole::Control, r)
            .with_interactive(!self.read_only && !self.control.disabled)
            .with_contrast(p.muted, p.surface, false)
            .with_semantics(semantics)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.control.bounds;
        let (side, pitch) = self.sizes(ctx);
        let shown = self.preview.unwrap_or(self.value);
        let gold: Color = if self.control.disabled {
            p.muted
        } else {
            crate::data_color(t, 3)
        };
        for i in 0..self.max {
            let center = Point::new(r.x + (f32::from(i) + 0.5) * pitch, r.center().y);
            // The middle of a star is a little below the middle of its points.
            let center = Point::new(center.x, center.y + side * 0.03);
            let whole = star(center, side * 0.56);
            let part = (shown - f32::from(i)).clamp(0., 1.);
            if part < 1. {
                // Hollow: the outline as one star inside another.
                c.fill_polygon(&whole, p.field_edge);
                c.fill_polygon(&star(center, side * 0.56 - t.focus_width * 1.7), p.surface);
            }
            if part > 0. {
                let room = Rect::new(center.x - pitch * 0.5, r.y, pitch, r.height);
                let edge = center.x - side * 0.56 + side * 1.12 * part;
                let clipped = Rect::new(room.x, room.y, edge - room.x, room.height);
                if part < 1. {
                    c.push_clip(clipped);
                }
                c.fill_polygon(&whole, gold);
                if part < 1. {
                    c.pop_clip();
                }
            }
        }
        if !self.note.is_empty() {
            let x = r.x + pitch * f32::from(self.max) + t.spacing.s2;
            let row = Rect::new(x, r.y, (r.right() - x).max(0.), r.height);
            let size = t.type_scale.copy;
            let weight = FontWeight::Regular;
            line_label(c, row, &self.note, size, weight, p.muted, false);
        }
        if ctx.is_focus_visible(self.id()) {
            let round = CornerRadii::all(t.radii.control());
            self.control.focus_shape(c, ctx, round);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.read_only || self.control.disabled {
            return EventResponse::IGNORED;
        }
        let (_, pitch) = self.sizes(ctx);
        let mut stars = self.control.bounds;
        stars.width = pitch * f32::from(self.max);
        let (old, value) = (self.preview, self.value);
        let (mut r, _) = self.control.handle(e, ctx);
        match e {
            Event::PointerMove(pos) => {
                let over = stars.contains_half_open(*pos);
                self.preview = (over || self.before.is_some()).then(|| self.at(pos.x, ctx));
                r.cursor = over.then_some(CursorIcon::Pointer);
                r.handled |= self.before.is_some();
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if stars.contains_half_open(*pos) => {
                self.before = Some(self.value);
                self.preview = Some(self.at(pos.x, ctx));
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(before) = self.before.take() {
                    let to = self.at(pos.x, ctx);
                    self.give(if to == before { 0. } else { to });
                    self.preview = None;
                    r = EventResponse::HANDLED_REPAINT;
                }
            }
            Event::FocusLost => (self.preview, self.before) = (None, None),
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let to = match key {
                    Key::ArrowRight | Key::ArrowUp => value + self.step(),
                    Key::ArrowLeft | Key::ArrowDown => value - self.step(),
                    Key::Home | Key::Backspace | Key::Delete => 0.,
                    Key::End => f32::from(self.max),
                    Key::Character(d) if d.is_ascii_digit() => {
                        d.to_digit(10).map_or(0., |d| d as f32)
                    }
                    _ => return r,
                };
                self.give(to);
                self.preview = None;
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        r.needs_repaint |= old != self.preview;
        r
    }
}
impl StarRating {
    control_accessors!();
}
