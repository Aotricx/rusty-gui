//! Goals of the day as open rings, and the days before.
use super::days::Days;
use super::{GlanceCard, GlanceSize, GlanceState, glance_color, line_label, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};
use std::f32::consts::TAU;

/// The part of a turn that a reached goal fills. The rest is where the words stand.
const SWEEP: f32 = 0.75;
/// Colors that go together and warn of nothing.
const COLORS: [usize; 4] = [6, 0, 2, 5];
const RINGS: usize = 0;

/// Something to reach in a day: how much there is of it, and how much it should be.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityGoal {
    /// "Move", "Exercise".
    pub name: String,
    /// What was done today, or `None` without a reading.
    pub value: Option<f64>,
    /// How much it should be.
    pub goal: f64,
    /// "kcal", "min". May be empty.
    pub unit: String,
}
impl ActivityGoal {
    /// `value` of `goal` done today.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<Option<f64>>, goal: f64) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            goal,
            unit: String::new(),
        }
    }
    /// The unit of both numbers.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
}

/// One of the days below the rings.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityDay {
    /// Below its small picture: "M" or "Mon".
    pub label: String,
    /// In full: "Monday".
    pub name: String,
    /// What was done, in the order of the goals. `None` where there is no reading.
    pub values: Vec<Option<f64>>,
}
impl ActivityDay {
    /// A day with the values of the goals in their order.
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<f64>>,
    ) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            values: values.into_iter().collect(),
        }
    }
}

/// The words of [`ActivityRings`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityWords {
    /// Spoken name of the card.
    pub name: String,
    /// Name of the current day.
    pub today: String,
    /// `{done}` and `{all}` stand for the numbers.
    pub reached: String,
    /// `{value}` and `{goal}` stand for the numbers, for screen readers.
    pub progress: String,
    /// Said where there is no value.
    pub no_reading: String,
    /// Spoken name of the row of days.
    pub days: String,
}
impl Default for ActivityWords {
    fn default() -> Self {
        Self {
            name: "Activity".into(),
            today: "Today".into(),
            reached: "{done} of {all} goals".into(),
            progress: "{value} of {goal}".into(),
            no_reading: "No reading".into(),
            days: "Days".into(),
        }
    }
}

type Format = Box<dyn Fn(f64) -> String>;

