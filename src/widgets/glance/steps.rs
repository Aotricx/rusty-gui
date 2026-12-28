//! The steps of a day as stairs to the goal.
use super::home_parts::{ink_on, text, tick};
use super::scrub::Scrub;
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon, glance_color, reading};

use crate::{AccessAction, Animated, Easing, Pace, font, prelude::*, untrusted::display_text};

const STAIRS: usize = 0;
const NUMBER: usize = 1;
const DETAIL: usize = 2;

/// The words of [`StepsToday`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepsWords {
    /// Spoken name of the card.
    pub name: String,
    /// After a number of steps.
    pub steps: String,
    /// `{goal}` stands for the goal.
    pub goal: String,
    /// Shown once the goal is reached.
    pub reached: String,
    /// Spoken name of the stairs.
    pub hours: String,
    /// Said without a reading.
    pub no_reading: String,
}
impl Default for StepsWords {
    fn default() -> Self {
        Self {
            name: "Steps".into(),
            steps: "steps".into(),
            goal: "of {goal} steps".into(),
            reached: "Goal reached".into(),
            hours: "Hours of the day".into(),
            no_reading: "No reading".into(),
        }
    }
}

type Format = Box<dyn Fn(u32) -> String>;

/// The steps of a day on the way to a goal, in three sizes. Every hour is a stair: it stands on
/// what was walked before, and its own steps are the strong piece on top. Large adds the hours, up
/// to three facts of the app such as the distance, and every hour can be looked at.
///
/// ```
/// use rusty_gui::StepsToday;
/// let day = StepsToday::new(8000).with_hours(7, [320, 1450, 90]);
/// assert_eq!(day.total(), 1860);
/// ```
pub struct StepsToday {
    id: WidgetId,
    card: GlanceCard,
    words: StepsWords,
    goal: u32,
    from: u8,
    hours: Vec<u32>,
    facts: Vec<[String; 3]>,
    /// The total on its way to a new one.
    shown: Animated<f32>,
    scrub: Scrub,
    format: Format,
}
impl StepsToday {
    /// A day without steps yet, and its goal.
    #[must_use]
    pub fn new(goal: u32) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: StepsWords::default(),
            goal,
            from: 0,
            hours: Vec::new(),
            facts: Vec::new(),
            shown: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            scrub: Scrub::default(),
            format: Box::new(grouped),
        }
    }
    /// Always uses this layout instead of the one that fits the rectangle.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Uses this layout, or the one that fits the rectangle. The stairs move to their new place.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// Says whether the reading is current. The words are the app's.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.card.set_state(state);
        self
    }
    /// Changes how far the reading can be trusted.
    pub fn set_state(&mut self, state: GlanceState) {
        self.card.set_state(state);
    }
    /// The steps of each hour, the first one beginning at the hour `from`. The last one is now.
    #[must_use]
    pub fn with_hours(mut self, from: u8, steps: impl IntoIterator<Item = u32>) -> Self {
        self.set_hours(from, steps);
        self.shown = Animated::new(self.total() as f32, Pace::Slow, Easing::EaseOutCubic);
        self
    }
    /// Up to three facts below the stairs of Large, each with its name, value and unit.
    #[must_use]
    pub fn with_facts<T: Into<String>>(
        mut self,
        facts: impl IntoIterator<Item = (T, T, T)>,
    ) -> Self {
        let own = |(a, b, c): (T, T, T)| [a.into(), b.into(), c.into()];
        self.facts = facts.into_iter().take(3).map(own).collect();
        self
    }
    /// Writes the numbers of steps. Without it they are grouped as is usual in the language.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(u32) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: StepsWords) -> Self {
        self.words = words;
        self
    }
    /// See [`Self::with_hours`]. The last stair grows to its new height.
    pub fn set_hours(&mut self, from: u8, steps: impl IntoIterator<Item = u32>) {
        self.from = from.min(23);
        let most = usize::from(24 - self.from);
        self.hours = steps.into_iter().take(most).collect();
    }
    /// All steps of the day.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.until(self.hours.len())
    }
    /// The hour somebody looks at, by its place among the hours of the app.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.scrub.at
    }

    fn until(&self, count: usize) -> u32 {
        let steps = self.hours.iter().take(count);
        steps.fold(0, |sum, n| sum.saturating_add(*n))
    }
    fn known(&self) -> bool {
        self.card.state().has_value() && !self.hours.is_empty()
    }
    fn is_reached(&self) -> bool {
        self.goal > 0 && self.known() && self.total() >= self.goal
    }
    fn of_goal(&self) -> String {
        self.words.goal.replace("{goal}", &(self.format)(self.goal))
    }
    /// The columns of the picture: the hours somebody is awake, and all there is something of.
    fn columns(&self) -> usize {
        usize::from(22u8.saturating_sub(self.from)).max(self.hours.len())
    }
    fn hour_text(&self, i: usize) -> String {
        let hour = crate::locale::current().hour((usize::from(self.from) + i) as u8 % 24);
        let steps = self.hours.get(i).copied().unwrap_or(0);
        format!("{hour}  {} {}", (self.format)(steps), self.words.steps)
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        if self.known() {
            parts.push(format!(
                "{} {}",
                (self.format)(self.total()),
                self.of_goal()
            ));
            if self.is_reached() {
                parts.push(self.words.reached.clone());
            }
            if self.card.size() == GlanceSize::Large {
                let fact = |[a, b, c]: &[String; 3]| format!("{a} {b} {c}").trim_end().into();
                parts.extend(self.facts.iter().map(fact));
            }
        } else {
            parts.push(self.words.no_reading.clone());
        }
        display_text(&parts.join(", ")).into_owned()
    }

    fn color(&self, t: &Theme) -> Color {
        self.card.state().tint(glance_color(t, 5), t)
    }
    fn column(&self, r: Rect, i: usize) -> Rect {
        let step = r.width / self.columns() as f32;
        let gap = (step * 0.2).clamp(1., 3.);
        Rect::new(r.x + step * i as f32 + gap * 0.5, r.y, step - gap, r.height)
    }
    fn paint_stairs(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (s, p) = (t.spacing, &t.palette);
        let color = self.color(t);
        let dark = t.mode == ThemeMode::Dark;
        let pale = p.surface.mix(color, if dark { 0.26 } else { 0.18 });
        let empty = p.surface.mix(p.border_strong, if dark { 0.5 } else { 0.4 });
        // The goal is a line below the top, where its sign has room.
        let sign = s.s4;
        let top = r.y + sign * 0.5;
        let most = self.total().max(self.goal).max(1) as f32;
        let floor = s.s1;
        let high = |steps: f32| floor + (r.bottom() - top - floor) * (steps / most).min(1.);
        if self.goal > 0 {
            self.paint_goal(c, r, r.bottom() - high(self.goal as f32), t);
        }
        let shown = self.shown.value();
        let now = self.hours.len();
        let mut before = 0.;
        for i in 0..self.columns() {
            let col = self.column(r, i);
            let round = |h: f32| CornerRadii::all((col.width * 0.5).min(h * 0.5).min(s.s1));
            let steps = self.hours.get(i).copied().filter(|_| self.known());
            let Some(steps) = steps else {
                // Still to come: a dot on the ground.
                let side = col.width.min(s.s1);
                let dot = Point::new(col.center().x, r.bottom() - side * 0.5);
                c.fill_circle(dot, side * 0.5, empty);
                continue;
            };
            let after = (before + steps as f32).min(shown.max(before));
            let (low, tall) = (high(before), high(after));
            let looked = self.scrub.at.is_none_or(|at| at == i);
            let ink = if looked { color } else { pale.mix(color, 0.45) };
            let stair = Rect::new(col.x, r.bottom() - tall, col.width, tall);
            c.fill_rounded_rect(stair, round(tall), pale);
            // The steps of this hour alone, with a little of it for an hour of few.
            let own = tall - low;
            if steps > 0 && own > 0. {
                let own = own.max(s.s1).min(tall);
                let piece = Rect::new(col.x, stair.y, col.width, own);
                if i + 1 == now && self.card.state().is_live() {
                    let light = piece.inflate(s.s0_5);
                    let corners = CornerRadii::all(round(own).top_left + s.s0_5);
                    c.fill_rounded_rect(light, corners, color.with_alpha(0.2));
                }
                c.fill_rounded_rect(piece, round(own), ink);
            }
            before += steps as f32;
        }
    }
    /// A dashed line behind the stairs. Its sign stands over the morning, where they are low.
    fn paint_goal(&self, c: &mut Canvas<'_>, r: Rect, y: f32, t: &Theme) {
        let (s, p) = (t.spacing, &t.palette);
        let sign = s.s4;
        let mut x = r.x + sign + s.s1;
        while x < r.right() {
            let to = (x + s.s1).min(r.right());
            let (a, b) = (Point::new(x, y), Point::new(to, y));
            c.draw_line(a, b, t.border_width(), p.border_strong);
            x += s.s2;
        }
        let middle = Point::new(r.x + sign * 0.5, y);
        if self.is_reached() {
            let color = self.color(t);
            c.fill_circle(middle, sign * 0.5, color);
            let side = sign * 0.62;
            let icon = Rect::new(middle.x - side * 0.5, middle.y - side * 0.5, side, side);
            let ink = ink_on(color, t);
            draw_icon(c, icon, IconName::Check, t.input_border_width() * 1.2, ink);
        } else {
            let line = t.input_border_width();
            let ring = Rect::new(middle.x - sign * 0.5, middle.y - sign * 0.5, sign, sign);
            c.stroke_rounded_rect(ring, CornerRadii::all(sign * 0.5), line, p.border_strong);
            c.fill_circle(middle, sign * 0.14, p.border_strong);
        }
    }

    fn paint_story(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let shown = ((self.card.arrival() - 0.4) / 0.6).max(0.);
        let r = self.stairs(t);
        let line = font::line_height(a.meta);
        let formats = crate::locale::current();
        let mut free = r.x;
        for i in 0..self.columns() {
            let hour = usize::from(self.from) + i;
            if hour % 4 != 0 {
                continue;
            }
            let words = formats.hour((hour % 24) as u8);
            let font = (a.meta, FontWeight::Regular);
            let wide = font::measure_text(&words, font.0, font.1).width;
            let left = self.column(r, i).center().x - wide * 0.5;
            let left = left.clamp(r.x, (r.right() - wide).max(r.x));
            if left < free {
                continue;
            }
            free = left + wide + s.s2;
            let row = Rect::new(left, r.bottom() + s.s1, wide + 1., line);
            text(c, t, row, &words, font, p.surface.mix(p.muted, shown), 0.);
        }
        let area = self.card.content(t);
        let high = reading::fact_height(t);
        let wide = area.width / 3.;
        for (i, [name, value, unit]) in self.facts.iter().enumerate() {
            let left = area.x + wide * i as f32;
            let r = Rect::new(left, area.bottom() - high, wide - s.s2, high);
            let words = (name.as_str(), value.as_str(), unit.as_str());
            reading::fact(c, r, words, self.card.state().ink(t), shown, t);
        }
        if let Some(i) = self.scrub.at {
            let x = self.column(r, i).center().x;
            reading::bubble(c, r, self.scrub.area.y, x, &self.hour_text(i), t);
        }
        self.scrub.paint_focus(c, self.id, ctx);
    }

    fn stairs(&self, t: &Theme) -> Rect {
        let (s, a) = (t.spacing, t.type_scale);
        let (r, words) = (self.card.bounds(), self.card.content(t));
        let high = reading::height(self.card.size(), t);
        let line = font::line_height(a.meta);
        match self.card.size() {
            GlanceSize::Small => {
                let to = words.bottom() - line - high - s.s1;
                Rect::new(words.x, words.y, words.width, to - words.y)
            }
            GlanceSize::Medium => {
                let from = r.x + (r.width * 0.48).round();
                Rect::new(from, words.y, words.right() - from, words.height)
            }
            GlanceSize::Large => {
                let top = words.y + high + font::line_height(a.copy) + s.s8;
                let mut bottom = words.bottom() - line - s.s1;
                if !self.facts.is_empty() {
                    bottom -= s.s3 + reading::fact_height(t);
                }
                Rect::new(words.x, top, words.width, bottom - top)
            }
        }
    }
}

