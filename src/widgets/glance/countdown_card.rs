//! The days to something that matters: an island that comes nearer over the sea.
use super::home_parts::{
    Act, Controls, DETAIL, Deed, PICTURE, TITLE, card_access, card_methods, cool, light, of_hue,
    paper, shape, text, tick, warm,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, civil::CivilDateTime, font, prelude::*, theme_presets::data_color};

/// What stands on the island of a day on a [`CountdownCard`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BigDayKind {
    /// Anything: a lighthouse.
    #[default]
    Other,
    /// A holiday: palm trees.
    Holiday,
    /// A birthday or a party: balloons.
    Party,
    /// A new home, or coming back: a house with light in its windows.
    Home,
    /// A goal, such as a race or an exam: a flag on a hill.
    Goal,
}

/// A day that somebody looks forward to.
#[derive(Clone, Debug)]
pub struct BigDay {
    name: String,
    date: SimpleDate,
    from: Option<SimpleDate>,
    kind: BigDayKind,
}
impl BigDay {
    /// What it is and when.
    pub fn new(name: impl Into<String>, date: SimpleDate) -> Self {
        Self {
            name: name.into(),
            date,
            from: None,
            kind: BigDayKind::Other,
        }
    }
    /// What stands on the island.
    #[must_use]
    pub fn with_kind(mut self, kind: BigDayKind) -> Self {
        self.kind = kind;
        self
    }
    /// The day the waiting began. The large layout says how much of the way is behind you.
    #[must_use]
    pub fn since(mut self, from: SimpleDate) -> Self {
        self.from = Some(from);
        self
    }
}

/// The words of a [`CountdownCard`].
#[derive(Clone, Debug)]
pub struct CountdownWords {
    /// On the day itself.
    pub today: String,
    /// Below the number: "days", "day".
    pub days: fn(i64) -> String,
    /// The same time in weeks: "6 weeks 2 days". An empty text leaves it out.
    pub weeks: fn(i64) -> String,
    /// How much of the way is behind you: "62 % of the way".
    pub way: fn(u8) -> String,
    /// When there is nothing to wait for.
    pub none: String,
    /// The date: "Fri, May 21".
    pub date: fn(SimpleDate) -> String,
}
impl Default for CountdownWords {
    fn default() -> Self {
        Self {
            today: "Today".into(),
            days: |n| if n == 1 { "day" } else { "days" }.into(),
            weeks: |n| {
                let part = |n: i64, word: &str| match n {
                    0 => String::new(),
                    1 => format!("1 {word}"),
                    n => format!("{n} {word}s"),
                };
                let (weeks, days) = (part(n / 7, "week"), part(n % 7, "day"));
                match (n < 14, days.is_empty()) {
                    (true, _) => String::new(),
                    (_, true) => weeks,
                    _ => format!("{weeks} {days}"),
                }
            },
            way: |part| format!("{part} % of the way"),
            none: "Nothing to wait for".into(),
            date: |date| {
                let at = civil(date);
                let day = crate::civil::weekday_abbrev(at.weekday());
                format!("{day}, {}", crate::locale::current().month_day(at))
            },
        }
    }
}
fn civil(date: SimpleDate) -> CivilDateTime {
    CivilDateTime {
        year: date.year,
        month: date.month,
        day: date.day,
        hour: 0,
        minute: 0,
        second: 0,
    }
}
fn days_between(from: SimpleDate, to: SimpleDate) -> i64 {
    civil(to).day_number() - civil(from).day_number()
}

/// Days that have a row in the large layout.
const ROWS: usize = 3;

