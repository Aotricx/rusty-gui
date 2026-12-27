//! One number, typed or stepped.
use super::FieldFrame;
use crate::widgets::{Control, TextBox, copy_size, icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Insets, Key, LayoutNode, MouseButton, Rect, Semantics,
    Size, TextKind, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
    widget::keyboard_action,
};

/// How long a button is held before it goes on by itself, and how fast it goes then.
const HOLD_MS: f32 = 400.;
const AGAIN_MS: f32 = 80.;

/// One number, typed, or changed with two buttons and the arrow keys.
///
/// [`Self::value`] is always a number within the limits. While the person types something that is
/// none, or one beyond the limits, it stays the last good one. When they leave the field or press
/// Enter, the field shows the value it has. A decimal comma counts as a decimal point.
///
/// For a guess that is quicker to point at than to type there is [`Slider`](crate::Slider).
///
/// ```
/// use rusty_gui::prelude::*;
///
/// let days = shared(NumberField::new(1., 7., 5.).with_unit("days"));
/// let page = Column::new().push(FormRow::new("How often", days.clone()));
/// if let Some(days) = days.borrow_mut().take_changed() {
///     println!("{days} days a week");
/// }
/// # drop(page);
/// ```
#[derive(Debug)]
pub struct NumberField {
    id: WidgetId,
    field: TextBox,
    less: Control,
    more: Control,
    bounds: Rect,
    min: f64,
    max: f64,
    step: f64,
    decimals: Option<usize>,
    value: f64,
    /// The value as it was given, before it was rounded to the step.
    exact: f64,
    unit: String,
    label: String,
    /// How long a button is held down, counted anew from each step it made by itself.
    held: f32,
    /// Whether the button that is held went on by itself, so that letting go adds nothing.
    went: bool,
    changed: Option<f64>,
    submitted: bool,
}
impl NumberField {
    /// A number from `min` to `max` in whole steps. A limit may be infinite.
    #[must_use]
    pub fn new(min: f64, max: f64, value: f64) -> Self {
        let min = if min.is_nan() { f64::NEG_INFINITY } else { min };
        let mut field = Self {
            id: WidgetId::next(),
            field: TextBox::new(),
            less: Control::new(),
            more: Control::new(),
            bounds: Rect::ZERO,
            min,
            max: max.max(min),
            step: 1.,
            decimals: None,
            value: f64::NAN,
            exact: value,
            unit: String::new(),
            label: "Number".into(),
            held: 0.,
            went: false,
            changed: None,
            submitted: false,
        };
        field.set_value(value);
        field
    }
    /// How far a button or an arrow key goes. A number that is typed gets as many decimals as the
    /// step has: `0.5` allows 2.5, and with whole steps 2.5 becomes 3.
    #[must_use]
    pub fn with_step(mut self, step: f64) -> Self {
        if step.is_finite() && step > 0. {
            self.step = step;
        }
        self.restart();
        self
    }
    /// Always shows this many decimals, such as two for money. Without it only those that count.
    #[must_use]
    pub fn with_decimals(mut self, decimals: usize) -> Self {
        self.decimals = Some(decimals.min(9));
        self.restart();
        self
    }
    /// What is counted, behind the number: `"kg"`, `"days"`.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// What the number is, for a screen reader. A [`FormRow`](crate::FormRow) says it already.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Shows the number without letting the person change it.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }
    /// Turns input off or on.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.field.set_disabled(disabled);
        self.release();
    }
    /// The number, always within the limits.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }
    /// Sets the number, moved to the nearest one that is allowed. What the person is typing stays
    /// if it means the same number.
    pub fn set_value(&mut self, value: f64) {
        self.exact = value;
        let value = self.allowed(value);
        if value != self.value {
            self.value = value;
            self.show();
        }
    }
    /// Sets other limits, such as when another field changes what is possible.
    pub fn set_limits(&mut self, min: f64, max: f64) {
        self.min = if min.is_nan() { f64::NEG_INFINITY } else { min };
        self.max = max.max(self.min);
        self.set_value(self.value);
    }
    /// The new number, once after the person changed it.
    pub fn take_changed(&mut self) -> Option<f64> {
        self.changed.take()
    }
    /// Whether the person pressed Enter in the field since the last call.
    pub fn was_submitted(&mut self) -> bool {
        std::mem::take(&mut self.submitted)
    }

    fn precision(&self) -> usize {
        // The step as it is written has the decimals that count.
        let written = || (0..9).find(|&n| (tidy(self.step, n) - self.step).abs() < 1e-10);
        self.decimals.or_else(written).unwrap_or(9)
    }
    fn allowed(&self, value: f64) -> f64 {
        let value = if value.is_nan() { 0. } else { value };
        let value = tidy(value, self.precision()).clamp(self.min, self.max);
        // Never shows "inf" or "-0".
        value.clamp(f64::MIN, f64::MAX) + 0.
    }
    fn restart(&mut self) {
        self.value = self.allowed(self.exact);
        let whole = self.precision() == 0 && self.min >= 0.;
        // The keys of a phone for digits have no sign and no decimal point.
        self.field.set_kind(if whole {
            TextKind::Number
        } else {
            TextKind::Plain
        });
        self.show();
    }
    /// Writes the number into the field.
    fn show(&mut self) {
        let mut text = format!("{:.*}", self.precision(), self.value);
        if self.decimals.is_none() && text.contains('.') {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        if self.field.value() != text {
            self.field.set_value(text);
            self.field.set_caret(usize::MAX);
        }
        self.field.set_error(false);
    }
    /// The number that is typed, wherever it lies.
    fn typed(&self) -> Option<f64> {
        read(self.field.value(), &self.unit, self.precision())
    }
    fn take(&mut self, value: f64) {
        if value != self.value {
            self.value = value;
            self.changed = Some(value);
        }
    }
    /// What is typed becomes the number, or the last number comes back.
    fn settle(&mut self) {
        if let Some(value) = self.typed() {
            self.take(self.allowed(value));
        }
        self.show();
    }
    fn go(&mut self, steps: f64) {
        self.settle();
        let from = if self.min.is_finite() { self.min } else { 0. };
        let at = (self.value - from) / self.step;
        // From a number between two steps the way leads to the next one.
        let at = if steps > 0. {
            (at + 1e-9).floor()
        } else {
            (at - 1e-9).ceil()
        };
        self.take(self.allowed(from + (at + steps) * self.step));
        self.show();
    }
    fn release(&mut self) {
        self.less.reset();
        self.more.reset();
        self.held = 0.;
        self.went = false;
    }
    fn ends(&self) -> [bool; 2] {
        let off = self.field.is_disabled();
        [off || self.value <= self.min, off || self.value >= self.max]
    }
    /// The parts from left to right: the text, one button and the other.
    fn parts(&self, r: Rect, ctx: &UiContext<'_>) -> [Rect; 3] {
        let side = ctx.control_height().min(r.width / 3.);
        let gap = if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            0.
        };
        let more = Rect::new(r.right() - side, r.y, side, r.height);
        let less = Rect::new(more.x - gap - side, r.y, side, r.height);
        [Rect::new(r.x, r.y, less.x - r.x, r.height), less, more]
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.is_focused(self.id).then_some(self.field.id()),
            ..*ctx
        }
    }
    fn press(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (a, less) = self.less.handle(e, ctx);
        let (b, more) = self.more.handle(e, ctx);
        let mut response = a.merge(b);
        // On a phone the keyboard would come up for somebody who only wants one more.
        response.request_focus &= !ctx.compact;
        if (less || more) && !self.went {
            self.go(if more { 1. } else { -1. });
        }
        if !self.less.pressed && !self.more.pressed {
            self.held = 0.;
            self.went = false;
        }
        response.request_tick |= self.less.pressed || self.more.pressed;
        response
    }
    /// A button that is held goes on by itself.
    fn hold(&mut self, dt_ms: f32) -> EventResponse {
        let sign = match (self.less.pressed, self.more.pressed) {
            (true, _) if self.less.hovered => -1.,
            (_, true) if self.more.hovered => 1.,
            _ => return EventResponse::IGNORED,
        };
        self.held += dt_ms;
        let mut response = EventResponse {
            request_tick: true,
            ..EventResponse::IGNORED
        };
        if self.held >= if self.went { AGAIN_MS } else { HOLD_MS } {
            self.held = 0.;
            self.went = true;
            self.go(sign);
            response.needs_repaint = true;
        }
        response
    }
}
/// `value` with `decimals` places.
fn tidy(value: f64, decimals: usize) -> f64 {
    let scale = 10f64.powi(decimals as i32);
    let scaled = value * scale;
    // What is too large to have decimals stays as it is.
    if scaled.abs() < 9e15 {
        scaled.round() / scale
    } else {
        value
    }
}
/// The number in `text` as people write it: `1,5`, `1.000,50`, `−3`, `5 days`.
fn read(text: &str, unit: &str, decimals: usize) -> Option<f64> {
    let text = text.trim();
    let text = text.strip_suffix(unit).unwrap_or(text);
    let text: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\'')
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    let point = match (text.rfind('.'), text.rfind(',')) {
        (Some(dot), Some(comma)) => Some(dot.max(comma)),
        // A single comma before three digits is one of thousands, unless there are that many
        // decimals. So is every sign that comes twice.
        (None, Some(comma)) => {
            let thousands = text.len() - comma == 4 && decimals < 3;
            (!thousands && text.matches(',').count() == 1).then_some(comma)
        }
        (Some(dot), None) => (text.matches('.').count() == 1).then_some(dot),
        (None, None) => None,
    };
    let plain: String = text
        .char_indices()
        .filter_map(|(at, c)| match c {
            _ if Some(at) == point => Some('.'),
            '.' | ',' => None,
            c => Some(c),
        })
        .collect();
    // Rust reads "inf" and "1e9" as well.
    let digits = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+');
    if !plain.chars().all(digits) {
        return None;
    }
    plain.parse().ok()
}