/// Up to four goals of the day as rings that close: the first one as a number in Small, all with
/// their values in Medium, and with the days before to choose from in Large.
///
/// A ring is open at the upper left, where the words stand. A goal that was reached ends in a
/// check mark, so that nobody has to compare colors or lengths. A ring without a reading is dotted.
///
/// ```
/// use rusty_gui::{ActivityGoal, ActivityRings};
/// let rings = ActivityRings::new([
///     ActivityGoal::new("Move", 412., 520.).with_unit("kcal"),
///     ActivityGoal::new("Exercise", 31., 30.).with_unit("min"),
/// ]);
/// assert_eq!(rings.reached(), 1);
/// ```
pub struct ActivityRings {
    id: WidgetId,
    card: GlanceCard,
    words: ActivityWords,
    goals: Vec<ActivityGoal>,
    fills: Vec<Fill>,
    days: Vec<ActivityDay>,
    today: usize,
    row: Days,
    changed: Option<usize>,
    format: Format,
}
impl ActivityRings {
    /// Rings for the first four goals, the first one outside.
    #[must_use]
    pub fn new(goals: impl IntoIterator<Item = ActivityGoal>) -> Self {
        let mut new = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: ActivityWords::default(),
            goals: goals.into_iter().take(COLORS.len()).collect(),
            fills: Vec::new(),
            days: Vec::new(),
            today: 0,
            row: Days::default(),
            changed: None,
            format: Box::new(|v| format!("{v:.0}")),
        };
        new.fills = (0..new.goals.len())
            .map(|i| Fill::new(new.part(i)))
            .collect();
        new
    }
    /// Always uses this layout instead of the one that fits the rectangle.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Uses this layout, or the one that fits the rectangle. The rings move to their new place.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// The days to choose from in Large, and which of them is today. Today shows the values of the
    /// goals themselves; later days are shown without readings.
    #[must_use]
    pub fn with_days(mut self, days: impl IntoIterator<Item = ActivityDay>, today: usize) -> Self {
        self.days = days.into_iter().take(7).collect();
        self.today = today.min(self.days.len().saturating_sub(1));
        self.row.at = self.today;
        self
    }
    /// Writes the numbers, such as `8,432` for steps.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: ActivityWords) -> Self {
        self.words = words;
        self
    }
    /// Says whether the readings are current. The words are the app's.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.card.set_state(state);
        self
    }
    /// Changes how far the readings can be trusted.
    pub fn set_state(&mut self, state: GlanceState) {
        self.card.set_state(state);
    }
    /// What was done of goal `index` today. The ring glides there.
    pub fn set_value(&mut self, index: usize, value: impl Into<Option<f64>>) {
        if let Some(goal) = self.goals.get_mut(index) {
            goal.value = value.into();
        }
        self.aim();
    }
    /// How many goals were reached on the day that is shown.
    #[must_use]
    pub fn reached(&self) -> usize {
        (0..self.goals.len())
            .filter(|i| self.part(*i) >= 1.)
            .count()
    }
    /// The day that is shown, if there are days to choose from.
    #[must_use]
    pub fn selected_day(&self) -> Option<usize> {
        (!self.days.is_empty()).then_some(self.row.at)
    }
    /// The day a person chose since the last call.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    fn value_on(&self, day: usize, goal: usize) -> Option<f64> {
        if !self.card.state().has_value() {
            return None;
        }
        if self.days.is_empty() || day == self.today {
            return self.goals.get(goal)?.value;
        }
        let known = self.days.get(day).filter(|_| day < self.today)?;
        known.values.get(goal).copied().flatten()
    }
    fn part_on(&self, day: usize, goal: usize) -> f32 {
        let whole = self.goals.get(goal).map_or(0., |g| g.goal);
        match self.value_on(day, goal) {
            Some(value) if whole > 0. => (value / whole).max(0.) as f32,
            _ => 0.,
        }
    }
    fn value(&self, goal: usize) -> Option<f64> {
        self.value_on(self.row.at, goal)
    }
    fn part(&self, goal: usize) -> f32 {
        self.part_on(self.row.at, goal)
    }
    fn aim(&mut self) {
        for i in 0..self.fills.len() {
            self.fills[i].target = self.part(i).min(1.);
        }
    }
    fn number(&self, goal: usize) -> String {
        self.value(goal)
            .map_or("\u{2013}".into(), |v| (self.format)(v))
    }
    /// ` / 520 kcal`
    fn whole(&self, goal: usize) -> String {
        let g = &self.goals[goal];
        format!("/ {} {}", (self.format)(g.goal), g.unit)
    }
    fn reached_text(&self) -> String {
        let done = self.reached().to_string();
        let all = self.goals.len().to_string();
        let text = self.words.reached.replace("{done}", &done);
        text.replace("{all}", &all)
    }
    fn day_name(&self) -> &str {
        match self.days.get(self.row.at) {
            Some(day) if self.row.at != self.today => &day.name,
            _ => &self.words.today,
        }
    }
    fn spoken(&self, day: usize) -> String {
        let each = self.goals.iter().enumerate().map(|(i, g)| {
            let Some(value) = self.value_on(day, i) else {
                return format!("{} {}", g.name, self.words.no_reading);
            };
            let text = self
                .words
                .progress
                .replace("{value}", &(self.format)(value));
            let text = text.replace("{goal}", &(self.format)(g.goal));
            format!("{} {text} {}", g.name, g.unit)
                .trim_end()
                .to_owned()
        });
        each.collect::<Vec<_>>().join(", ")
    }
    fn color(&self, goal: usize, t: &Theme) -> Color {
        let color = glance_color(t, COLORS[goal % COLORS.len()]);
        self.card.state().tint(color, t)
    }

    /// Paints rings into the square `r`. `part` is how much of each is filled, or `None` without a
    /// reading.
    fn rings(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        t: &Theme,
        shown: f32,
        part: impl Fn(usize) -> (Option<f32>, bool),
    ) {
        let (center, paper) = (r.center(), t.palette.surface);
        let (wide, pitch) = pen(r.width, self.goals.len());
        for i in 0..self.goals.len() {
            let radius = (r.width - wide) * 0.5 - pitch * i as f32;
            if radius <= wide * 0.5 {
                break;
            }
            let on = |turn: f32| {
                let (sin, cos) = (TAU * turn).sin_cos();
                Point::new(center.x + sin * radius, center.y - cos * radius)
            };
            let arc = |c: &mut Canvas<'_>, to: f32, ink: Color| {
                let steps = (to * radius * 2.).ceil().clamp(2., 96.) as usize;
                let at = |s: usize| on(to * s as f32 / steps as f32);
                let points: Vec<_> = (0..=steps).map(at).collect();
                reading::line(c, &points, wide, ink);
            };
            let color = self.color(i, t);
            let soft = if t.mode == ThemeMode::Dark {
                0.24
            } else {
                0.16
            };
            let track = paper.mix(color, soft * shown);
            let (part, reached) = part(i);
            let Some(part) = part else {
                if wide < t.spacing.s2 {
                    // Too small for dots: a hair instead of a track.
                    let steps = (0..=48).map(|s| on(SWEEP * s as f32 / 48.));
                    let ink = paper.mix(t.palette.border_strong, shown * 0.7);
                    let points: Vec<_> = steps.collect();
                    reading::line(c, &points, t.border_width() * 0.75, ink);
                    continue;
                }
                // Dots instead of a track: nobody knows how far this one came.
                let count = (SWEEP * TAU * radius / (wide * 1.6)).floor().max(3.);
                for dot in 0..=count as usize {
                    let ink = paper.mix(t.palette.border_strong, shown);
                    c.fill_circle(on(SWEEP * dot as f32 / count), wide * 0.16, ink);
                }
                continue;
            };
            arc(c, SWEEP, track);
            if part > 0. {
                arc(c, SWEEP * part, paper.mix(color, shown));
            }
            let end = on(SWEEP * part.clamp(0., 1.));
            if reached && wide >= t.spacing.s2 {
                let side = wide * 0.82;
                let r = Rect::new(end.x - side * 0.5, end.y - side * 0.5, side, side);
                let ink = paper.with_alpha(shown);
                super::draw_icon(c, r, IconName::Check, (wide * 0.13).max(1.2), ink);
            }
        }
    }

    fn paint_small(&self, c: &mut Canvas<'_>, t: &Theme) {
        let Some(goal) = self.goals.first() else {
            return;
        };
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let shown = self.card.arrival();
        let area = self.card.content(t);
        let r = self.ring_place(t);
        let wide = r.center().x - pen(r.width, self.goals.len()).0 * 0.5 - s.s1_5 - area.x;
        let high = a.heading * 1.2;
        let text = self.value(0).map_or("\u{2013}".into(), |_| {
            format!("{:.0}%", self.part(0) * 100.)
        });
        let ink = p.surface.mix(self.card.state().ink(t), shown);
        let number = Rect::new(area.x, r.y, wide, high);
        reading::figure(c, number, &text, "", ink, t);
        let line = font::line_height(a.meta);
        let name = Rect::new(area.x, number.bottom() + s.s0_5, wide, line);
        let ink = p.surface.mix(p.muted, shown);
        line_label(c, name, &goal.name, a.meta, FontWeight::Medium, ink, false);
        if !self.card.state().is_live() {
            let row = Rect::new(area.x, area.bottom() - line, area.width, line);
            self.card.paint_detail(c, row, "", a.meta, p.muted, t);
        }
    }

    fn paint_medium(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let shown = self.card.arrival();
        let show = |ink: Color| p.surface.mix(ink, shown);
        let area = self.card.content(t);
        let right = self.ring_place(t).x - s.s3;
        let mut bottom = area.bottom();
        if !self.card.state().is_live() {
            let line = font::line_height(a.meta);
            bottom -= line + s.s1;
            let row = Rect::new(area.x, bottom + s.s1, right - area.x, line);
            self.card.paint_detail(c, row, "", a.meta, p.muted, t);
        }
        let count = self.goals.len().max(3) as f32;
        let pitch = (bottom - area.y) / count;
        let (small, large) = (font::line_height(a.meta), font::line_height(a.copy_lg));
        let high = (small + large).min(pitch - s.s0_5);
        for (i, goal) in self.goals.iter().enumerate() {
            let y = area.y + pitch * i as f32 + (pitch - high) * 0.5;
            // The mark has the color and the place of its ring in the picture.
            let mark = Rect::new(area.x, y + s.s0_5, s.s1, high - s.s1);
            let corners = CornerRadii::all(s.s0_5);
            c.fill_rounded_rect(mark, corners, show(self.color(i, t)));
            let left = mark.right() + s.s2;
            let name = Rect::new(left, y, right - left, small);
            let ink = show(p.muted);
            line_label(c, name, &goal.name, a.meta, FontWeight::Regular, ink, false);
            let row = Rect::new(left, y + high - large, right - left, large);
            self.paint_value(c, row, i, a.copy_lg, shown, t);
        }
    }
    /// The value of a goal and, more quietly, what it should be.
    fn paint_value(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        goal: usize,
        size: f32,
        shown: f32,
        t: &Theme,
    ) {
        let p = &t.palette;
        let number = self.number(goal);
        let weight = FontWeight::SemiBold;
        let wide = font::measure_text(&number, size, weight).width;
        let ink = p.surface.mix(self.card.state().ink(t), shown);
        line_label(c, r, &number, size, weight, ink, false);
        let small = t.type_scale.meta;
        let left = r.x + wide + t.spacing.s1;
        // Both numbers stand on one line.
        let drop = (size - small) * 0.36;
        let rest = Rect::new(left, r.y + drop, r.right() - left, r.height);
        let ink = p.surface.mix(p.muted, shown);
        line_label(
            c,
            rest,
            &self.whole(goal),
            small,
            FontWeight::Regular,
            ink,
            false,
        );
    }

    fn paint_large(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let shown = self.card.arrival();
        let show = |ink: Color| p.surface.mix(ink, shown);
        let area = self.card.content(t);
        let r = self.ring_place(t);
        let (wide, pitch) = pen(r.width, self.goals.len());
        let right = r.center().x - wide * 0.5 - s.s2;
        for (i, goal) in self.goals.iter().enumerate() {
            // Each name stands at the beginning of its ring.
            let line = font::line_height(a.copy);
            let y = r.y + pitch * i as f32 + (wide - line) * 0.5;
            let number = self.number(i);
            let whole = self.whole(i);
            let (bold, medium) = (FontWeight::SemiBold, FontWeight::Regular);
            let last = font::measure_text(&whole, a.meta, medium).width;
            let middle = font::measure_text(&number, a.copy, bold).width;
            let first = font::measure_text(&goal.name, a.copy, medium).width;
            let mut x = right - last;
            let drop = (a.copy - a.meta) * 0.36;
            let row = |x: f32, wide: f32, drop: f32| Rect::new(x, y + drop, wide + 0.5, line);
            line_label(
                c,
                row(x, last, drop),
                &whole,
                a.meta,
                medium,
                show(p.muted),
                false,
            );
            x -= middle + s.s1;
            let ink = show(self.card.state().ink(t));
            line_label(c, row(x, middle, 0.), &number, a.copy, bold, ink, false);
            x -= first + s.s1_5;
            let name = row(x.max(area.x), first.min(x + first - area.x), 0.);
            line_label(c, name, &goal.name, a.copy, medium, show(p.muted), false);
        }
        let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
        let title = Rect::new(
            area.x,
            r.bottom() - first - second,
            area.width * 0.36,
            first,
        );
        let bold = FontWeight::SemiBold;
        line_label(
            c,
            title,
            self.day_name(),
            a.copy_lg,
            bold,
            show(p.text),
            false,
        );
        let row = Rect::new(area.x, title.bottom(), area.width * 0.3, second);
        let row = if self.card.state().is_live() {
            row
        } else {
            Rect::new(row.x, row.y, area.width * 0.42, row.height)
        };
        let text = self.reached_text();
        self.card
            .paint_detail(c, row, &text, a.meta, show(p.muted), t);
        let labels: Vec<_> = self.days.iter().map(|d| d.label.as_str()).collect();
        let own = (self.id, ctx);
        self.row.paint(c, own, s.s8, shown, &labels, |c, day, r| {
            self.rings(
                c,
                r,
                t,
                shown * if day > self.today { 0.6 } else { 1. },
                |i| {
                    let known = self.value_on(day, i).is_some() || day > self.today;
                    (known.then(|| self.part_on(day, i).min(1.)), false)
                },
            );
        });
    }
    /// The square of the rings in the layout in use.
    fn ring_place(&self, t: &Theme) -> Rect {
        let s = t.spacing;
        let area = self.card.content(t);
        let line = font::line_height(t.type_scale.meta) + s.s1_5;
        match self.card.size() {
            GlanceSize::Small => {
                let below = if self.card.state().is_live() {
                    0.
                } else {
                    line
                };
                let side = area.width.min(area.height - below);
                let y = area.y + (area.height - below - side) * 0.5;
                Rect::new(area.right() - side, y, side, side)
            }
            GlanceSize::Medium => {
                let side = area.height.min(area.width * 0.45);
                Rect::new(
                    area.right() - side,
                    area.center().y - side * 0.5,
                    side,
                    side,
                )
            }
            GlanceSize::Large => {
                let row = if self.row.is_empty() {
                    0.
                } else {
                    s.s8 + line + s.s1 * 3. + s.s3
                };
                let side = (area.height - row).min(area.width * 0.76);
                Rect::new(area.right() - side, area.y, side, side)
            }
        }
    }
}

