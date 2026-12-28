use super::{ink_on, line, line_label, paper, text};
use crate::{
    AccessAction, AccessRole, EventResponse, Router, Semantics, SimpleDate, TextBox, TextKind,
    TouchPhase,
    animation::{Easing, Pace},
    font,
    graphics::Transform2D,
    input::RouteItem,
    prelude::*,
};

/// What a person typed into a [`PaymentField`]. Printing it for debugging shows no digits.
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentCard {
    /// The digits of the number, without spaces.
    pub number: String,
    /// The month it is good until, from 1 to 12.
    pub month: u8,
    /// The year it is good until, with four digits.
    pub year: i32,
    /// The three or four digits of the code.
    pub code: String,
    /// The name on the card. Empty when the field does not ask for it.
    pub name: String,
}
impl std::fmt::Debug for PaymentCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PaymentCard(hidden)")
    }
}

/// The words of a [`PaymentField`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentWords {
    /// The labels of the number, the date, the code and the name.
    pub labels: [String; 4],
    /// What the date looks like, such as `MM/YY`.
    pub date: String,
    /// Shown when digits of the number are missing.
    pub short: String,
    /// Shown when the number cannot be right.
    pub wrong: String,
    /// Shown when the date is missing or none.
    pub no_date: String,
    /// Shown when the card is over.
    pub over: String,
    /// Shown when digits of the code are missing.
    pub no_code: String,
    /// Shown when the name is missing.
    pub no_name: String,
}
impl Default for PaymentWords {
    fn default() -> Self {
        Self {
            labels: ["Card number", "Good until", "Code", "Name on the card"].map(Into::into),
            date: "MM/YY".into(),
            short: "Some digits are missing".into(),
            wrong: "Check the number, a digit is wrong".into(),
            no_date: "Month and year, like 04/29".into(),
            over: "This card is no longer good".into(),
            no_code: "The code is on the back".into(),
            no_name: "The name is missing".into(),
        }
    }
}

const NUMBER: usize = 0;
const DATE: usize = 1;
const CODE: usize = 2;
const NAME: usize = 3;

