//! A number whose digits roll to every new value.
use super::write_number;
use crate::{
    AccessRole, Canvas, Color, Constraints, Event, EventResponse, FontWeight, LayoutNode,
    LivePoliteness, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
    font, overlay::is_visible,
};

/// The most digits a number may have, with those after the point.
const PLACES: usize = 24;
const DIGITS: &str = "0123456789";

/// How large a number is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberSize {
    /// Like the text around it.
    Copy,
    /// Like a heading.
    Heading,
    /// The largest text of the theme.
    #[default]
    Display,
    /// Twice the largest text, for the one number of a page.
    Hero,
}
impl NumberSize {
    fn px(self, t: &Theme) -> f32 {
        match self {
            Self::Copy => t.type_scale.copy,
            Self::Heading => t.type_scale.heading,
            Self::Display => t.type_scale.display,
            Self::Hero => t.type_scale.display * 2.,
        }
    }
}

/// A number that rolls to its new value, digit by digit like the counter of a gas pump.
///
/// Every digit takes the shorter way in the direction the number moves, and only digits that
/// change move at all. A number that stands still asks for no frames. With reduced motion the
/// new number is simply there. One that is wider than its place is written smaller.
///
/// ```
/// use rusty_gui::AnimatedNumber;
/// let mut revenue = AnimatedNumber::new(1_204.5)
///     .with_decimals(2)
///     .with_prefix("$")
///     .with_label("Revenue");
/// revenue.set_value(1_310.25);
/// assert_eq!(revenue.text(), "$1,310.25");
/// ```
#[derive(Debug)]
pub struct AnimatedNumber {
    id: WidgetId,
    bounds: Rect,
    value: f64,
    decimals: usize,
    prefix: String,
    suffix: String,
    signs: [char; 2],
    size: NumberSize,
    weight: FontWeight,
    label: Option<String>,
    live: bool,
    text: String,
    /// Where the wheel of each place stands, counted from the last digit, and where it goes.
    /// Whole turns are kept, so 9 to 0 is one step up.
    wheels: [(f32, f32); PLACES],
    places: usize,
    /// How much of the first digits can be seen that a longer number brought along.
    grown: f32,
    old_places: usize,
    motion: bool,
    visible: bool,
    /// How much smaller it is written to fit its place, one when it is not.
    fit: f32,
}
impl AnimatedNumber {
    /// Shows `value` without decimals. A value that is not finite counts as zero.
    #[must_use]
    pub fn new(value: f64) -> Self {
        let mut number = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            value: finite(value),
            decimals: 0,
            prefix: String::new(),
            suffix: String::new(),
            signs: [',', '.'],
            size: NumberSize::default(),
            weight: FontWeight::SemiBold,
            label: None,
            live: false,
            text: String::new(),
            wheels: [(0., 0.); PLACES],
            places: 0,
            grown: 1.,
            old_places: 0,
            motion: true,
            visible: true,
            fit: 1.,
        };
        number.arrive();
        number
    }
    /// How many digits stand after the point, up to six.
    #[must_use]
    pub fn with_decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(6);
        self.arrive();
        self
    }
    /// Text before the number, such as a currency.
    #[must_use]
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self.arrive();
        self
    }
    /// Text after the number, such as a unit.
    #[must_use]
    pub fn with_suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = suffix.into();
        self.arrive();
        self
    }
    /// The sign between groups of three digits and the one before the decimals, `,` and `.`
    /// unless you say otherwise.
    #[must_use]
    pub fn with_separators(mut self, group: char, point: char) -> Self {
        self.signs = [group, point];
        self.arrive();
        self
    }
    /// How large it is written.
    #[must_use]
    pub fn with_size(mut self, size: NumberSize) -> Self {
        self.size = size;
        self
    }
    /// How heavy it is written.
    #[must_use]
    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }
    /// What the number counts, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Whether a screen reader reads out every new value. Leave it off for a number that
    /// changes all the time.
    #[must_use]
    pub fn with_announcements(mut self, live: bool) -> Self {
        self.live = live;
        self
    }
    /// The value it shows or rolls to.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }
    /// The number as it is written.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Rolls to `value`.
    pub fn set_value(&mut self, value: f64) {
        let value = finite(value);
        if value == self.value {
            return;
        }
        let up = value > self.value;
        self.value = value;
        let before = self.places;
        self.write();
        for (i, digit) in digits(&self.text).take(PLACES).enumerate() {
            let (now, to) = &mut self.wheels[i];
            if i >= before {
                *now = 0.;
                *to = 0.;
            }
            let step = (digit - to.rem_euclid(10.)).rem_euclid(10.);
            *to += if up || step == 0. { step } else { step - 10. };
            // A wheel never has to turn more than twice, however fast the values come.
            *now = now.clamp(*to - 20., *to + 20.);
        }
        if self.places > before {
            self.old_places = before;
            self.grown = 0.;
        }
        if !self.motion {
            self.arrive();
        }
    }
    fn write(&mut self) {
        let number = write_number(self.value, self.decimals, self.signs);
        self.text.clear();
        // The minus stands before a currency: −$12, not $−12.
        let (sign, number) = match number.strip_prefix('\u{2212}') {
            Some(rest) => ("\u{2212}", rest),
            None => ("", number.as_str()),
        };
        for part in [sign, &self.prefix, number, &self.suffix] {
            self.text.push_str(part);
        }
        self.places = digits(&self.text).count().min(PLACES);
    }
    /// Puts every wheel where it belongs, without the way there.
    fn arrive(&mut self) {
        self.write();
        for (i, digit) in digits(&self.text).take(PLACES).enumerate() {
            self.wheels[i] = (digit, digit);
        }
        self.grown = 1.;
    }
    fn is_active(&self) -> bool {
        self.motion
            && self.visible
            && (self.grown < 1. || self.wheels[..self.places].iter().any(|(a, b)| a != b))
    }
    fn width(&self, size: f32) -> f32 {
        let digit = self.digit(size);
        let mut buffer = [0; 4];
        (self.text.chars())
            .map(|c| match c.is_ascii_digit() {
                true => digit,
                false => font::measure_text(c.encode_utf8(&mut buffer), size, self.weight).width,
            })
            .sum::<f32>()
            .ceil()
    }
    /// Every digit takes the room of the widest one, so that nothing beside it moves.
    fn digit(&self, size: f32) -> f32 {
        ["0", "4", "8"]
            .map(|d| font::measure_text(d, size, self.weight).width)
            .into_iter()
            .fold(0., f32::max)
    }
}
fn finite(value: f64) -> f64 {
    if value.is_finite() {
        // Beyond this a number has more digits than it knows.
        value.clamp(-9e15, 9e15)
    } else {
        0.
    }
}
/// The digits of a text from the last to the first.
fn digits(text: &str) -> impl Iterator<Item = f32> + '_ {
    let digits = text.bytes().rev().filter(u8::is_ascii_digit);
    digits.map(|b| f32::from(b - b'0'))
}
impl Widget for AnimatedNumber {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let size = self.size.px(ctx.theme);
        c.constrain(Size::new(self.width(size), font::line_height(size)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        // Smaller in a narrow place. With digits cut off it would be another number.
        let size = self.size.px(ctx.theme);
        let least = (12. / size).min(1.);
        self.fit = 1.;
        // Letters do not shrink evenly, so once is not always enough.
        for _ in 0..4 {
            let wide = self.width(size * self.fit);
            if wide <= r.width || self.fit <= least {
                break;
            }
            self.fit = (self.fit * r.width / wide * 0.995).max(least);
        }
        self.visible = is_visible(r);
        self.motion = !ctx.theme.motion.reduced;
        let p = &ctx.theme.palette;
        let semantics = Semantics::new(AccessRole::StaticText).live(if self.live {
            LivePoliteness::Polite
        } else {
            LivePoliteness::Off
        });
        let semantics = match &self.label {
            Some(label) => semantics.named(label).with_text_value(&self.text),
            None => semantics.named(&self.text),
        };
        LayoutNode::new(self.id, "AnimatedNumber", WidgetRole::Text, r)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(semantics)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let size = self.size.px(t) * self.fit;
        let line = font::line_height(size);
        let cell = self.digit(size);
        let top = r.y + (r.height - line) * 0.5;
        let ink = t.palette.text;
        let mut left = self.places;
        let mut x = r.x;
        c.push_clip(r);
        let mut buffer = [0; 4];
        for sign in self.text.chars() {
            // What a longer number brought along fades in.
            let digit = usize::from(sign.is_ascii_digit());
            let new = left >= self.old_places + digit && self.grown < 1.;
            let ink = ink.with_alpha(if new { self.grown } else { 1. });
            let Some(_) = sign.to_digit(10) else {
                let text = sign.encode_utf8(&mut buffer);
                c.draw_text(text, Point::new(x, top), size, self.weight, ink);
                x += font::measure_text(text, size, self.weight).width;
                continue;
            };
            // Digits beyond the last wheel are written without one.
            if left == 0 {
                break;
            }
            left -= 1;
            let now = if self.motion {
                self.wheels[left].0
            } else {
                self.wheels[left].1
            };
            let place = Rect::new(x, top, cell, line);
            self.wheel(c, place, now, size, ink, new);
            x += cell;
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.motion = !ctx.theme.motion.reduced;
        let mut r = EventResponse::IGNORED;
        if !self.motion {
            r.needs_repaint = self.wheels[..self.places].iter().any(|(a, b)| a != b);
            if r.needs_repaint {
                self.arrive();
            }
            return r;
        }
        if let Event::Tick { dt_ms } = e {
            if self.is_active() && dt_ms.is_finite() && *dt_ms > 0. {
                let slow = ctx.theme.motion.slow_ms.max(1.);
                for (i, (now, to)) in self.wheels[..self.places].iter_mut().enumerate() {
                    // The last digit is the quickest, and the others follow it.
                    let tau = slow * (0.38 + 0.05 * i.min(6) as f32);
                    *now += (*to - *now) * (1. - (-dt_ms / tau).exp());
                    if (*to - *now).abs() < 0.012 {
                        *to = to.rem_euclid(10.);
                        *now = *to;
                    }
                }
                let rolls = self.wheels[..self.places].iter().any(|(a, b)| a != b);
                // Still counted as new until its wheel stands.
                let most = if rolls { 0.99 } else { 1. };
                self.grown = (self.grown + dt_ms / slow).min(most);
                r.needs_repaint = true;
            }
        }
        r.request_tick = self.is_active();
        r
    }
}
impl AnimatedNumber {
    /// One wheel with the digit at `now` in the middle and the next one coming in.
    fn wheel(&self, c: &mut Canvas<'_>, r: Rect, now: f32, size: f32, ink: Color, new: bool) {
        let at = now.floor();
        let part = now - at;
        let digit = |c: &mut Canvas<'_>, n: f32, shift: f32| {
            let n = n.rem_euclid(10.) as usize % 10;
            let text = &DIGITS[n..n + 1];
            let wide = font::measure_text(text, size, self.weight).width;
            let ink = ink.with_alpha((1. - shift.abs()).powf(1.5));
            let place = Point::new(r.x + (r.width - wide) * 0.5, r.y + shift * r.height * 0.8);
            c.draw_text(text, place, size, self.weight, ink);
        };
        if part == 0. {
            digit(c, at, 0.);
            return;
        }
        c.push_clip(r);
        // Before the first digit there was nothing, not a zero.
        if !new || at != 0. {
            digit(c, at, -part);
        }
        digit(c, at + 1., 1. - part);
        c.pop_clip();
    }
}