/// `8,432`, with the sign of the language between the groups.
fn grouped(number: u32) -> String {
    let digits = number.to_string();
    let sign = crate::locale::current().separators[0];
    let mut all = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            all.push(sign);
        }
        all.push(digit);
    }
    all
}

impl Widget for StepsToday {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.shown.value() != self.total() as f32
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let a = t.type_scale;
        if t.motion.reduced {
            self.shown = Animated::new(self.total() as f32, Pace::Slow, Easing::EaseOutCubic);
        }
        let size = self.card.begin(r, ctx);
        let words = self.card.content(t);
        let small = size == GlanceSize::Small;
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let high = reading::height(size, t);
        let top = if size == GlanceSize::Large {
            words.y
        } else {
            words.bottom() - detail - high
        };
        let stairs = self.stairs(t);
        self.card.part(STAIRS, stairs, ctx);
        let wide = if size == GlanceSize::Medium {
            stairs.x - words.x - t.spacing.s3
        } else {
            words.width
        };
        self.card
            .part(NUMBER, Rect::new(words.x, top, wide, high), ctx);
        let line = Rect::new(words.x, top + high, wide, detail);
        self.card.part(DETAIL, line, ctx);
        let area = if size == GlanceSize::Large && self.known() {
            let above = t.spacing.s5 + t.spacing.s0_5;
            let below = font::line_height(a.meta) + t.spacing.s1;
            let high = above + stairs.height + below;
            Rect::new(stairs.x, stairs.y - above, stairs.width, high)
        } else {
            Rect::ZERO
        };
        self.scrub.place(area, self.hours.len());
        let name = display_text(&self.words.name).into_owned();
        let mut node = LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(self.card.state().ink(t), t.palette.surface, true);
        if !self.scrub.area.is_empty() {
            let what = (self.words.hours.as_str(), self.hours.len());
            let picture = self.scrub.node(self.id, what, |i| self.hour_text(i), t);
            node = node.with_children(vec![picture]);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.paint_stairs(c, self.card.drawn(STAIRS), t);
        let number = if self.known() {
            (self.format)(self.total())
        } else {
            "\u{2013}".into()
        };
        let ink = self.card.state().ink(t);
        reading::figure(c, self.card.drawn(NUMBER), &number, "", ink, t);
        let words = if self.is_reached() {
            self.words.reached.clone()
        } else {
            self.of_goal()
        };
        let a = t.type_scale;
        let small = self.card.size() == GlanceSize::Small;
        let size = if small { a.meta } else { a.copy };
        let row = self.card.drawn(DETAIL);
        self.card
            .paint_detail(c, row, &words, size, t.palette.muted, t);
        if self.card.size() == GlanceSize::Large {
            self.paint_story(c, ctx);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let r = self.stairs(ctx.theme);
        let count = self.hours.len();
        let step = r.width / self.columns() as f32;
        let last = count.saturating_sub(1);
        let hit = |x: f32| Some((((x - r.x) / step).max(0.) as usize).min(last));
        let mut response = self.scrub.event(e, ctx.is_focused(self.id), count, hit);
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            response.request_tick |= self.card.is_moving();
            let total = self.total() as f32;
            response = response.merge(tick(&mut self.shown, total, e, ctx.theme));
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let count = self.hours.len();
        self.scrub.action((self.id, target), action, count)
    }
}
