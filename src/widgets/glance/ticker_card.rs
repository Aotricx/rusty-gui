//! A price and its day: yesterday's price is the level of the sea, and today's rises out of it as
//! land or stays under water.
use super::home_parts::{
    Act, Controls, DETAIL, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, cool,
    light, of_hue, paper, text, tick, warm,
};
use super::line::smooth as curve;
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon};
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};

/// Whether a price can move at the moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MarketStage {
    /// It is traded now.
    #[default]
    Open,
    /// It is not, and the last price stands. The words say when it goes on: "Opens Mon 9:00".
    Closed(String),
}

/// The words of a [`TickerCard`].
#[derive(Clone, Debug)]
pub struct TickerWords {
    /// While nothing is traded.
    pub closed: String,
    /// Name of the control that goes along the day.
    pub day: String,
    /// Below the values in the large layout: what the holding is worth, how that changed today,
    /// and the lowest and the highest price of the day.
    pub facts: [String; 4],
    /// An amount of money or points.
    pub price: fn(f64) -> String,
    /// A change of a price, with its sign.
    pub change: fn(f64) -> String,
    /// A change in percent, with its sign.
    pub percent: fn(f64) -> String,
}
impl Default for TickerWords {
    fn default() -> Self {
        fn sign(v: f64) -> &'static str {
            if v < 0. { "−" } else { "+" }
        }
        Self {
            closed: "Closed".into(),
            day: "Day".into(),
            facts: ["Yours", "Today", "Low", "High"].map(Into::into),
            price: |v| format!("{v:.2}"),
            change: |v| format!("{}{:.2}", sign(v), v.abs()),
            percent: |v| format!("{}{:.1} %", sign(v), v.abs()),
        }
    }
}

const DAY: usize = 0;

