//! The weather now, and how the day goes on.
use super::{line::*, scrub::Scrub, *};
use crate::{
    AccessAction,
    widgets::{Forecast, Sky, TemperatureUnit, WeatherPanel},
};

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const MORE: usize = 3;
const HOURS: usize = 4;

/// The words of a [`WeatherCard`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherWords {
    /// Spoken name of the card.
    pub name: String,
    /// Spoken name of the temperatures by hour.
    pub by_hour: String,
    /// Under the first hour.
    pub now: String,
    /// In front of the temperature one feels.
    pub feels: String,
    /// In front of the chance of rain or snow.
    pub rain: String,
    /// In front of the lowest temperature of the day.
    pub low: String,
    /// In front of the highest temperature of the day.
    pub high: String,
    /// Sun or moon between clouds.
    pub partly_cloudy: String,
    /// Fog.
    pub fog: String,
    /// Lightning and rain.
    pub thunderstorm: String,
    /// No clouds.
    pub clear: String,
    /// Clouds everywhere.
    pub cloudy: String,
    /// Rain.
    pub rainy: String,
    /// Snow.
    pub snow: String,
}
impl Default for WeatherWords {
    fn default() -> Self {
        Self {
            name: "Weather".into(),
            by_hour: "Temperature by hour".into(),
            now: "Now".into(),
            feels: "Feels like".into(),
            rain: "Rain".into(),
            low: "Low".into(),
            high: "High".into(),
            partly_cloudy: "Partly cloudy".into(),
            fog: "Fog".into(),
            thunderstorm: "Thunderstorm".into(),
            clear: "Clear".into(),
            cloudy: "Cloudy".into(),
            rainy: "Rain".into(),
            snow: "Snow".into(),
        }
    }
}
impl WeatherWords {
    fn sky(&self, sky: Sky) -> &str {
        match sky {
            Sky::PartlyCloudy => &self.partly_cloudy,
            Sky::Fog => &self.fog,
            Sky::Thunderstorm => &self.thunderstorm,
            Sky::Clear => &self.clear,
            Sky::Cloudy => &self.cloudy,
            Sky::Rain => &self.rainy,
            Sky::Snow => &self.snow,
        }
    }
}