/// Width of the lines of `count` rings in a square, and the way from one ring to the next.
fn pen(side: f32, count: usize) -> (f32, f32) {
    let pitch = side * if count > 3 { 0.1 } else { 0.118 };
    (pitch * 0.78, pitch)
}

impl Widget for ActivityRings {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.fills.iter().any(Fill::pending)
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        self.aim();
        let size = self.card.begin(r, ctx);
        let area = self.card.content(t);
        let large = size == GlanceSize::Large && !self.days.is_empty();
        let place = if large {
            let high = Days::height(t.spacing.s8, ctx);
            Rect::new(area.x, area.bottom() - high, area.width, high)
        } else {
            Rect::ZERO
        };
        self.row.place(place, self.days.len(), self.today, ctx);
        if !large && !self.days.is_empty() {
            // Where nobody can choose a day, it is today.
            self.row.at = self.today;
            self.aim();
        }
        let rings = self.ring_place(t);
        self.card.part(RINGS, rings, ctx);
        let name = display_text(&self.words.name).into_owned();
        let mut text = format!("{}, {}", self.day_name(), self.spoken(self.row.at));
        if let Some(words) = self.card.state().words() {
            text = format!("{words}, {text}");
        }
        let node = LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(display_text(&text)),
            )
            .with_contrast(self.card.state().ink(t), t.palette.surface, true);
        if !large {
            return node;
        }
        let names: Vec<_> = (0..self.days.len())
            .map(|i| format!("{}, {}", self.days[i].name, self.spoken(i)))
            .collect();
        node.with_children(vec![self.row.node(self.id, &self.words.days, &names, t)])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.rings(c, self.card.drawn(RINGS), t, 1., |i| {
            let known = self.value(i).is_some();
            let part = self.fills[i].value(t);
            (known.then_some(part), part >= 1.)
        });
        match self.card.size() {
            GlanceSize::Small => self.paint_small(c, t),
            GlanceSize::Medium => self.paint_medium(c, t),
            GlanceSize::Large => self.paint_large(c, ctx),
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        if let Some((own, changed)) = self.row.event(e, ctx.is_focused(self.id)) {
            response = own;
            if changed {
                self.changed = Some(self.row.at);
                self.aim();
            }
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            response.request_tick |= self.card.is_moving();
        }
        for fill in &mut self.fills {
            response = response.merge(fill.tick(e, ctx));
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let Some((response, changed)) = self.row.action(self.id, target, action) else {
            return EventResponse::IGNORED;
        };
        if changed {
            self.changed = Some(self.row.at);
            self.aim();
        }
        EventResponse {
            request_tick: changed,
            ..response
        }
    }
}