/// What something costs and how its day went, with what a person has of it.
///
/// Everything on it comes from you. It says when the market is closed, and marks prices that
/// come late with [`Self::with_delay`]. The card gives no advice.
#[derive(Debug)]
pub struct TickerCard {
    id: WidgetId,
    card: GlanceCard,
    name: String,
    symbol: String,
    before: f64,
    points: Vec<(u16, f64)>,
    hours: (u16, u16),
    stage: MarketStage,
    delay: Option<String>,
    holding: Option<f64>,
    words: TickerWords,
    controls: Controls,
    story: Story,
    /// The point a person looks at.
    at: Option<usize>,
    /// The last price, which glides to a new one.
    last: Animated<f32>,
}
impl TickerCard {
    /// The name of a thing and its price at the end of the day before.
    pub fn new(name: impl Into<String>, before: f64) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            name: name.into(),
            symbol: String::new(),
            before,
            points: Vec::new(),
            hours: (540, 1050),
            stage: MarketStage::Open,
            delay: None,
            holding: None,
            words: TickerWords::default(),
            controls: Controls::default(),
            story: Story::default(),
            at: None,
            last: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
        }
    }
    /// The short name.
    #[must_use]
    pub fn with_symbol(mut self, symbol: impl Into<String>) -> Self {
        self.symbol = symbol.into();
        self
    }
    /// When trading begins and ends, in minutes after midnight.
    #[must_use]
    pub fn with_hours(mut self, open: u16, close: u16) -> Self {
        self.hours = (open, close.max(open + 1));
        self
    }
    /// The prices of the day so far, each with its minute after midnight.
    #[must_use]
    pub fn with_day(mut self, prices: impl IntoIterator<Item = (u16, f64)>) -> Self {
        self.set_day(prices);
        self
    }
    /// How much of it the person has.
    #[must_use]
    pub fn with_holding(mut self, amount: f64) -> Self {
        self.holding = Some(amount).filter(|x| x.is_finite());
        self
    }
    /// Whether it is traded now.
    #[must_use]
    pub fn with_stage(mut self, stage: MarketStage) -> Self {
        self.stage = stage;
        self
    }
    /// The prices come late. The words stand on the picture in every size: "15 min late".
    #[must_use]
    pub fn with_delay(mut self, words: impl Into<String>) -> Self {
        self.delay = Some(words.into());
        self
    }
    /// Your own words and number formats.
    #[must_use]
    pub fn with_words(mut self, words: TickerWords) -> Self {
        self.words = words;
        self
    }
    /// All prices of the day so far.
    pub fn set_day(&mut self, prices: impl IntoIterator<Item = (u16, f64)>) {
        self.points = prices.into_iter().filter(|p| p.1.is_finite()).collect();
        self.points.sort_by_key(|p| p.0);
        self.at = self.at.filter(|i| *i < self.points.len());
    }
    /// A new price at a minute after midnight. One of the same minute replaces the last.
    pub fn push(&mut self, minute: u16, price: f64) {
        if !price.is_finite() || self.points.last().is_some_and(|p| p.0 > minute) {
            return;
        }
        self.points.retain(|p| p.0 != minute);
        self.points.push((minute, price));
    }
    /// The market opened or closed.
    pub fn set_stage(&mut self, stage: MarketStage) {
        self.stage = stage;
    }
    /// The last price.
    #[must_use]
    pub fn price(&self) -> Option<f64> {
        self.points.last().map(|p| p.1)
    }
    /// The minute and the price a person looks at.
    #[must_use]
    pub fn looked_at(&self) -> Option<(u16, f64)> {
        self.at.and_then(|i| self.points.get(i)).copied()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value() && !self.points.is_empty()
    }
    fn shown(&self) -> Option<(u16, f64)> {
        self.looked_at()
            .or(self.points.last().copied())
            .filter(|_| self.known())
    }
    fn percent(&self, price: f64) -> f64 {
        if self.before == 0. {
            0.
        } else {
            (price - self.before) / self.before.abs() * 100.
        }
    }
    fn act(&mut self, act: Act) {
        let last = self.points.len().saturating_sub(1);
        let at = self.at.unwrap_or(last);
        match act {
            Act::Drag(_, pos) => {
                let minute = self.minute_at(self.card.drawn(PICTURE), pos.x);
                let far = |p: &(usize, &(u16, f64))| (f32::from(p.1.0) - minute).abs();
                let near = self.points.iter().enumerate();
                let near = near.min_by(|a, b| far(a).total_cmp(&far(b)));
                self.at = near.map(|(i, _)| i);
            }
            // The hand leaves, and the price of now comes back.
            Act::Drop(_) | Act::Undo(_) => self.at = None,
            Act::Step(_, n) => {
                let to = (at as f64 + n).clamp(0., last as f64) as usize;
                self.at = Some(to).filter(|i| *i != last);
            }
            Act::End(_, end) => self.at = (!end && last > 0).then_some(0),
            Act::Set(_, v) => {
                let to = v.round().clamp(0., last as f64) as usize;
                self.at = Some(to).filter(|i| *i != last);
            }
            Act::Press(_) => {}
        }
    }

    /// The part of the day at a minute, from 0 to 1.
    fn part(&self, minute: f32) -> f32 {
        let (from, to) = (f32::from(self.hours.0), f32::from(self.hours.1));
        ((minute - from) / (to - from)).clamp(0., 1.)
    }
    fn minute_at(&self, r: Rect, x: f32) -> f32 {
        let (from, to) = (f32::from(self.hours.0), f32::from(self.hours.1));
        from + (to - from) * ((x - r.x) / (r.width * 0.97).max(1.)).clamp(0., 1.)
    }
    /// The lowest and the highest price on the picture. A quiet day looks quiet.
    fn range(&self) -> (f64, f64) {
        let prices = self.points.iter().map(|p| p.1);
        let low = prices.clone().fold(self.before, f64::min);
        let high = prices.fold(self.before, f64::max);
        let least = self.before.abs() * 0.012;
        let more = ((least - (high - low)) * 0.5).max(0.);
        (low - more, high + more)
    }
    fn time(&self, minute: u16) -> String {
        crate::locale::current().minutes(minute)
    }
    fn value(&self) -> String {
        self.shown()
            .map_or_else(|| "–".into(), |(_, price)| (self.words.price)(price))
    }
    /// The change, and what else is to say about the price.
    fn about(&self) -> (String, String) {
        let Some((minute, price)) = self.shown() else {
            return Default::default();
        };
        let change = (self.words.percent)(self.percent(price));
        let note = if self.at.is_some() {
            self.time(minute)
        } else {
            String::new()
        };
        (change, note)
    }
    fn facts(&self) -> Vec<(String, &str)> {
        if !self.known() {
            return Vec::new();
        }
        let [yours, today, lowest, highest] = &self.words.facts;
        let mut facts = Vec::new();
        let price = self.price().unwrap_or(self.before);
        if let Some(amount) = self.holding {
            facts.push(((self.words.price)(amount * price), yours.as_str()));
            let won = amount * (price - self.before);
            facts.push(((self.words.change)(won), today.as_str()));
        } else {
            let change = price - self.before;
            facts.push(((self.words.change)(change), today.as_str()));
        }
        let prices = self.points.iter().map(|p| p.1);
        let low = prices.clone().fold(f64::INFINITY, f64::min);
        let high = prices.fold(f64::NEG_INFINITY, f64::max);
        let say = self.words.price;
        facts.push((say(low), lowest.as_str()));
        facts.push((say(high), highest.as_str()));
        facts
    }
    fn told(&self) -> Told {
        let (change, note) = self.about();
        let join = |a: &str, b: &str| {
            let parts: Vec<_> = [a, b].into_iter().filter(|x| !x.is_empty()).collect();
            parts.join(" · ")
        };
        let opens = match &self.stage {
            MarketStage::Closed(words) => words.clone(),
            MarketStage::Open => String::new(),
        };
        let short = if self.symbol.is_empty() {
            &self.name
        } else {
            &self.symbol
        };
        Told {
            name: self.name.clone(),
            value: self.value(),
            short: join(short, &change),
            more: join(&change, &note),
            detail: join(&self.symbol, &opens),
        }
    }
    fn summary(&self) -> String {
        let mut parts = vec![self.name.clone(), self.value()];
        let (change, _) = self.about();
        parts.push(change);
        if let MarketStage::Closed(words) = &self.stage {
            parts.extend([self.words.closed.clone(), words.clone()]);
        }
        parts.extend(self.delay.clone());
        let facts = self.facts();
        parts.extend(facts.iter().map(|(value, word)| format!("{word} {value}")));
        parts.extend(self.card.state().words().map(Into::into));
        parts.retain(|p| !p.is_empty());
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.story = Story::arrange(&mut self.card, r, ctx, Wants::default());
        self.controls.start();
        if self.points.len() < 2 || !self.known() {
            return;
        }
        let last = self.points.len() - 1;
        let at = self.at.unwrap_or(last);
        let (minute, price) = self.points[at];
        let said = format!("{}, {}", self.time(minute), (self.words.price)(price));
        let deed = Deed::Turn([at as f64, 0., last as f64, 1.], said);
        let place = self.card.drawn(PICTURE);
        let name = self.words.day.clone();
        // An old day can still be read.
        self.controls.add(DAY, place, name, deed, true);
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let closed = self.stage != MarketStage::Open;
        let blue = cool(t, 0.25).to_oklch().h;
        let tone = |light: f32, chroma: f32| state.tint(of_hue(t, blue, light, chroma), t);
        // By day a light sky, and a dark one when nothing moves.
        let (above, below) = match (dark, closed) {
            (true, false) => (tone(0.1, 0.05), tone(0.26, 0.07)),
            (true, true) => (tone(0.04, 0.02), tone(0.14, 0.04)),
            (false, false) => (tone(0.87, 0.055), tone(0.96, 0.02)),
            (false, true) => (tone(0.7, 0.06), tone(0.86, 0.04)),
        };
        fade(c, r, 0., &[(0., above), (0.75, below), (1., below)]);
        let large = self.card.size() == GlanceSize::Large;
        // In Large the words stand in the sky.
        let top = r.y + r.height * if large { 0.46 } else { 0.36 };
        let bottom = r.bottom() - r.height * 0.14;
        let (low, high) = self.range();
        let y = |price: f64| {
            let k = ((price - low) / (high - low).max(f64::MIN_POSITIVE)) as f32;
            bottom - (bottom - top) * k
        };
        let level = y(self.before);
        // The last price of a day stays away from the edge.
        let radius = r.height * if large { 0.026 } else { 0.036 };
        let x = |minute: f32| r.x + (r.width - radius * 2.4) * self.part(minute);

        let paper = state.tint(paper(t), t);
        if closed {
            let moon = Point::new(r.right() - r.height * 0.24, r.y + r.height * 0.2);
            // In the smaller ones the mark has a moon of its own.
            if large {
                let size = r.height * 0.055;
                light(
                    c,
                    r,
                    0.,
                    moon,
                    Point::new(size * 5., size * 5.),
                    paper,
                    0.35,
                );
                c.fill_circle(moon, size, paper);
            }
        } else if self.known() {
            // The sun is as high as the day is long, and goes down with the last trade.
            let part = self.points.last().map_or(0., |p| self.part(f32::from(p.0)));
            let high = (part * std::f32::consts::PI).sin();
            let y = level - (level - r.y) * (0.05 + if large { 0.42 } else { 0.5 } * high);
            let sun = Point::new(r.x + r.width * 0.84, y);
            let glow = state.tint(warm(t, 0.02), t);
            let reach = r.height * 0.7;
            light(
                c,
                r,
                0.,
                sun,
                Point::new(reach, reach),
                glow,
                if dark { 0.35 } else { 0.55 },
            );
            c.fill_circle(
                sun,
                r.height * 0.05,
                glow.mix(paper, if dark { 0.1 } else { 0.6 }),
            );
        }
        let up = self.price().is_none_or(|p| p >= self.before);
        let mut land = data_color(t, if up { 5 } else { 7 }).to_oklch();
        land.l = if dark { 0.64 } else { 0.66 };
        land.c = land.c.min(0.16);
        let land = state.tint(Color::from_oklch(land), t);
        let sea = match (dark, closed) {
            (true, false) => tone(0.2, 0.08),
            (true, true) => tone(0.14, 0.055),
            (false, false) => tone(0.7, 0.09),
            (false, true) => tone(0.58, 0.075),
        };
        let water = Rect::new(r.x, level, r.width, r.bottom() - level);
        c.fill_rect(water, sea);
        if self.known() {
            let glide = |i: usize, price: f64| {
                if i + 1 == self.points.len() {
                    f64::from(self.last.value())
                } else {
                    price
                }
            };
            let points = self.points.iter().enumerate();
            let points: Vec<_> = points
                .map(|(i, &(minute, price))| Point::new(x(f32::from(minute)), y(glide(i, price))))
                .collect();
            let line = curve(&points);
            self.paint_land(c, r, &line, level, (land, sea), t);
            // Where it is now, or where a person looks.
            let (at, price) = self.shown().unwrap_or_default();
            let looks = self.at.is_some();
            let dot = Point::new(
                x(f32::from(at)),
                y(if looks {
                    price
                } else {
                    f64::from(self.last.value())
                }),
            );
            if looks {
                let line = t.palette.text.with_alpha(0.5);
                c.draw_line(
                    Point::new(dot.x, r.y),
                    Point::new(dot.x, r.bottom()),
                    1.,
                    line,
                );
            }
            let reach = radius * 6.;
            light(
                c,
                r,
                0.,
                dot,
                Point::new(reach, reach),
                land.mix(paper, 0.5),
                0.6,
            );
            c.fill_circle(dot, radius * 1.7, paper);
            c.fill_circle(dot, radius, land);
        }
    }
    fn paint_land(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        line: &[Point],
        level: f32,
        (land, sea): (Color, Color),
        t: &Theme,
    ) {
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            return;
        };
        let dark = t.mode == ThemeMode::Dark;
        let shade = t.palette.neutral_scale.step(if dark { 1 } else { 12 });
        let paper = self.card.state().tint(paper(t), t);
        // Under water, in the color of the water.
        let mut shape = line.to_vec();
        shape.push(Point::new(last.x, r.bottom()));
        shape.push(Point::new(first.x, r.bottom()));
        c.push_clip(Rect::new(r.x, level, r.width, r.bottom() - level));
        c.fill_polygon(&shape, land.mix(sea, 0.5));
        for pair in line.windows(2) {
            c.draw_line(pair[0], pair[1], 2., land.mix(paper, 0.2));
        }
        c.pop_clip();
        // Above it, in the light.
        let top = line.iter().fold(level, |y, p| y.min(p.y));
        c.push_clip(Rect::new(r.x, r.y, r.width, (level - r.y).max(0.)));
        c.fill_polygon(&shape, land);
        let high = (level - top).max(1.);
        // Its foot lies in the shade.
        const PARTS: usize = 12;
        for i in 0..PARTS {
            let from = top + high * (0.35 + 0.65 * i as f32 / PARTS as f32);
            c.push_clip(Rect::new(r.x, from, r.width, (level - from).max(0.)));
            c.fill_polygon(&shape, shade.with_alpha(0.02));
            c.pop_clip();
        }
        for pair in line.windows(2) {
            c.draw_line(pair[0], pair[1], 2.2, land.mix(paper, 0.55));
        }
        c.pop_clip();
        // What rises from the sea is seen in it.
        c.push_clip(Rect::new(r.x, level, r.width, r.bottom() - level));
        let mirror: Vec<_> = line
            .iter()
            .map(|p| Point::new(p.x, level + (level - p.y).max(0.) * 0.4))
            .chain([Point::new(last.x, level), Point::new(first.x, level)])
            .collect();
        c.fill_polygon(&mirror, land.with_alpha(0.28));
        c.pop_clip();
        c.fill_rect(
            Rect::new(r.x, level - 0.5, r.width, 1.),
            paper.with_alpha(0.55),
        );
    }
    /// Says in every size that nothing is traded, or that the prices are late.
    fn paint_mark(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        if !self.card.state().is_live() {
            return;
        }
        let (sign, words) = match (&self.stage, &self.delay) {
            (MarketStage::Closed(_), _) => (IconName::Moon, &self.words.closed),
            (_, Some(late)) => (IconName::Clock, late),
            _ => return,
        };
        let (s, a) = (t.spacing, t.type_scale);
        let high = font::line_height(a.label) + s.s1;
        let icon = a.label;
        let wide = font::measure_text(words, a.label, FontWeight::Medium)
            .width
            .ceil()
            + 1.;
        let whole = (wide + icon + s.s1 + s.s4).min(r.width - s.s2);
        let place = Rect::new(r.right() - s.s1_5 - whole, r.y + s.s1_5, whole, high);
        let round = CornerRadii::all(high * 0.5);
        c.fill_rounded_rect(place, round, t.palette.surface);
        c.stroke_rounded_rect(place, round, t.border_width(), t.palette.border);
        let mark = Rect::new(place.x + s.s2, place.center().y - icon * 0.5, icon, icon);
        let ink = t.palette.text;
        draw_icon(c, mark, sign, t.input_border_width(), ink);
        let x = mark.right() + s.s1;
        let row = Rect::new(x, place.y, place.right() - s.s1_5 - x, high);
        text(c, t, row, words, (a.label, FontWeight::Medium), ink, 0.);
    }
}