impl Widget for NumberField {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let size = copy_size(ctx);
        let unit = if self.unit.is_empty() {
            0.
        } else {
            font::measure_text(&self.unit, size, FontWeight::Regular).width + s.s1_5
        };
        // Room for six digits, more when the number is longer.
        let text = font::measure_text(self.field.value(), size, FontWeight::Regular).width;
        let text =
            text.max(font::measure_text("000000", size, FontWeight::Regular).width) + unit + s.s6;
        let buttons = ctx.control_height() * 2.;
        c.constrain(Size::new(text + buttons + s.s4, ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let [text, less, more] = self.parts(r, ctx);
        self.less.bounds = less;
        self.more.bounds = more;
        let mut field = self.field.layout(text, &self.child(ctx));
        // The outer node is the field for a screen reader.
        if let Some(sem) = field.semantics.as_mut() {
            sem.states.hidden = true;
        }
        let p = &ctx.theme.palette;
        let off = self.ends();
        let button = |control: &Control, name: &str, off: bool| {
            LayoutNode::new(control.id, name, WidgetRole::Control, control.bounds)
                .with_semantics(Semantics::new(AccessRole::Button).disabled(off))
                .with_interactive(!off)
                .with_tab_index(-1)
                .with_contrast(p.muted, p.surface_sunken, true)
        };
        let children = vec![
            field,
            button(&self.less, "Decrease", off[0]),
            button(&self.more, "Increase", off[1]),
        ];
        let enabled = !self.field.is_disabled();
        LayoutNode::new(self.id, "NumberField", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::TextBox)
                    .named(&self.label)
                    .described(&self.unit)
                    .with_text_value(self.field.value())
                    .with_text_selection(self.field.selected_range())
                    .disabled(!enabled)
                    .with_actions(&[
                        AccessActionKind::Focus,
                        AccessActionKind::SetValue,
                        AccessActionKind::Increment,
                        AccessActionKind::Decrement,
                    ]),
            )
            .with_interactive(enabled)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let disabled = self.field.is_disabled();
        FieldFrame {
            id: self.id,
            hovered: self.field.is_hovered() || self.less.hovered || self.more.hovered,
            disabled,
            error: self.field.is_error(),
        }
        .paint(c, self.bounds, ctx);
        let text = self.field.text_rect();
        c.push_clip(text);
        self.field.paint(c, &self.child(ctx));
        c.pop_clip();
        let size = copy_size(ctx);
        let used = font::measure_text(self.field.value(), size, FontWeight::Regular).width + s.s1_5;
        if !self.unit.is_empty() && used < text.width {
            let place = text.inset(Insets {
                left: used,
                ..Insets::ZERO
            });
            line_label(
                c,
                place,
                &self.unit,
                size,
                FontWeight::Regular,
                p.muted,
                false,
            );
        }
        let radii = CornerRadii::all(t.radii.control());
        let off = self.ends();
        for (control, name, off) in [
            (&self.less, IconName::Minus, off[0]),
            (&self.more, IconName::Plus, off[1]),
        ] {
            if control.hovered && !off {
                c.fill_rounded_rect(
                    control.bounds.inset(Insets::all(s.s1)),
                    radii.inner(s.s1),
                    if control.pressed { p.press } else { p.hover },
                );
            }
            let ink = if off {
                p.border
            } else if control.hovered {
                p.text
            } else {
                p.muted
            };
            icon::symbol(c, icon::square(control.bounds, s.s4), name, ink, ctx);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let caret = self.field.ime_cursor_rect(&self.child(ctx))?;
        crate::input::note_editor(self.id);
        Some(caret)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.field.is_disabled() {
            return EventResponse::IGNORED;
        }
        let steps = if target == self.less.id { -1. } else { 1. };
        match action {
            AccessAction::Press if target == self.less.id || target == self.more.id => {
                self.go(steps);
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::SetValueNumber(value) if target == self.id && value.is_finite() => {
                self.take(self.allowed(*value));
                self.show();
                EventResponse::HANDLED_REPAINT
            }
            _ => keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let on_button = |s: &Self, pos: crate::Point| {
            s.bounds.contains_half_open(pos) && pos.x >= s.less.bounds.x
        };
        if self.field.is_disabled() {
            let over = matches!(e, Event::PointerMove(pos) if self.bounds.contains(*pos));
            return EventResponse {
                cursor: over.then_some(CursorIcon::NotAllowed),
                ..EventResponse::IGNORED
            };
        }
        match *e {
            Event::KeyDown {
                key: key @ (Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown),
                modifiers,
                ..
            } if ctx.is_focused(self.id)
                && self.field.composition().is_none()
                && !(modifiers.ctrl || modifiers.alt || modifiers.meta) =>
            {
                let far = modifiers.shift || matches!(key, Key::PageUp | Key::PageDown);
                let up = matches!(key, Key::ArrowUp | Key::PageUp);
                self.go(if up { 1. } else { -1. } * if far { 10. } else { 1. });
                return EventResponse::HANDLED_REPAINT;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if on_button(self, pos) => return self.press(e, ctx),
            Event::PointerUp { .. } if self.less.pressed || self.more.pressed => {
                return self.press(e, ctx);
            }
            _ => {}
        }
        let mut response = match *e {
            Event::Tick { dt_ms } => self.hold(dt_ms),
            Event::PointerMove(pos) => {
                let mut response = self.press(e, ctx);
                if on_button(self, pos) && !self.field.is_pressed() {
                    response.cursor = Some(CursorIcon::Pointer);
                }
                response
            }
            Event::FocusLost => {
                self.release();
                EventResponse::IGNORED
            }
            _ => EventResponse::IGNORED,
        };
        if matches!(e, Event::TextInput(_)) {
            crate::accessibility::text_edit::pass_on(self.id, self.field.id());
        }
        let before = self.field.revision();
        let cursor = response.cursor;
        response = response.merge(self.field.handle_event(e, &self.child(ctx)));
        response.cursor = cursor.or(response.cursor);
        if self.field.revision() != before {
            let typed = self.typed().map(|v| tidy(v, self.precision()));
            if let Some(value) = typed.filter(|v| (self.min..=self.max).contains(v)) {
                self.take(value);
            }
        }
        if self.field.was_submitted() {
            self.settle();
            self.submitted = true;
        }
        if matches!(e, Event::FocusLost) {
            self.settle();
            response.needs_repaint = true;
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn numbers_are_read_as_people_write_them() {
        for (text, decimals, wanted) in [
            ("12", 0, Some(12.)),
            ("1,5", 1, Some(1.5)),
            ("1,000", 0, Some(1000.)),
            ("1,000", 2, Some(1000.)),
            ("1.234,50", 2, Some(1234.5)),
            ("1,234.50", 2, Some(1234.5)),
            ("1 234 567", 0, Some(1_234_567.)),
            ("1.234.567", 0, Some(1_234_567.)),
            ("\u{2212}3", 0, Some(-3.)),
            ("5 days", 0, Some(5.)),
            ("", 0, None),
            ("-", 0, None),
            ("inf", 0, None),
            ("1e9", 0, None),
            ("five", 0, None),
        ] {
            assert_eq!(read(text, "days", decimals), wanted, "{text:?}");
        }
    }
}