/// How many days it is until something that matters. Its island grows as it comes nearer.
///
/// With several days the next one is shown, until a person chooses another.
#[derive(Debug)]
pub struct CountdownCard {
    id: WidgetId,
    card: GlanceCard,
    today: SimpleDate,
    days: Vec<BigDay>,
    words: CountdownWords,
    chosen: Option<usize>,
    controls: Controls,
    rows: Rect,
    /// How near the island is, from 0 to 1.
    near: Animated<f32>,
}
impl CountdownCard {
    /// The date of today and the days to come. Those that are over are left out.
    pub fn new(today: SimpleDate, days: impl IntoIterator<Item = BigDay>) -> Self {
        let mut days: Vec<_> = days.into_iter().collect();
        days.sort_by_key(|d| civil(d.date).day_number());
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            today,
            days,
            words: CountdownWords::default(),
            chosen: None,
            controls: Controls::default(),
            rows: Rect::ZERO,
            near: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
        }
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: CountdownWords) -> Self {
        self.words = words;
        self
    }
    /// A new day has begun.
    pub fn set_today(&mut self, today: SimpleDate) {
        self.today = today;
        let gone = |i: &usize| days_between(today, self.days[*i].date) < 0;
        if self.chosen.as_ref().is_some_and(gone) {
            self.chosen = None;
        }
    }
    /// The days until the one on the card, 0 on the day itself.
    #[must_use]
    pub fn days_left(&self) -> Option<i64> {
        self.shown().map(|i| self.left(i))
    }
    card_methods!();

    fn left(&self, i: usize) -> i64 {
        days_between(self.today, self.days[i].date)
    }
    fn to_come(&self) -> Vec<usize> {
        (0..self.days.len())
            .filter(|i| self.left(*i) >= 0)
            .collect()
    }
    fn shown(&self) -> Option<usize> {
        self.chosen.or(self.to_come().first().copied())
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(i) = act {
            self.chosen = Some(i);
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    /// Half as far away it looks about twice as large, and on the day one is there.
    fn aim(&self) -> f32 {
        let days = self.days_left().filter(|_| self.known());
        days.map_or(0., |d| (1. / (1. + d as f32 / 26.)).max(0.07))
    }
    /// The number and the word below it.
    fn count(&self, i: usize) -> (String, String) {
        match self.left(i) {
            _ if !self.known() => ("–".into(), String::new()),
            0 => (self.words.today.clone(), String::new()),
            n => (n.to_string(), (self.words.days)(n)),
        }
    }
    fn say(&self, i: usize) -> String {
        let (number, word) = self.count(i);
        let gap = if word.is_empty() { "" } else { " " };
        format!("{number}{gap}{word}")
    }
    fn way(&self, i: usize) -> Option<u8> {
        let day = &self.days[i];
        let all = days_between(day.from?, day.date);
        let gone = all - self.left(i);
        (all > 0 && (0..=all).contains(&gone)).then(|| (gone * 100 / all) as u8)
    }
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        for i in self.to_come() {
            let day = &self.days[i];
            parts.push(format!("{} {}", day.name, self.say(i)));
            if self.known() {
                parts.push((self.words.date)(day.date));
            }
        }
        if parts.is_empty() {
            parts.push(self.words.none.clone());
        }
        parts.extend(self.card.state().words().map(Into::into));
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (area, inner) = (
            r.inset(Insets::all(GlanceCard::margin(t))),
            self.card.content(t),
        );
        let copy = font::line_height(a.copy);
        self.rows = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let second = font::line_height(a.meta);
                let first = font::line_height(a.copy_lg);
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, second);
            }
            GlanceSize::Medium => {
                // The sea fills the card, and the words stand in its sky.
                picture = area;
                let x = area.x + s.s3;
                let wide = area.width * 0.5;
                title = Rect::new(x, area.y + s.s2, wide, font::line_height(a.display));
                detail = Rect::new(x, title.bottom(), wide, copy);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                let rows = self.to_come().len().min(ROWS);
                if rows > 1 {
                    let row = if ctx.compact {
                        t.control_heights.touch
                    } else {
                        s.s8
                    };
                    let high = rows as f32 * row;
                    self.rows = Rect::new(area.x, bottom - high + s.s2, area.width, high);
                    bottom = self.rows.y - s.s2;
                }
                let first = font::line_height(a.heading);
                let y = bottom - first - s.s0_5 - copy;
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, copy);
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.controls.start();
        if self.rows.is_empty() {
            return;
        }
        for (n, i) in self.listed().into_iter().enumerate() {
            let deed = Deed::Pick(self.shown() == Some(i));
            let name = format!("{}, {}", self.days[i].name, self.say(i));
            self.controls.add(i, self.row(n), name, deed, self.known());
        }
    }
    /// The days with a row: the first ones, and the chosen one.
    fn listed(&self) -> Vec<usize> {
        let mut all = self.to_come();
        all.truncate(ROWS);
        all
    }
    fn row(&self, n: usize) -> Rect {
        let high = self.rows.height / self.listed().len().max(1) as f32;
        Rect::new(
            self.rows.x,
            self.rows.y + high * n as f32,
            self.rows.width,
            high,
        )
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let size = self.card.size();
        let blue = cool(t, 0.3).to_oklch().h;
        let tone = |light: f32, chroma: f32| state.tint(of_hue(t, blue, light, chroma), t);
        let near = self.near.value();
        let horizon = match size {
            GlanceSize::Small => r.y + r.height * 0.62,
            GlanceSize::Medium => r.y + r.height * 0.7,
            GlanceSize::Large => r.y + r.height * 0.7,
        };
        let (above, below) = if dark {
            (tone(0.05, 0.035), tone(0.24, 0.06))
        } else {
            (tone(0.82, 0.075), tone(0.95, 0.03))
        };
        let sky = Rect::new(r.x, r.y, r.width, horizon - r.y);
        fade(c, sky, 0., &[(0., above), (1., below)]);
        let x = match size {
            GlanceSize::Small => r.center().x,
            GlanceSize::Medium => r.x + r.width * 0.7,
            GlanceSize::Large => r.x + r.width * 0.64,
        };
        // A low sun behind the island. The nearer it is, the warmer the light.
        let sun = Point::new(x - r.height * 0.1, horizon);
        let glow = state.tint(warm(t, 0.18), t);
        let reach = r.height * (0.75 + 0.35 * near);
        let strength = if dark { 0.42 } else { 0.7 } * (0.65 + 0.35 * near);
        light(
            c,
            sky,
            0.,
            sun,
            Point::new(reach * 1.2, reach),
            glow,
            strength,
        );
        let disc = r.height * 0.11;
        c.push_clip(sky);
        let pale = state
            .tint(warm(t, 0.), t)
            .mix(paper(t), if dark { 0.25 } else { 0.5 });
        c.fill_circle(Point::new(sun.x, horizon - disc * 0.35), disc, pale);
        c.pop_clip();
        // The sea, lighter towards the horizon.
        let (far, close) = if dark {
            (tone(0.22, 0.07), tone(0.1, 0.045))
        } else {
            (tone(0.76, 0.085), tone(0.62, 0.105))
        };
        let water = Rect::new(r.x, horizon, r.width, r.bottom() - horizon);
        fade(c, water, 0., &[(0., far), (1., close)]);
        let path = Point::new(r.height * 0.42, r.height * 0.6);
        light(c, water, 0., sun, path, glow, if dark { 0.5 } else { 0.55 });
        for i in 0..26_u32 {
            // Glints that are longer where the water is nearer.
            let k = 0.06 + 0.9 * chance(i, 1) * chance(i, 5).max(0.25);
            let y = horizon + (r.bottom() - horizon) * k;
            let long = (3. + 17. * k) * (0.6 + 0.6 * chance(i, 3));
            let at = r.x + r.width * chance(i, 2);
            let ink = pale.with_alpha(if dark { 0.16 } else { 0.42 } * (0.5 + 0.5 * chance(i, 4)));
            let (a, b) = (Point::new(at - long, y), Point::new(at + long, y));
            c.draw_line(a, b, 0.7 + 0.9 * k, ink);
        }
        let Some(day) = self.shown().filter(|_| self.known()) else {
            return;
        };
        // The island stands on the water and comes down the picture as it comes nearer.
        let whole = match size {
            GlanceSize::Small => r.height * 0.66,
            GlanceSize::Medium => r.height * 0.7,
            GlanceSize::Large => r.height * 0.62,
        };
        // It stays inside the picture.
        let room = (r.right() - x).min(x - r.x) - 4.;
        let scale = (whole * near.powf(0.8) / 100.).min(room / 76.);
        let foot = horizon + (r.bottom() - horizon) * 0.42 * near.powi(2) + 0.5;
        let day = &self.days[day];
        let island = Island {
            foot: Point::new(x, foot),
            scale,
            // The air between makes it pale.
            haze: 0.62 * (1. - near).powi(2),
            air: below,
            dark,
        };
        island.paint(c, day.kind, state, t);
    }

    fn paint_words(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, r: Rect, seen: f32) {
        let t = ctx.theme;
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let bold = FontWeight::SemiBold;
        let ink = state.ink(t);
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let shown = self.shown();
        let (number, word) = shown.map(|i| self.count(i)).unwrap_or_default();
        let name = shown.map_or(self.words.none.as_str(), |i| &self.days[i].name);
        let date = shown.map(|i| (self.words.date)(self.days[i].date));
        let date = date.filter(|_| self.known()).unwrap_or_default();
        // The number stands large in the sky, with its word on the same line.
        let count = |c: &mut Canvas<'_>, at: Rect, size: f32| {
            text(
                c,
                t,
                at,
                &number,
                (size, bold),
                ink.with_alpha(seen.max(0.01)),
                0.,
            );
            let x = at.x + font::measure_text(&number, size, bold).width.ceil() + s.s1_5;
            let y = at.y + size * 0.16;
            let row = Rect::new(x, y, (at.right() - x).max(0.), at.height);
            text(
                c,
                t,
                row,
                &word,
                (a.copy, FontWeight::Medium),
                ink.with_alpha(seen),
                0.,
            );
        };
        match self.card.size() {
            GlanceSize::Small => {
                let words = shown.map_or_else(|| self.words.none.clone(), |i| self.say(i));
                text(c, t, title, &words, (a.copy_lg, bold), ink, 0.);
                let name = if shown.is_some() { name } else { "" };
                self.card.paint_detail(c, detail, name, a.meta, p.muted, t);
            }
            GlanceSize::Medium => {
                if shown.is_none() {
                    text(c, t, title, name, (a.heading, bold), ink, 0.);
                    self.card.paint_detail(c, detail, "", a.copy, p.text, t);
                    return;
                }
                count(c, title, a.display);
                let on = Rect::new(detail.x, detail.y, detail.width, detail.height);
                text(c, t, on, name, (a.copy, bold), p.text, 0.);
                let below = Rect::new(on.x, on.bottom(), on.width, on.height);
                self.card.paint_detail(c, below, &date, a.copy, p.text, t);
            }
            GlanceSize::Large => {
                let high = font::line_height(a.display);
                let on = Rect::new(r.x + s.s2, r.y + s.s2, r.width - s.s4, high);
                if shown.is_some() {
                    count(c, on, a.display);
                }
                let weeks = self.days_left().map(self.words.weeks).unwrap_or_default();
                if self.known() {
                    let below = Rect::new(on.x, on.bottom(), on.width, font::line_height(a.copy));
                    let words = (a.copy, FontWeight::Medium);
                    text(c, t, below, &weeks, words, ink.with_alpha(seen), 0.);
                }
                text(c, t, title, name, (a.heading, bold), p.text, 0.);
                let way = shown.and_then(|i| self.way(i)).filter(|_| self.known());
                let about = match way {
                    Some(way) => format!("{date} · {}", (self.words.way)(way)),
                    None => date,
                };
                self.card
                    .paint_detail(c, detail, &about, a.copy, p.muted, t);
                self.paint_rows(c, ctx, seen);
            }
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        if self.rows.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        for (n, i) in self.listed().into_iter().enumerate() {
            let row = self.row(n);
            let look = self.controls.look(self.id, i, ctx);
            let on = self.shown() == Some(i);
            let round = CornerRadii::all(t.radii.md);
            let field = row.inset(Insets::symmetric(0., s.s0_5));
            if on {
                let fill = super::home_parts::well(t).with_alpha(seen);
                c.fill_rounded_rect(field, round, fill);
            } else if look.hover {
                c.fill_rounded_rect(field, round, p.hover);
            }
            if look.focus {
                c.draw_focus_ring(field, round, t.focus_width, 0., p.focus);
            }
            let inner = row.inset(Insets::symmetric(s.s2, 0.));
            let words = self.say(i);
            let bold = FontWeight::SemiBold;
            let wide = font::measure_text(&words, a.copy, bold).width.ceil() + 1.;
            let ink = if on { p.text } else { p.muted }.with_alpha(seen);
            text(c, t, inner, &words, (a.copy, bold), ink, 1.);
            let name = Rect::new(
                inner.x,
                inner.y,
                (inner.width - wide - s.s2).max(0.),
                inner.height,
            );
            let weight = if on { bold } else { FontWeight::Regular };
            text(
                c,
                t,
                name,
                &self.days[i].name,
                (a.copy, weight),
                p.text.with_alpha(seen),
                0.,
            );
        }
    }
}