/// Asks for a payment card: number, date and code, with the card beside it that fills in and
/// turns around for the code.
///
/// The number is grouped while it is typed or pasted, the next field follows by itself, and
/// what is wrong is said when a person leaves a field. Hand [`PaymentField::card`] straight to
/// the service that takes the payment, and [`PaymentField::clear`] it afterwards. Do not keep it.
pub struct PaymentField {
    id: WidgetId,
    fields: [TextBox; 4],
    router: Router<usize>,
    left: [bool; 4],
    asks_name: bool,
    shows_card: bool,
    networks: Vec<(String, Vec<String>)>,
    words: PaymentWords,
    today: Option<SimpleDate>,
    turn: Animated<f32>,
    done: bool,
    submitted: bool,
    disabled: bool,
    /// The field that wants the keyboard because it is wrong.
    wrong: Option<usize>,
    card: Rect,
    labels: [Rect; 4],
}
impl std::fmt::Debug for PaymentField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaymentField")
            .field("complete", &self.card().is_some())
            .finish_non_exhaustive()
    }
}
impl Default for PaymentField {
    fn default() -> Self {
        Self::new()
    }
}
impl PaymentField {
    /// An empty field for number, date and code.
    #[must_use]
    pub fn new() -> Self {
        let mut field = Self {
            id: WidgetId::next(),
            fields: std::array::from_fn(|i| {
                let kind = if i == NAME {
                    TextKind::Plain
                } else {
                    TextKind::Number
                };
                TextBox::new().with_kind(kind)
            }),
            router: Router::new(),
            left: [false; 4],
            asks_name: false,
            shows_card: true,
            networks: Vec::new(),
            words: PaymentWords::default(),
            today: None,
            turn: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            done: false,
            submitted: false,
            disabled: false,
            wrong: None,
            card: Rect::ZERO,
            labels: [Rect::ZERO; 4],
        };
        field.name_fields();
        field
    }
    /// Asks for the name on the card too.
    #[must_use]
    pub fn with_name(mut self) -> Self {
        self.asks_name = true;
        self
    }
    /// Leaves the picture of the card out.
    #[must_use]
    pub fn without_card(mut self) -> Self {
        self.shows_card = false;
        self
    }
    /// Writes a name on the card when the number begins with one of `starts`.
    #[must_use]
    pub fn with_network<T: Into<String>>(
        mut self,
        name: impl Into<String>,
        starts: impl IntoIterator<Item = T>,
    ) -> Self {
        let starts = starts.into_iter().map(Into::into).collect();
        self.networks.push((name.into(), starts));
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: PaymentWords) -> Self {
        self.words = words;
        self.name_fields();
        self
    }
    /// The day that decides whether a card is over. Without it, today.
    #[must_use]
    pub fn with_today(mut self, today: SimpleDate) -> Self {
        self.today = Some(today);
        self
    }
    /// Turns input off or on, such as while the payment is on its way.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        for field in &mut self.fields {
            field.set_disabled(disabled);
        }
    }
    fn name_fields(&mut self) {
        let hints = [
            "1234 5678 9012 3456".to_owned(),
            self.words.date.clone(),
            "123".into(),
            String::new(),
        ];
        let fields = std::mem::replace(&mut self.fields, std::array::from_fn(|_| TextBox::new()));
        let mut all = fields.into_iter().zip(&self.words.labels).zip(hints);
        self.fields = std::array::from_fn(|_| match all.next() {
            Some(((field, label), hint)) => field.with_label(label.clone()).with_placeholder(hint),
            None => TextBox::new(),
        });
    }
    /// The whole card, when nothing is missing or wrong.
    #[must_use]
    pub fn card(&self) -> Option<PaymentCard> {
        if (0..4).any(|i| self.fault(i).is_some()) {
            return None;
        }
        let (month, year) = self.date()?;
        Some(PaymentCard {
            number: self.digits(NUMBER),
            month,
            year,
            code: self.digits(CODE),
            name: self.fields[NAME].value().trim().to_owned(),
        })
    }
    /// The card if it is complete. Otherwise shows what is missing and goes there: call it when
    /// the button that pays is pressed.
    pub fn check(&mut self) -> Option<PaymentCard> {
        self.left = [true; 4];
        self.wrong = self.order().find(|i| self.fault(*i).is_some());
        self.card()
    }
    /// Forgets everything that was typed.
    pub fn clear(&mut self) {
        for field in &mut self.fields {
            field.set_value("");
        }
        self.left = [false; 4];
        self.done = false;
    }
    /// Whether the last missing digit was typed since the last call.
    pub fn take_complete(&mut self) -> bool {
        std::mem::take(&mut self.done)
    }
    /// Whether Enter was pressed since the last call.
    pub fn take_submit(&mut self) -> bool {
        std::mem::take(&mut self.submitted)
    }
    fn digits(&self, i: usize) -> String {
        digits(self.fields[i].value())
    }
    /// The number of digits in each group, and of the code.
    fn shape(&self) -> (&'static [usize], usize) {
        shape(&self.digits(NUMBER))
    }
    fn date(&self) -> Option<(u8, i32)> {
        let all = self.digits(DATE);
        if all.len() != 4 {
            return None;
        }
        let month = all[..2].parse().ok().filter(|m| (1..=12).contains(m))?;
        let year: i32 = all[2..].parse().ok()?;
        Some((month, self.now().year / 100 * 100 + year))
    }
    fn now(&self) -> SimpleDate {
        self.today.unwrap_or_else(SimpleDate::today)
    }
    fn fault(&self, i: usize) -> Option<&str> {
        let w = &self.words;
        match i {
            NUMBER => {
                let all = self.digits(NUMBER);
                let (groups, _) = shape(&all);
                let least = if groups.len() == 3 { 15 } else { 13 };
                match () {
                    () if all.len() < least => Some(&w.short),
                    () if !adds_up(&all) => Some(&w.wrong),
                    () => None,
                }
            }
            DATE => match self.date() {
                None => Some(&w.no_date),
                Some((month, year)) => {
                    let now = self.now();
                    ((year, month) < (now.year, now.month)).then_some(w.over.as_str())
                }
            },
            CODE => (self.digits(CODE).len() < self.shape().1).then_some(w.no_code.as_str()),
            _ => {
                let empty = self.fields[NAME].value().trim().is_empty();
                (self.asks_name && empty).then_some(w.no_name.as_str())
            }
        }
    }
    /// The fields in the order a person goes through them.
    fn order(&self) -> impl Iterator<Item = usize> + use<> {
        let last = if self.asks_name { Some(NAME) } else { None };
        [NUMBER, DATE, CODE].into_iter().chain(last)
    }
    /// Groups the digits after an edit and keeps the caret behind the same digit.
    fn tidy(&mut self, i: usize, before: &str) {
        if i == NAME {
            return;
        }
        let value = self.fields[i].value().to_owned();
        if value == before {
            return;
        }
        let caret = self.fields[i].caret();
        let mut behind = value
            .chars()
            .take(caret)
            .filter(char::is_ascii_digit)
            .count();
        let mut all = digits(&value);
        let shorter = value.chars().count() < before.chars().count();
        // Only the space or the line was deleted: the digit before it was meant.
        if shorter && all == digits(before) && behind > 0 {
            behind -= 1;
            all.remove(behind);
        }
        let most = match i {
            NUMBER => match shape(&all).0.len() {
                3 => 15,
                _ => 19,
            },
            DATE => {
                // 04/2029 and 4/29 mean the same as 04/29.
                if all.len() == 6 && &all[2..4] == "20" {
                    all.replace_range(2..4, "");
                    behind = 4;
                } else if !shorter && all.starts_with(|c| ('2'..='9').contains(&c)) {
                    all.insert(0, '0');
                    behind += 1;
                }
                4
            }
            _ => self.shape().1,
        };
        all.truncate(most);
        behind = behind.min(all.len());
        let mut out = String::new();
        let mut at = 0;
        let ends: Vec<usize> = match i {
            NUMBER => {
                let mut sum = 0;
                let groups = shape(&all).0.iter();
                groups
                    .map(|n| {
                        sum += n;
                        sum
                    })
                    .collect()
            }
            DATE => vec![2],
            _ => Vec::new(),
        };
        let gap = if i == DATE { '/' } else { ' ' };
        for (n, digit) in all.chars().enumerate() {
            out.push(digit);
            let n = n + 1;
            if n == behind {
                at = out.chars().count();
            }
            // While typing the gap follows at once, so the caret waits where the next digit goes.
            let more = n < all.len() || !shorter && n < most;
            if ends.contains(&n) && more {
                out.push(gap);
                if n == behind && !shorter {
                    at += 1;
                }
            }
        }
        self.fields[i].set_value(out);
        self.fields[i].set_caret(at);
    }
    /// The next field follows when one is full and right.
    fn go_on(&mut self, i: usize, grew: bool) {
        let full = match i {
            NUMBER => self.digits(NUMBER).len() == self.shape().0.iter().sum::<usize>(),
            DATE => self.digits(DATE).len() == 4,
            _ => false,
        };
        let caret_at_end = self.fields[i].caret() == self.fields[i].value().chars().count();
        if grew && full && caret_at_end && self.fault(i).is_none() {
            let next = self.order().skip_while(|n| *n != i).nth(1);
            // Never into a field that is filled in already.
            if let Some(next) = next.filter(|n| self.fields[*n].value().is_empty()) {
                self.left[i] = true;
                self.router.set_focused(Some(next));
            }
        }
    }
    fn is_wide(&self, wide: f32, t: &Theme) -> bool {
        self.shows_card && wide >= t.spacing.s8 * 17.
    }
    fn card_size(&self, wide: f32, t: &Theme) -> Size {
        let s = t.spacing;
        let w = if self.is_wide(wide, t) {
            (wide * 0.46).min(s.s8 * 10.5)
        } else {
            wide.min(s.s8 * 10.)
        };
        Size::new(w, (w / 1.586).round())
    }
    fn row_height(ctx: &UiContext<'_>) -> f32 {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let label = font::line_height(t.type_scale.copy) + s.s1;
        let fault = font::line_height(t.type_scale.label) + s.s1;
        label + Self::box_height(ctx) + fault
    }
    fn box_height(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height().max(ctx.theme.control_heights.lg)
    }
    fn fields_height(&self, ctx: &UiContext<'_>) -> f32 {
        let rows = if self.asks_name { 3. } else { 2. };
        rows * Self::row_height(ctx) + (rows - 1.) * ctx.theme.spacing.s1_5
    }
}
fn digits(words: &str) -> String {
    words.chars().filter(char::is_ascii_digit).collect()
}
/// Cards that begin with 34 or 37 have 15 digits in groups of their own and a longer code.
fn shape(number: &str) -> (&'static [usize], usize) {
    if number.starts_with("34") || number.starts_with("37") {
        (&[4, 6, 5], 4)
    } else {
        (&[4, 4, 4, 4], 3)
    }
}
/// The check digit that every card number ends with.
fn adds_up(number: &str) -> bool {
    let sum: u32 = (number.bytes().rev().enumerate())
        .map(|(i, b)| {
            let d = u32::from(b - b'0') * if i % 2 == 1 { 2 } else { 1 };
            if d > 9 { d - 9 } else { d }
        })
        .sum();
    sum % 10 == 0
}
impl Widget for PaymentField {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let wide = c.max_width.min(s.s8 * 23.);
        let card = self.card_size(wide, t).height;
        let fields = self.fields_height(ctx);
        let high = match () {
            () if self.is_wide(wide, t) => card.max(fields),
            () if self.shows_card => card + s.s5 + fields,
            () => fields,
        };
        c.constrain(Size::new(wide, high.ceil()))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let mut area = r;
        self.card = Rect::ZERO;
        if self.shows_card {
            let size = self.card_size(r.width, t);
            if self.is_wide(r.width, t) {
                let y = r.y + ((r.height - size.height) * 0.5).max(0.);
                self.card = Rect::new(r.x, y, size.width, size.height);
                area.x = self.card.right() + s.s6;
                area.width = r.right() - area.x;
                let fields = self.fields_height(ctx);
                area.y += ((r.height - fields) * 0.5).max(0.);
            } else {
                let x = r.x + (r.width - size.width) * 0.5;
                self.card = Rect::new(x, r.y, size.width, size.height);
                area.y = self.card.bottom() + s.s5;
            }
        }
        if t.motion.reduced {
            self.turn.snap_to(self.aim());
        }
        let row = Self::row_height(ctx);
        let half = ((area.width - s.s3) * 0.5).max(1.);
        let label = font::line_height(t.type_scale.copy);
        let mut children = Vec::new();
        for i in self.order() {
            let (x, wide, line) = match i {
                NUMBER => (area.x, area.width, 0.),
                DATE => (area.x, half, 1.),
                CODE => (area.x + half + s.s3, half, 1.),
                _ => (area.x, area.width, 2.),
            };
            let y = area.y + line * (row + s.s1_5);
            self.labels[i] = Rect::new(x, y, wide, label);
            let at = Rect::new(x, y + label + s.s1, wide, Self::box_height(ctx));
            let fault = if self.left[i] {
                self.fault(i).map(str::to_owned)
            } else {
                None
            };
            self.fields[i].set_error(fault.is_some());
            let own = self.router.child_ctx(self.id, &i, self.fields[i].id(), ctx);
            children.push(self.fields[i].layout(at, &own));
            if let Some(fault) = fault {
                let high = font::line_height(t.type_scale.label);
                let at = Rect::new(x, at.bottom() + s.s1, wide, high);
                let node = LayoutNode::new(self.id, &fault, WidgetRole::Text, at)
                    .with_contrast(p.danger, p.bg, false)
                    .with_semantics(Semantics::new(AccessRole::Alert).named(&fault));
                children.push(node);
            }
        }
        LayoutNode::new(self.id, "PaymentField", WidgetRole::Container, r).with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        for i in self.order() {
            let at = self.labels[i];
            let words = &self.words.labels[i];
            let size = t.type_scale.copy;
            line_label(c, at, words, size, FontWeight::Medium, p.text, false);
            let own = self.router.child_ctx(self.id, &i, self.fields[i].id(), ctx);
            self.fields[i].paint(c, &own);
            if let Some(fault) = self.fault(i).filter(|_| self.left[i]) {
                let size = t.type_scale.label;
                let y = self.fields[i].bounds().bottom() + s.s1;
                let at = Rect::new(at.x, y, at.width, font::line_height(size));
                line_label(c, at, fault, size, FontWeight::Regular, p.danger, false);
            }
        }
        if !self.card.is_empty() {
            self.paint_card(c, ctx);
        }
    }
    fn wants_tick(&self) -> bool {
        self.wrong.is_some()
            || self.turn.value() != self.aim()
            || self.fields.iter().any(Widget::wants_tick)
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.wrong.is_some() || self.turn.value() != self.aim() {
            return None;
        }
        let mut all = self.fields.iter().filter_map(Widget::tick_interval_ms);
        let first = all.next()?;
        Some(all.fold(first, f32::min))
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let i = *self.router.focused()?;
        let own = self.router.child_ctx(self.id, &i, self.fields[i].id(), ctx);
        self.fields.get(i)?.ime_cursor_rect(&own)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let was = self.router.focused().copied();
        let mut response = EventResponse::IGNORED;
        if let Event::Tick { dt_ms } = *e {
            let before = self.turn.value();
            self.turn.set_target(self.aim(), &ctx.theme.motion);
            self.turn.advance(dt_ms, &ctx.theme.motion);
            response.needs_repaint = before != self.turn.value();
        }
        let before: [String; 4] = std::array::from_fn(|i| self.fields[i].value().to_owned());
        let complete = self.card().is_some();
        let order: Vec<_> = self.order().collect();
        // Backspace in an empty field goes back to the one before.
        if let (
            Event::KeyDown {
                key: Key::Backspace,
                ..
            },
            Some(now),
            true,
        ) = (e, was, ctx.is_focused(self.id) && !self.disabled)
        {
            let at = order.iter().position(|i| *i == now).unwrap_or(0);
            if at > 0 && self.fields[now].value().is_empty() {
                self.router.set_focused(Some(order[at - 1]));
                return EventResponse {
                    request_focus: true,
                    request_tick: self.wants_tick(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        let mut items = Vec::new();
        for (i, field) in self.fields.iter_mut().enumerate() {
            if order.contains(&i) {
                items.push(RouteItem::leaf(i, field.bounds(), field));
            }
        }
        response = response.merge(self.router.route(self.id, &mut items, e, ctx));
        for i in order {
            if self.fields[i].value() != before[i] {
                self.tidy(i, &before[i]);
                let grew = self.fields[i].value().len() > before[i].len();
                self.go_on(i, grew);
            }
            self.submitted |= self.fields[i].was_submitted();
        }
        if !complete && self.card().is_some() {
            self.done = true;
        }
        // What is wrong shows when a field is left, not while it is typed.
        let now = self.router.focused().copied();
        let lost = matches!(e, Event::FocusLost);
        if let Some(i) = was.filter(|_| was != now || lost) {
            if !self.fields[i].value().is_empty() {
                self.left[i] = true;
            }
            response.needs_repaint = true;
        }
        // A press on the picture goes to where the number is typed.
        if let Event::PointerDown { pos, .. }
        | Event::Touch {
            phase: TouchPhase::Started,
            pos,
            ..
        } = *e
        {
            if self.card.contains_half_open(pos) && !self.disabled && !response.handled {
                self.router.set_focused(Some(NUMBER));
                response = response.merge(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                });
            }
        }
        // Only an answer to an event can ask the window for the keyboard.
        if matches!(e, Event::Tick { .. }) {
            if let Some(i) = self.wrong.take() {
                self.router.set_focused(Some(i));
                response = response.merge(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                });
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        for i in 0..self.fields.len() {
            if self.fields[i].id() != id {
                continue;
            }
            let before = self.fields[i].value().to_owned();
            self.router.set_focused(Some(i));
            let own = self.router.child_ctx(self.id, &i, self.fields[i].id(), ctx);
            let response = self.fields[i].handle_accessibility_action(id, action, &own);
            self.tidy(i, &before);
            return response;
        }
        EventResponse::IGNORED
    }
}
impl PaymentField {
    /// The side of the card that is needed: the back while the code is typed.
    fn aim(&self) -> f32 {
        let back = self.router.focused() == Some(&CODE) && self.shape().1 == 3;
        if back { 1. } else { 0. }
    }
    fn paint_card(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.card;
        let k = self.turn.value();
        let squeeze = (k * std::f32::consts::PI).cos().abs();
        let back = k > 0.5;
        if squeeze > 0.999 {
            self.paint_side(c, back, ctx);
            return;
        }
        // The card stands a little closer in the middle of the turn.
        let grow = 1. + 0.04 * (1. - squeeze);
        let o = r.center();
        let turn = Transform2D::translate(-o.x, -o.y)
            .then(Transform2D::scale(squeeze.max(0.02), grow))
            .then(Transform2D::translate(o.x, o.y));
        let room = r.inflate(ctx.theme.spacing.s6);
        c.draw_layer(room, turn, 1., |c| self.paint_side(c, back, ctx));
    }
    fn paint_side(&self, c: &mut Canvas<'_>, back: bool, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.card;
        let unit = r.width / 320.;
        let round = CornerRadii::all(t.radii.xl);
        let night = match t.mode {
            ThemeMode::Dark => p.neutral_scale.step(1),
            ThemeMode::Light => p.neutral_scale.step(12),
        };
        let ground = p.accent_scale.step(9).mix(night, 0.42);
        let ink = ink_on(ground, t);
        c.draw_elevation_shadow(r, round, 2, t.mode);
        c.fill_rounded_rect(r, round, ground);
        // Two beams of light across it, away from the round corners.
        for (from, wide, light) in [(0.34, 0.2, 0.07), (0.6, 0.12, 0.05)] {
            let lean = r.height * 0.45;
            let (x, w) = (r.x + r.width * from, r.width * wide);
            let beam = [
                Point::new(x + lean * 0.5, r.y),
                Point::new(x + w + lean * 0.5, r.y),
                Point::new(x + w - lean * 0.5, r.bottom()),
                Point::new(x - lean * 0.5, r.bottom()),
            ];
            c.fill_polygon(&beam, paper(t).with_alpha(light));
        }
        c.stroke_rounded_rect(r, round, t.border_width(), ink.with_alpha(0.16));
        let pad = s.s5 * unit.clamp(0.8, 1.1);
        let inner = r.inset(Insets::all(pad));
        let faint = ink.with_alpha(0.62);
        let active = self.router.focused().filter(|_| ctx.is_focused(self.id));
        let mark = |c: &mut Canvas<'_>, i: usize, at: Rect| {
            if active == Some(&i) {
                let at = at.inflate(s.s1);
                let round = CornerRadii::all(t.radii.sm);
                c.stroke_rounded_rect(at, round, t.focus_width * 0.75, ink.with_alpha(0.7));
            }
        };
        if back {
            let strip = Rect::new(r.x, r.y + r.height * 0.13, r.width, r.height * 0.2);
            c.fill_rect(strip, night.with_alpha(0.85));
            let pane = Rect::new(
                inner.x,
                r.y + r.height * 0.45,
                inner.width * 0.72,
                r.height * 0.17,
            );
            c.fill_rect(pane, paper(t).with_alpha(0.9));
            for i in 0..4 {
                let y = pane.y + pane.height * (i as f32 + 0.8) / 4.6;
                let (a, b) = (
                    Point::new(pane.x + s.s1, y),
                    Point::new(pane.right() - s.s8 * 1.5, y),
                );
                c.draw_line(a, b, 1., night.with_alpha(0.12));
            }
            let code = self.shown(CODE);
            let size = t.type_scale.copy_lg;
            let at = Rect::new(pane.right() - s.s8 * 1.4, pane.y, s.s8 * 1.3, pane.height);
            line_label(c, at, &code, size, FontWeight::SemiBold, night, true);
            if active == Some(&CODE) {
                let round = CornerRadii::all(t.radii.sm);
                c.stroke_rounded_rect(at.inflate(s.s0_5), round, t.focus_width, p.accent);
            }
            return;
        }
        // The chip.
        let chip = Rect::new(inner.x, r.y + r.height * 0.2, 42. * unit, 31. * unit);
        let gold = super::super::glance::home_parts::of_hue(t, 88., 0.82, 0.1);
        let chip_round = CornerRadii::all(t.radii.sm);
        c.fill_rounded_rect(chip, chip_round, gold);
        let dark = ink_on(gold, t).with_alpha(0.4);
        let core = chip.inset(Insets::symmetric(chip.width * 0.32, chip.height * 0.26));
        c.stroke_rounded_rect(core, CornerRadii::all(t.radii.sm * 0.5), 1., dark);
        let y = core.center().y;
        c.draw_line(Point::new(chip.x, y), Point::new(core.x, y), 1., dark);
        c.draw_line(
            Point::new(core.right(), y),
            Point::new(chip.right(), y),
            1.,
            dark,
        );
        for x in [core.x, core.right()] {
            c.draw_line(Point::new(x, chip.y), Point::new(x, core.y), 1., dark);
            c.draw_line(
                Point::new(x, core.bottom()),
                Point::new(x, chip.bottom()),
                1.,
                dark,
            );
        }
        // Waves for a reader that it is held to.
        let o = Point::new(chip.right() + s.s3, chip.center().y);
        for i in 0..3 {
            let far = (5. + i as f32 * 5.) * unit;
            line::stroke(
                c,
                &line::arc(o, far, -0.75, 0.75),
                (t.focus_width * 0.75, true),
                faint,
                r,
            );
        }
        let number = self.digits(NUMBER);
        let brand = self.networks.iter().find(|(_, starts)| {
            !number.is_empty() && starts.iter().any(|s| number.starts_with(s.as_str()))
        });
        if let Some((name, _)) = brand {
            let size = t.type_scale.copy_lg;
            let at = Rect::new(inner.x, inner.y, inner.width, font::line_height(size));
            text(c, t, at, name, (size, FontWeight::SemiBold), ink, 1.);
        }
        // The number, one place for each digit so that nothing moves while it is typed.
        let groups = self.shape().0;
        let places = groups.iter().sum::<usize>() as f32 + (groups.len() - 1) as f32 * 0.8;
        let step = inner.width / places;
        let size = (step * 1.55).min(t.type_scale.heading);
        let high = font::line_height(size);
        let row = Rect::new(inner.x, r.y + r.height * 0.5, inner.width, high);
        mark(c, NUMBER, row);
        let (mut x, mut n) = (row.x, 0);
        for group in groups {
            for _ in 0..*group {
                let at = Rect::new(x, row.y, step, high);
                match number.chars().nth(n) {
                    Some(d) => {
                        line_label(c, at, &d.to_string(), size, FontWeight::Medium, ink, true);
                    }
                    None => c.fill_circle(at.center(), s.s0_5 * unit.max(0.8), faint),
                }
                x += step;
                n += 1;
            }
            x += step * 0.8;
        }
        let size = t.type_scale.copy;
        let high = font::line_height(size);
        let at = Rect::new(inner.x, inner.bottom() - high, inner.width, high);
        let date = self.shown(DATE);
        let wide = font::measure_text(&date, size, FontWeight::Medium)
            .width
            .ceil()
            + 1.;
        let date_at = Rect::new(at.right() - wide, at.y, wide, high);
        mark(c, DATE, date_at);
        let empty = self.fields[DATE].value().is_empty();
        let tone = if empty { faint } else { ink };
        line_label(c, date_at, &date, size, FontWeight::Medium, tone, false);
        // The longer code is on the front.
        if self.shape().1 == 4 {
            let code = self.shown(CODE);
            let wide = font::measure_text(&code, size, FontWeight::Medium)
                .width
                .ceil()
                + 1.;
            let at = Rect::new(inner.right() - wide, row.y - high - s.s1, wide, high);
            mark(c, CODE, at);
            line_label(c, at, &code, size, FontWeight::Medium, ink, false);
        }
        let name = self.fields[NAME].value().trim();
        if self.asks_name {
            let (words, tone) = if name.is_empty() {
                (self.words.labels[NAME].as_str(), faint)
            } else {
                (name, ink)
            };
            let own = font::measure_text(words, size, FontWeight::Medium)
                .width
                .ceil()
                + 1.;
            let wide = own.min(at.width - wide - s.s4);
            let name_at = Rect::new(at.x, at.y, wide, high);
            mark(c, NAME, name_at);
            line_label(c, name_at, words, size, FontWeight::Medium, tone, false);
        }
    }
    /// What the card shows for a field, with dots or letters for what is missing.
    fn shown(&self, i: usize) -> String {
        let value = self.fields[i].value();
        match i {
            CODE => {
                let all = self.digits(CODE);
                let dots = self.shape().1.saturating_sub(all.len());
                all + &"•".repeat(dots)
            }
            _ if value.is_empty() => self.words.date.clone(),
            _ => value.to_owned(),
        }
    }
}