impl Widget for TickerCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.card.bounds().is_empty() {
            self.last.snap_to(self.price().unwrap_or_default() as f32);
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
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card.paint_picture(c, picture, None, t, |c, r| {
            self.paint_scene(c, r, t);
            self.paint_mark(c, r, t);
            if self.card.size() == GlanceSize::Large {
                let (s, a) = (t.spacing, t.type_scale);
                let ink = self.card.state().ink(t).with_alpha(seen);
                let first = font::line_height(a.display);
                let row = Rect::new(r.x + s.s2, r.y + s.s2, r.width * 0.6, first);
                let value = self.value();
                text(
                    c,
                    t,
                    row,
                    &value,
                    (a.display, FontWeight::SemiBold),
                    ink,
                    0.,
                );
                let row = Rect::new(row.x, row.bottom(), row.width, font::line_height(a.copy));
                text(
                    c,
                    t,
                    row,
                    &self.told().more,
                    (a.copy, FontWeight::Medium),
                    ink,
                    0.,
                );
            }
        });
        let mut told = self.told();
        let room = self.story.place(DETAIL).width;
        let wide = font::measure_text(&told.name, t.type_scale.copy, FontWeight::Medium).width;
        if self.card.size() == GlanceSize::Medium && wide > room && !self.symbol.is_empty() {
            told.name.clone_from(&self.symbol);
        }
        self.story.paint(c, &self.card, &told, t, seen);
        self.story
            .paint_facts(c, &self.card, &self.facts(), t, seen);
        if self.controls.look(self.id, DAY, ctx).focus {
            let round = CornerRadii::all(t.radii.xxl).inner(GlanceCard::margin(t));
            c.draw_focus_ring(picture, round, t.focus_width, 0., t.palette.focus);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
        }
        let last = self.price().unwrap_or_default() as f32;
        response = response.merge(tick(&mut self.last, last, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl TickerCard {
    fn moves(&self) -> bool {
        let last = self.price().unwrap_or_default() as f32;
        self.card.is_moving() || self.last.value() != last
    }
}