/// An island on a field of 100 high, drawn from the middle of its foot.
struct Island {
    foot: Point,
    scale: f32,
    haze: f32,
    air: Color,
    dark: bool,
}
impl Island {
    fn at(&self, x: f32, y: f32) -> Point {
        Point::new(self.foot.x + x * self.scale, self.foot.y - y * self.scale)
    }
    fn fill(&self, c: &mut Canvas<'_>, path: &str, color: Color) {
        for part in shape(path, |x, y| self.at(x, y), self.scale) {
            c.fill_polygon(&part, color.mix(self.air, self.haze));
        }
    }
    fn line(&self, c: &mut Canvas<'_>, [a, b]: [(f32, f32); 2], width: f32, color: Color) {
        let color = color.mix(self.air, self.haze);
        let width = (width * self.scale).max(0.6);
        c.draw_line(self.at(a.0, a.1), self.at(b.0, b.1), width, color);
    }
    fn dot(&self, c: &mut Canvas<'_>, (x, y): (f32, f32), radius: f32, color: Color) {
        let color = color.mix(self.air, self.haze);
        c.fill_circle(self.at(x, y), (radius * self.scale).max(0.4), color);
    }
    fn paint(&self, c: &mut Canvas<'_>, kind: BigDayKind, state: &GlanceState, t: &Theme) {
        let shade = t.palette.neutral_scale.step(if self.dark { 1 } else { 12 });
        let tone = |index: usize, light: f32, chroma: f32| {
            let mut color = data_color(t, index).to_oklch();
            color.l = if self.dark { light - 0.13 } else { light };
            color.c = color.c.min(chroma);
            state.tint(Color::from_oklch(color), t)
        };
        let sand = tone(1, 0.86, 0.07);
        let green = tone(5, 0.64, 0.13);
        let deep = green.mix(shade, 0.28);
        let white = state.tint(paper(t), t);
        // Its shadow and the foam on the water.
        self.fill(
            c,
            "M-74 0C-60 -7 60 -7 74 0C60 3 -60 3 -74 0Z",
            white.mix(self.air, 0.35),
        );
        self.fill(
            c,
            "M-66 0C-56 9 -30 12 0 12C32 12 58 9 67 0C50 -4 -50 -4 -66 0Z",
            sand,
        );
        match kind {
            BigDayKind::Holiday => {
                self.fill(
                    c,
                    "M-44 9C-30 20 -8 24 10 22C28 20 42 14 48 8C20 5 -20 5 -44 9Z",
                    green,
                );
                self.palm(c, (-8., 16.), 62., -1., (deep, green, tone(1, 0.55, 0.08)));
                self.palm(c, (14., 17.), 44., 1., (deep, green, tone(1, 0.5, 0.08)));
            }
            BigDayKind::Home => {
                self.fill(
                    c,
                    "M-54 7C-34 22 -10 26 8 25C30 24 46 15 55 7C20 3 -20 3 -54 7Z",
                    green,
                );
                self.fill(c, "M-20 22H20V48H-20Z", white);
                self.fill(c, "M4 22H20V48H4Z", white.mix(shade, 0.12));
                self.fill(c, "M10 56H16V72H10Z", white.mix(shade, 0.3));
                self.fill(c, "M-26 46H26L0 70Z", tone(7, 0.62, 0.16));
                self.fill(c, "M2 46H26L0 70Z", tone(7, 0.55, 0.16));
                let lamp = state.tint(warm(t, 0.02), t);
                self.fill(c, "M-15 32H-7V41H-15ZM8 32H16V41H8Z", lamp);
                self.fill(c, "M-4 23H4V38H-4Z", tone(0, 0.5, 0.1));
                self.tree(c, (-36., 14.), 24., (deep, green));
                self.tree(c, (36., 14.), 18., (deep, green));
            }
            BigDayKind::Party => {
                self.fill(
                    c,
                    "M-50 7C-32 19 -10 22 8 21C30 20 46 13 52 7C20 3 -20 3 -50 7Z",
                    green,
                );
                let hold = (0., 20.);
                let balloons = [
                    ((-22., 62.), 11., 6),
                    ((20., 66.), 11., 0),
                    ((-9., 78.), 12., 7),
                    ((10., 84.), 12., 1),
                    ((0., 58.), 11., 5),
                ];
                for ((x, y), r, _) in balloons {
                    let knot: (f32, f32) = (x, y - r * 1.2);
                    self.line(c, [hold, (x * 0.5, 42.)], 0.7, shade.mix(white, 0.4));
                    self.line(c, [(x * 0.5, 42.), knot], 0.7, shade.mix(white, 0.4));
                }
                for ((x, y), r, index) in balloons {
                    let color = tone(index, 0.7, 0.17);
                    let path = format!(
                        "M{} {}C{} {} {} {} {} {}C{} {} {} {} {} {}Z",
                        x,
                        y - r * 1.25,
                        x - r * 1.25,
                        y - r * 0.4,
                        x - r * 1.25,
                        y + r * 1.15,
                        x,
                        y + r * 1.15,
                        x + r * 1.25,
                        y + r * 1.15,
                        x + r * 1.25,
                        y - r * 0.4,
                        x,
                        y - r * 1.25
                    );
                    self.fill(c, &path, color);
                    self.dot(
                        c,
                        (x - r * 0.36, y + r * 0.45),
                        r * 0.2,
                        color.mix(white, 0.6),
                    );
                }
                self.fill(c, "M-9 13H9V25H-9Z", tone(4, 0.66, 0.15));
                self.fill(c, "M-1.6 13H1.6V25H-1.6Z", white);
            }
            BigDayKind::Goal => {
                self.fill(
                    c,
                    "M-56 6C-36 14 -20 52 0 56C18 58 34 18 57 6C20 2 -20 2 -56 6Z",
                    green,
                );
                self.fill(
                    c,
                    "M2 56C18 58 34 18 57 6C40 4 30 4 20 4C26 22 14 48 2 56Z",
                    deep,
                );
                // The way up.
                let way = [
                    (-34., 10.),
                    (-10., 16.),
                    (-20., 27.),
                    (2., 34.),
                    (-6., 45.),
                    (0., 55.),
                ];
                for pair in way.windows(2) {
                    self.line(c, [pair[0], pair[1]], 2.4, sand);
                }
                self.line(c, [(0., 54.), (0., 92.)], 1.8, shade.mix(white, 0.35));
                self.fill(
                    c,
                    "M0 91C10 96 16 86 27 90V74C16 70 10 80 0 75Z",
                    tone(7, 0.64, 0.18),
                );
            }
            BigDayKind::Other => {
                self.fill(
                    c,
                    "M-46 7C-30 20 -8 25 8 24C28 22 42 13 48 7C20 3 -20 3 -46 7Z",
                    green,
                );
                self.fill(c, "M-10 22H10L6.5 70H-6.5Z", white);
                self.fill(
                    c,
                    "M-9.1 34H9.1L8.3 46H-8.3ZM-7.4 58H7.4L6.6 70H-6.6Z",
                    tone(7, 0.62, 0.17),
                );
                self.fill(c, "M2 22H10L6.5 70H1.5Z", shade.with_alpha(0.12));
                self.fill(
                    c,
                    "M-9 70H9V73H-9ZM-6.5 83H6.5L0 90Z",
                    shade.mix(white, 0.3),
                );
                let lamp = state.tint(warm(t, 0.), t);
                let at = self.at(0., 78.);
                let reach = 34. * self.scale;
                let around = Rect::new(at.x - reach, at.y - reach, reach * 2., reach * 2.);
                light(c, around, 0., at, Point::new(reach, reach), lamp, 0.7);
                self.fill(c, "M-5 73H5V83H-5Z", lamp.mix(white, 0.35));
                self.tree(c, (28., 15.), 16., (deep, green));
            }
        }
    }
    fn tree(
        &self,
        c: &mut Canvas<'_>,
        (x, y): (f32, f32),
        high: f32,
        (deep, green): (Color, Color),
    ) {
        self.line(c, [(x, y), (x, y + high * 0.5)], high * 0.1, deep);
        self.dot(c, (x, y + high * 0.75), high * 0.42, deep);
        self.dot(c, (x - high * 0.08, y + high * 0.82), high * 0.34, green);
    }
    fn palm(
        &self,
        c: &mut Canvas<'_>,
        (x, y): (f32, f32),
        high: f32,
        lean: f32,
        (deep, green, wood): (Color, Color, Color),
    ) {
        let trunk = |k: f32| (x + lean * high * 0.2 * k * k, y + high * k);
        for i in 0..10 {
            let (a, b) = (i as f32 / 10., (i + 1) as f32 / 10.);
            self.line(c, [trunk(a), trunk(b)], high * (0.075 - 0.03 * a), wood);
        }
        let top = trunk(1.);
        // Leaves that hang from the top, the back ones first.
        let leaves = [
            (-0.52, 0.12, deep),
            (0.52, 0.12, deep),
            (0.12, 0.3, deep),
            (-0.5, -0.16, green),
            (0.5, -0.14, green),
            (-0.3, 0.26, green),
            (0.34, 0.24, green),
        ];
        for (dx, dy, color) in leaves {
            let end = (
                top.0 + dx * high * 0.86,
                top.1 + dy * high * 0.86 - high * 0.08,
            );
            let middle = ((top.0 + end.0) * 0.5, (top.1 + end.1) * 0.5 + high * 0.17);
            let under = (middle.0, middle.1 - high * 0.11);
            let path = format!(
                "M{} {}Q{} {} {} {}Q{} {} {} {}Z",
                top.0, top.1, middle.0, middle.1, end.0, end.1, under.0, under.1, top.0, top.1
            );
            self.fill(c, &path, color);
        }
        self.dot(
            c,
            (top.0 - high * 0.03, top.1 - high * 0.04),
            high * 0.045,
            wood,
        );
        self.dot(
            c,
            (top.0 + high * 0.04, top.1 - high * 0.05),
            high * 0.045,
            wood,
        );
    }
}

impl Widget for CountdownCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.card.bounds().is_empty() {
            let near = self.aim();
            self.near.snap_to(near);
        }
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        self.paint_words(c, ctx, picture, self.seen(t));
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.near.value() != self.aim()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
        }
        let near = self.aim();
        response = response.merge(tick(&mut self.near, near, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