/// The weather of a place: the sky as it is now, the temperature, and in the large size the hours
/// ahead. Go along them, and the sun and the moon travel over the picture.
pub struct WeatherCard {
    card: GlanceCard,
    id: WidgetId,
    words: WeatherWords,
    unit: Option<TemperatureUnit>,
    hours: Vec<Forecast>,
    /// The minutes since midnight before the first hour.
    clock: Glide,
    scrub: Scrub,
}
impl WeatherCard {
    /// The weather of now and of the hours that follow, one after the other. A single one is
    /// enough for the small and the medium size.
    pub fn new(hours: impl IntoIterator<Item = Forecast>) -> Self {
        let mut card = Self {
            card: GlanceCard::new(),
            id: WidgetId::next(),
            words: WeatherWords::default(),
            unit: None,
            hours: Vec::new(),
            clock: Glide::default(),
            scrub: Scrub::default(),
        };
        card.set_hours(hours);
        card
    }
    glance_accessors!();
    /// Sets the words of your language.
    #[must_use]
    pub fn with_words(mut self, words: WeatherWords) -> Self {
        self.words = words;
        self
    }
    /// Writes temperatures in this unit. Without it the region decides.
    #[must_use]
    pub fn with_unit(mut self, unit: TemperatureUnit) -> Self {
        self.unit = Some(unit);
        for hour in &mut self.hours {
            hour.set_unit(unit);
        }
        self
    }
    /// Replaces the weather, with the hour of now first.
    pub fn set_hours(&mut self, hours: impl IntoIterator<Item = Forecast>) {
        self.hours = hours.into_iter().collect();
        if let Some(unit) = self.unit {
            for hour in &mut self.hours {
                hour.set_unit(unit);
            }
        }
        self.scrub.at = self.scrub.at.filter(|i| *i < self.hours.len());
        self.clock = Glide::at(self.minute(self.scrub.at.unwrap_or(0)));
    }
    /// The hour that somebody looks at instead of now.
    #[must_use]
    pub fn looked_at(&self) -> Option<&Forecast> {
        self.hours.get(self.scrub.at?)
    }
    /// Shows the hour with this number, as if somebody looked at it, or now with `None`.
    pub fn look_at(&mut self, hour: Option<usize>) {
        self.scrub.at = hour.filter(|i| *i < self.hours.len());
        self.follow(0.);
    }
    fn shown(&self) -> Option<&Forecast> {
        self.looked_at().or(self.hours.first())
    }
    /// The minutes from the midnight before the first hour. They go on after the next midnight,
    /// so that the sun never runs backward.
    fn minute(&self, i: usize) -> f32 {
        let mut day = 0.;
        let mut last = 0;
        for hour in self.hours.iter().take(i + 1) {
            if hour.hour() < last {
                day += 1440.;
            }
            last = hour.hour();
        }
        day + f32::from(last) * 60.
    }
    fn sky_line(&self, hour: &Forecast) -> String {
        let sky = self.words.sky(hour.reading().sky);
        if self.scrub.at.is_none() {
            return sky.to_owned();
        }
        let time = crate::locale::current().hour(hour.hour());
        format!("{time}  ·  {sky}")
    }
    /// The highest and the lowest temperature of the day.
    fn range_line(&self, hour: &Forecast) -> String {
        let w = &self.words;
        hour.reading().range.map_or(String::new(), |(low, high)| {
            let (low, high) = (hour.degrees(low), hour.degrees(high));
            format!("{} {high}   {} {low}", w.high, w.low)
        })
    }
    /// What else is known about an hour, the most useful first.
    fn feels_line(&self, hour: &Forecast) -> String {
        let r = hour.reading();
        let rain = r.chance.filter(|n| *n > 0);
        let rain = rain.map(|n| format!("{} {n}%", self.words.rain));
        let feels = r.feels.map(|v| hour.degrees(v));
        let feels = feels.map(|v| format!("{} {v}", self.words.feels));
        rain.or(feels).unwrap_or_default()
    }
    fn say(&self, i: usize) -> String {
        let Some(hour) = self.hours.get(i) else {
            return String::new();
        };
        let r = hour.reading();
        let time = crate::locale::current().hour(hour.hour());
        let degrees = hour.degrees(r.celsius);
        let rain = r
            .chance
            .map_or(String::new(), |n| format!("{} {n}%", self.words.rain));
        spoken([&time, &degrees, self.words.sky(r.sky), &rain])
    }
    fn paint_sky(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let state = self.card.state();
        match self.shown().filter(|_| state.has_value()) {
            Some(hour) => {
                // The picture ends on this hill. In dark it is deeper than the card, or the lower
                // edge and its corners would be lost.
                let hill = match t.mode {
                    ThemeMode::Dark => {
                        let sea = crate::theme_presets::data_color(t, 2);
                        p.surface_sunken.mix(sea, 0.2)
                    }
                    ThemeMode::Light => p.text,
                };
                hour.draw_at(self.clock.value() % 1440., hill, c, r, t);
                if !state.is_live() {
                    c.fill_rect(r, p.surface.with_alpha(0.55));
                }
            }
            None => c.fill_rect(r, p.surface_sunken),
        }
    }
    /// The places of the hours on the curve: `r` is the room for the line.
    fn curve(&self, r: Rect) -> Vec<Point> {
        let all = || self.hours.iter().map(|h| h.reading().celsius as f32);
        let low = all().fold(f32::INFINITY, f32::min);
        let high = all().fold(f32::NEG_INFINITY, f32::max);
        let lift = r.height / (high - low).max(6.);
        let step = r.width / self.hours.len().saturating_sub(1).max(1) as f32;
        all()
            .enumerate()
            .map(|(i, v)| Point::new(r.x + step * i as f32, r.bottom() - (v - low) * lift))
            .collect()
    }
    /// Every how many hours there is a sign and a time.
    fn pace(&self) -> usize {
        self.hours.len().div_ceil(6).max(1)
    }
    fn paint_hours(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        if self.hours.len() < 2 || r.height < s.s8 || !state.has_value() {
            return;
        }
        let shown = self.card.arrival();
        let warm = state.tint(glance_color(t, 1), t);
        let blue = state.tint(glance_color(t, 0), t);
        let labels = font::line_height(a.meta);
        let signs = s.s6;
        let foot = r.bottom() - labels - s.s1;
        let top = r.y + signs + s.s2;
        let edge = s.s1;
        let inner = Rect::new(r.x + edge, top, r.width - edge * 2., foot - top - s.s3);
        let points = self.curve(inner);
        let step = inner.width / (points.len() - 1) as f32;
        let line = smooth(&points);
        area(c, &line, foot, warm);
        // The chance of rain stands at the foot, where it is worth a thought.
        let wide = (step * 0.45).clamp(2., s.s2);
        for (hour, at) in self.hours.iter().zip(&points) {
            let chance = f32::from(hour.reading().chance.unwrap_or(0)) / 100.;
            if chance >= 0.2 {
                let tall = ((foot - top) * 0.6 * chance).max(wide);
                let bar = Rect::new(at.x - wide * 0.5, foot - tall, wide, tall);
                let round = CornerRadii::all(wide * 0.5);
                c.fill_rounded_rect(bar, round, blue.with_opacity(0.75 * shown));
            }
        }
        stroke(c, &line, (t.focus_width, true), warm, r);
        let pace = self.pace();
        for (i, at) in points.iter().enumerate().step_by(pace) {
            // The first and the last stay inside the card.
            let half = s.s5;
            let x = at.x.clamp(r.x + half - s.s2, r.right() - half + s.s2);
            let sign = Rect::new(x - half, r.y, half * 2., signs);
            WeatherPanel::sign(c, sign, &self.hours[i], t);
            let row = Rect::new(x - half * 1.5, foot + s.s1, half * 3., labels);
            let time = if i == 0 {
                self.words.now.clone()
            } else {
                crate::locale::current().hour(self.hours[i].hour())
            };
            let wide = font::measure_text(&time, a.meta, FontWeight::Regular).width;
            let left = (x - wide * 0.5).clamp(r.x, (r.right() - wide).max(r.x));
            let row = Rect::new(left, row.y, wide + 1., labels);
            let ink = p.muted.with_opacity(shown);
            line_label(c, row, &time, a.meta, FontWeight::Regular, ink, false);
        }
        let looked = self.scrub.at.is_some();
        if let Some(at) = points.get(self.scrub.at.unwrap_or(0)) {
            let ink = if looked { p.text } else { warm };
            if looked {
                let ends = [Point::new(at.x, top - s.s1), Point::new(at.x, foot)];
                c.draw_line(ends[0], ends[1], t.input_border_width(), ink);
            }
            c.fill_circle(*at, s.s1_5 + t.border_width(), p.surface);
            c.fill_circle(*at, s.s1 + t.border_width() * 0.5, ink);
        }
        self.scrub.paint_focus(c, self.id, ctx);
    }
    /// Takes the sun to the hour one looks at.
    fn follow(&mut self, lasts: f32) {
        let to = self.minute(self.scrub.at.unwrap_or(0));
        if to != self.clock.target() {
            if lasts > 0. {
                self.clock.go(to, lasts);
            } else {
                self.clock = Glide::at(to);
            }
        }
    }
}
impl Widget for WeatherCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(bounds, ctx);
        let words = self.card.content(t);
        let area = bounds.inset(Insets::all(GlanceCard::margin(t)));
        let line = font::line_height;
        let (picture, title, detail);
        let (mut more, mut hours) = (Rect::ZERO, Rect::ZERO);
        match size {
            GlanceSize::Small => {
                let y = words.bottom() - line(a.meta);
                detail = Rect::new(words.x, y, words.width, line(a.meta));
                let y = y - line(a.heading);
                title = Rect::new(words.x, y, words.width, line(a.heading));
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
            }
            GlanceSize::Medium => {
                let width = (words.width * 0.42).round();
                title = Rect::new(words.x, words.y, width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), width, line(a.copy));
                let tall = line(a.meta) * 2. + s.s0_5;
                more = Rect::new(words.x, words.bottom() - tall, width, tall);
                let x = words.x + width + s.s2;
                picture = Rect::new(x, area.y, area.right() - x, area.height);
            }
            GlanceSize::Large => {
                let tall = s.s8 * 3. + s.s5;
                hours = Rect::new(words.x, words.bottom() - tall, words.width, tall);
                let y = hours.y - s.s4 - line(a.copy);
                let width = (words.width * 0.55).round();
                detail = Rect::new(words.x, y, width, line(a.copy));
                title = Rect::new(words.x, y - line(a.display), width, line(a.display));
                let x = detail.right();
                let tall = detail.bottom() - title.y;
                more = Rect::new(x, title.y, words.right() - x, tall);
                picture = Rect::new(area.x, area.y, area.width, title.y - s.s3 - area.y);
            }
        }
        for (key, place) in [
            (PICTURE, picture),
            (TITLE, title),
            (DETAIL, detail),
            (MORE, more),
            (HOURS, hours),
        ] {
            self.card.part(key, place, ctx);
        }
        let count = if self.card.state().has_value() && self.hours.len() > 1 {
            self.hours.len()
        } else {
            0
        };
        self.scrub.place(hours, count);
        // Without the hours one sees now, also in the sky.
        if self.scrub.at.is_none() && !self.clock.is_moving() {
            self.follow(0.);
        }
        let state = self.card.state();
        let mut said = Vec::new();
        if let Some(hour) = self.hours.first() {
            let r = hour.reading();
            said.push(r.place.to_owned());
            if state.has_value() {
                said.push(self.say(0));
                said.push(self.range_line(hour).replace("   ", ", "));
            }
        }
        said.extend(state.words().map(String::from));
        let mut children = Vec::new();
        if !self.scrub.area.is_empty() {
            let what = (self.words.by_hour.as_str(), count);
            // Nobody looks at another hour yet, so it begins with now.
            let mut now = Scrub::default();
            now.place(hours, count);
            now.at = self.scrub.at.or(Some(0));
            children.push(now.node(self.id, what, |i| self.say(i), t));
        }
        let p = &t.palette;
        LayoutNode::new(self.id, &self.words.name, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.words.name.as_str()]))
                    .described(spoken(said.iter().map(String::as_str))),
            )
            .with_contrast(p.muted, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        self.card
            .paint_picture(c, self.card.drawn(PICTURE), None, t, |c, r| {
                self.paint_sky(c, r, t);
            });
        let small = self.card.size() == GlanceSize::Small;
        let bold = FontWeight::SemiBold;
        let hour = self.shown().filter(|_| state.has_value());
        let degrees = hour.map_or("\u{2013}".into(), |h| h.degrees(h.reading().celsius));
        let tall = if small { a.heading } else { a.display };
        let title = self.card.drawn(TITLE);
        line_label(c, title, &degrees, tall, bold, state.ink(t), false);
        let sky = hour.map_or(String::new(), |h| self.sky_line(h));
        let low = if small { a.meta } else { a.copy };
        let detail = self.card.drawn(DETAIL);
        self.card.paint_detail(c, detail, &sky, low, p.muted, t);
        let more = self.card.drawn(MORE);
        if let Some(hour) = self.shown().filter(|_| !more.is_empty()) {
            let shown = self.card.arrival();
            let (ink, quiet) = (
                state.ink(t).with_opacity(shown),
                p.muted.with_opacity(shown),
            );
            let place = hour.reading().place;
            let range = if state.has_value() {
                self.range_line(hour)
            } else {
                String::new()
            };
            let row = font::line_height(a.meta);
            let regular = FontWeight::Regular;
            if self.card.size() == GlanceSize::Medium {
                let at = Rect::new(more.x, more.y, more.width, row);
                line_label(c, at, place, a.meta, bold, ink, false);
                let at = Rect::new(more.x, more.bottom() - row, more.width, row);
                line_label(c, at, &range, a.meta, regular, quiet, false);
            } else {
                // Beside the number and the sky, on the same lines.
                let first = title.center().y - font::line_height(a.copy) * 0.5;
                let at = Rect::new(more.x, first, more.width, font::line_height(a.copy));
                right_label(c, at, place, (a.copy, bold), ink);
                let at = Rect::new(more.x, detail.y, more.width, detail.height);
                let line = if self.scrub.at.is_some() {
                    self.feels_line(hour)
                } else {
                    range
                };
                right_label(c, at, &line, (a.copy, regular), quiet);
            }
        }
        self.paint_hours(c, self.card.drawn(HOURS), ctx);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.clock.is_moving()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let motion = &ctx.theme.motion;
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            self.card.advance(*dt_ms, motion);
            self.clock.advance(*dt_ms, motion);
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let r = self.scrub.area.inflate(-ctx.theme.spacing.s1);
        let last = self.hours.len().saturating_sub(1);
        let count = self.hours.len();
        // From now one goes on to the next hour, not to the last one.
        let first = matches!(
            e,
            Event::KeyDown {
                key: Key::ArrowRight | Key::ArrowUp | Key::ArrowLeft | Key::ArrowDown,
                ..
            }
        );
        if first && ctx.is_focused(self.id) && self.scrub.at.is_none() {
            self.scrub.at = Some(0);
        }
        let hit = |x: f32| {
            let part = ((x - r.x) / r.width.max(1.)).clamp(0., 1.);
            (count > 0).then_some((part * last as f32).round() as usize)
        };
        let mut response = self.scrub.event(e, ctx.is_focused(self.id), count, hit);
        // Under a hand the sun glides, with keys it is there at once.
        let by_key = matches!(e, Event::KeyDown { .. });
        let lasts = if by_key || motion.reduced {
            0.
        } else {
            motion.normal_ms
        };
        self.follow(lasts);
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let steps = matches!(action, AccessAction::Increment | AccessAction::Decrement);
        if steps && self.scrub.at.is_none() && !self.scrub.area.is_empty() {
            self.scrub.at = Some(0);
        }
        let response = self.scrub.action((self.id, id), action, self.hours.len());
        self.follow(0.);
        response
    }
}
