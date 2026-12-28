//! A reading of the body beside the range that is usual for somebody.
use super::home_parts::text;
use super::scrub::Scrub;
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon, glance_color, reading};
use crate::{AccessAction, font, prelude::*, untrusted::display_text};

const CHART: usize = 0;
const NUMBER: usize = 1;
const DETAIL: usize = 2;
const NAME: usize = 3;

/// An earlier reading.
#[derive(Clone, Debug, PartialEq)]
pub struct VitalPoint {
    /// Below the picture: "Mon".
    pub label: String,
    /// In full: "Monday, 8:10".
    pub name: String,
    /// The reading, or `None` where there is none.
    pub value: Option<f64>,
}
impl VitalPoint {
    /// A reading with a short label and its full name.
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        name: impl Into<String>,
        value: impl Into<Option<f64>>,
    ) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            value: value.into().filter(|v: &f64| v.is_finite()),
        }
    }
}

/// Where a reading lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VitalPlace {
    /// Below the usual range.
    Below,
    /// In the usual range.
    Within,
    /// Above the usual range.
    Above,
}

/// The words of [`VitalReading`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VitalWords {
    /// Below, within and above the usual range.
    pub places: [String; 3],
    /// Beside the usual range.
    pub usual: String,
    /// Beside the lowest reading.
    pub lowest: String,
    /// Beside the average.
    pub average: String,
    /// Beside the highest reading.
    pub highest: String,
    /// Spoken name of the picture.
    pub history: String,
    /// Said without a reading.
    pub no_reading: String,
}
impl Default for VitalWords {
    fn default() -> Self {
        Self {
            places: ["Below usual", "Usual", "Above usual"].map(String::from),
            usual: "Usual range".into(),
            lowest: "Lowest".into(),
            average: "Average".into(),
            highest: "Highest".into(),
            history: "Earlier readings".into(),
            no_reading: "No reading".into(),
        }
    }
}

type Format = Box<dyn Fn(f64) -> String>;

/// A reading of the body, such as a temperature or the oxygen in the blood, in three sizes. A band
/// shows the range that is usual, and a line of earlier readings runs through it. Large adds the
/// lowest, the average and the highest one, and every reading can be looked at.
///
/// The range comes from the app, and the card says only where a reading lies. A reading outside of
/// the range has a ring instead of a point, so that nobody has to compare heights.
///
/// ```
/// use rusty_gui::{VitalPlace, VitalReading};
/// let card = VitalReading::new("Temperature", 36.7, "°C").with_usual(36.2, 37.1);
/// assert_eq!(card.place(), Some(VitalPlace::Within));
/// ```
pub struct VitalReading {
    id: WidgetId,
    card: GlanceCard,
    words: VitalWords,
    name: String,
    unit: String,
    value: Option<f64>,
    usual: Option<(f64, f64)>,
    points: Vec<VitalPoint>,
    color: usize,
    scrub: Scrub,
    format: Format,
}
impl VitalReading {
    /// The newest reading with its name and unit, or `None` when there is none.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        value: impl Into<Option<f64>>,
        unit: impl Into<String>,
    ) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: VitalWords::default(),
            name: name.into(),
            unit: unit.into(),
            value: value.into().filter(|v: &f64| v.is_finite()),
            usual: None,
            points: Vec::new(),
            color: 2,
            scrub: Scrub::default(),
            format: Box::new(|v| format!("{v:.1}")),
        }
    }
    /// Always uses this layout instead of the one that fits the rectangle.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Uses this layout, or the one that fits the rectangle. The picture moves to its new place.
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
    /// The range that is usual for this person, from the app.
    #[must_use]
    pub fn with_usual(mut self, low: f64, high: f64) -> Self {
        let good = low.is_finite() && high.is_finite();
        self.usual = good.then(|| (low.min(high), low.max(high)));
        self
    }
    /// Earlier readings, the oldest first, at even distances. The last one is the newest.
    #[must_use]
    pub fn with_points(mut self, points: impl IntoIterator<Item = VitalPoint>) -> Self {
        self.set_points(points);
        self
    }
    /// The color of the line, by its place among the colors for data of the theme.
    #[must_use]
    pub fn with_color(mut self, index: usize) -> Self {
        self.color = index;
        self
    }
    /// Writes the numbers, such as `98` instead of `98.0`.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: VitalWords) -> Self {
        self.words = words;
        self
    }
    /// The newest reading.
    pub fn set_value(&mut self, value: impl Into<Option<f64>>) {
        self.value = value.into().filter(|v| v.is_finite());
    }
    /// See [`Self::with_points`].
    pub fn set_points(&mut self, points: impl IntoIterator<Item = VitalPoint>) {
        self.points = points.into_iter().collect();
    }
    /// Where the newest reading lies, if there are both a reading and a range.
    #[must_use]
    pub fn place(&self) -> Option<VitalPlace> {
        self.place_of(self.shown()?)
    }
    /// The earlier reading somebody looks at, by its place in the list.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.scrub.at
    }

    fn shown(&self) -> Option<f64> {
        self.value.filter(|_| self.card.state().has_value())
    }
    fn place_of(&self, value: f64) -> Option<VitalPlace> {
        let (low, high) = self.usual?;
        Some(if value < low {
            VitalPlace::Below
        } else if value > high {
            VitalPlace::Above
        } else {
            VitalPlace::Within
        })
    }
    fn place_word(&self, value: f64) -> Option<&str> {
        let place = self.place_of(value)?;
        Some(&self.words.places[place as usize])
    }
    fn written(&self, value: f64) -> String {
        format!("{} {}", (self.format)(value), self.unit)
            .trim_end()
            .into()
    }
    /// Lowest, average and highest of the earlier readings.
    fn sums(&self) -> Option<[f64; 3]> {
        let all: Vec<_> = self.points.iter().filter_map(|p| p.value).collect();
        let count = all.len();
        (count > 0).then(|| {
            let low = all.iter().copied().fold(f64::MAX, f64::min);
            let high = all.iter().copied().fold(f64::MIN, f64::max);
            [low, all.iter().sum::<f64>() / count as f64, high]
        })
    }
    fn point_text(&self, i: usize) -> String {
        let Some(point) = self.points.get(i) else {
            return self.words.no_reading.clone();
        };
        let value = match point.value {
            Some(value) => self.written(value),
            None => self.words.no_reading.clone(),
        };
        format!("{}  {value}", point.name)
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        match self.shown() {
            Some(value) => {
                parts.push(self.written(value));
                parts.extend(self.place_word(value).map(str::to_owned));
            }
            None => parts.push(self.words.no_reading.clone()),
        }
        if let Some((low, high)) = self.usual {
            let (low, high) = ((self.format)(low), self.written(high));
            parts.push(format!("{} {low}\u{2013}{high}", self.words.usual));
        }
        display_text(&parts.join(", ")).into_owned()
    }
    fn tone(&self, t: &Theme) -> Color {
        self.card.state().tint(glance_color(t, self.color), t)
    }
    /// Lowest and highest value of the picture, with air above and below.
    fn scale(&self) -> (f64, f64) {
        let ends = self.usual.map(|(a, b)| [a, b]);
        let all = self.points.iter().filter_map(|p| p.value);
        let all = all.chain(ends.into_iter().flatten()).chain(self.value);
        let (low, high) = all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        if low > high {
            return (0., 1.);
        }
        let air = ((high - low) * 0.18).max(high.abs() * 0.001).max(1e-6);
        // Below, there is room for the head of the line and no more.
        (low - air * 0.6, high + air)
    }
    fn x(&self, r: Rect, i: usize) -> f32 {
        let last = self.points.len().saturating_sub(1).max(1) as f32;
        // The head and its light stay inside.
        let edge = r.height.min(80.) * 0.14 + 2.;
        r.x + edge + (r.width - edge * 2.) * i as f32 / last
    }

    fn paint_chart(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (s, p) = (t.spacing, &t.palette);
        let color = self.tone(t);
        let (low, high) = self.scale();
        let y = |v: f64| r.bottom() - r.height * ((v - low) / (high - low)) as f32;
        let soft = if t.mode == ThemeMode::Dark {
            0.16
        } else {
            0.12
        };
        if let Some((from, to)) = self.usual {
            let (top, bottom) = (y(to), y(from));
            let band = Rect::new(r.x, top, r.width, (bottom - top).max(s.s0_5));
            let corners = CornerRadii::all(t.radii.md.min(band.height * 0.5));
            c.fill_rounded_rect(band, corners, p.surface.mix(color, soft));
        }
        if self.shown().is_none() {
            let middle = self.usual.map_or(r.center().y, |(a, b)| y((a + b) * 0.5));
            let count = (r.width / s.s3).floor().max(2.);
            for i in 0..count as usize {
                let x = r.x + r.width * (i as f32 + 0.5) / count;
                c.fill_circle(Point::new(x, middle), t.border_width(), p.border_strong);
            }
            return;
        }
        let large = self.card.size() == GlanceSize::Large;
        let wide = if large { s.s1 * 0.75 } else { s.s0_5 * 1.25 };
        let mut run = Vec::new();
        for i in 0..=self.points.len() {
            match self.points.get(i).and_then(|p| p.value) {
                Some(v) => run.push(Point::new(self.x(r, i), y(v))),
                None => {
                    reading::line(c, &flowing(&run), wide, color);
                    if let [alone] = run[..] {
                        c.fill_circle(alone, wide, color);
                    }
                    run.clear();
                }
            }
        }
        for (i, point) in self.points.iter().enumerate() {
            let Some(value) = point.value else { continue };
            let at = Point::new(self.x(r, i), y(value));
            let outside = self
                .place_of(value)
                .is_some_and(|p| p != VitalPlace::Within);
            let last = i + 1 == self.points.len();
            if last && self.card.state().is_live() {
                let reach = r.height.min(80.) * 0.14;
                c.fill_circle(at, reach, color.with_alpha(0.18));
            }
            let looked = self.scrub.at == Some(i);
            if outside || last || looked || large {
                let size = if last || looked {
                    wide * 1.9
                } else {
                    wide * 1.25
                };
                c.fill_circle(at, size + wide * 0.6, p.surface);
                c.fill_circle(at, size, color);
                if outside {
                    c.fill_circle(at, size * 0.5, p.surface);
                }
            }
        }
    }

    fn paint_story(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let shown = ((self.card.arrival() - 0.4) / 0.6).max(0.);
        let show = |ink: Color| p.surface.mix(ink, shown);
        let r = self.chart(t);
        let line = font::line_height(a.meta);
        let font = (a.meta, FontWeight::Regular);
        // The ends of the usual range beside its band.
        if let Some((from, to)) = self.usual {
            let (low, high) = self.scale();
            let y = |v: f64| r.bottom() - r.height * ((v - low) / (high - low)) as f32;
            let left = r.right() + s.s2;
            let wide = self.card.content(t).right() - left;
            let (mut top, mut foot) = (y(to), y(from) - line);
            if foot - top < line {
                let middle = (y(to) + y(from)) * 0.5;
                (top, foot) = (middle - line, middle);
            }
            for (v, y) in [(to, top), (from, foot)] {
                let row = Rect::new(left, y, wide, line);
                text(c, t, row, &(self.format)(v), font, show(p.muted), 0.);
            }
        }
        let mut free = r.x;
        for (i, point) in self.points.iter().enumerate() {
            let wide = font::measure_text(&point.label, a.meta, font.1).width;
            let left = self.x(r, i) - wide * 0.5;
            let left = left.clamp(r.x, (r.right() - wide).max(r.x));
            if left < free {
                continue;
            }
            free = left + wide + s.s2;
            let row = Rect::new(left, r.bottom() + s.s1, wide + 1., line);
            text(c, t, row, &point.label, font, show(p.muted), 0.);
        }
        if let Some(sums) = self.sums().filter(|_| self.shown().is_some()) {
            let area = self.card.content(t);
            let high = reading::fact_height(t);
            let wide = area.width / 3.;
            let w = &self.words;
            for (i, (name, v)) in [&w.lowest, &w.average, &w.highest]
                .into_iter()
                .zip(sums)
                .enumerate()
            {
                let left = area.x + wide * i as f32;
                let r = Rect::new(left, area.bottom() - high, wide - s.s2, high);
                let words = (name.as_str(), &*(self.format)(v), self.unit.as_str());
                reading::fact(c, r, words, self.card.state().ink(t), shown, t);
            }
        }
        if let Some(i) = self.scrub.at {
            let x = self.x(r, i);
            reading::bubble(c, r, self.scrub.area.y, x, &self.point_text(i), t);
        }
        self.scrub.paint_focus(c, self.id, ctx);
    }

    fn chart(&self, t: &Theme) -> Rect {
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
                let from = r.x + (r.width * 0.5).round();
                Rect::new(from, words.y, words.right() - from, words.height)
            }
            GlanceSize::Large => {
                let ends = self.usual.map_or(0., |(a_, b)| {
                    let wide = |v| {
                        let words = (self.format)(v);
                        font::measure_text(&words, a.meta, FontWeight::Regular).width
                    };
                    wide(a_).max(wide(b)) + s.s2 + 1.
                });
                let top = words.y + high + font::line_height(a.copy) + s.s8;
                let below = line + s.s1 + s.s3 + reading::fact_height(t);
                let bottom = words.bottom() - below;
                Rect::new(words.x, top, words.width - ends, bottom - top)
            }
        }
    }
}

/// A line through `points` without corners, that never leaves the heights of its neighbors.
fn flowing(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let slope = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        (b.y - a.y) / (b.x - a.x).max(1e-3)
    };
    let last = points.len() - 1;
    let lean = |i: usize| {
        if i == 0 {
            slope(0)
        } else if i == last {
            slope(last - 1)
        } else {
            let (a, b) = (slope(i - 1), slope(i));
            // Flat at a peak, and gentle beside a steep part.
            if a * b <= 0. {
                0.
            } else {
                2. * a * b / (a + b)
            }
        }
    };
    let mut way = vec![points[0]];
    for i in 0..last {
        let (a, b) = (points[i], points[i + 1]);
        let wide = b.x - a.x;
        let (from, to) = (lean(i) * wide, lean(i + 1) * wide);
        let steps = (wide / 2.).ceil().max(2.) as usize;
        for step in 1..=steps {
            let k = step as f32 / steps as f32;
            let (k2, k3) = (k * k, k * k * k);
            let y = a.y * (2. * k3 - 3. * k2 + 1.)
                + from * (k3 - 2. * k2 + k)
                + b.y * (3. * k2 - 2. * k3)
                + to * (k3 - k2);
            way.push(Point::new(a.x + wide * k, y));
        }
    }
    way
}

impl Widget for VitalReading {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let a = t.type_scale;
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
        let chart = self.chart(t);
        self.card.part(CHART, chart, ctx);
        let wide = if size == GlanceSize::Medium {
            chart.x - words.x - t.spacing.s3
        } else {
            words.width
        };
        self.card
            .part(NUMBER, Rect::new(words.x, top, wide, high), ctx);
        let line = Rect::new(words.x, top + high, wide, detail);
        self.card.part(DETAIL, line, ctx);
        let name = Rect::new(words.x, words.y, wide, font::line_height(a.copy));
        self.card.part(NAME, name, ctx);
        let area = if size == GlanceSize::Large && self.shown().is_some() {
            let line = font::line_height(a.meta);
            // Above the line there is room for the label of the place somebody looks at.
            let (above, below) = (t.spacing.s5 + t.spacing.s0_5, line + t.spacing.s1);
            let high = above + chart.height + below;
            Rect::new(chart.x, chart.y - above, chart.width, high)
        } else {
            Rect::ZERO
        };
        self.scrub.place(area, self.points.len());
        let name = display_text(&self.name).into_owned();
        let mut node = LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(self.card.state().ink(t), t.palette.surface, true);
        if !self.scrub.area.is_empty() {
            let what = (self.words.history.as_str(), self.points.len());
            let picture = self.scrub.node(self.id, what, |i| self.point_text(i), t);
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
        self.paint_chart(c, self.card.drawn(CHART), t);
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let ink = self.card.state().ink(t);
        let number = self.shown().map_or("\u{2013}".into(), &self.format);
        reading::figure(c, self.card.drawn(NUMBER), &number, &self.unit, ink, t);
        let mut row = self.card.drawn(DETAIL);
        let size = if self.card.size() == GlanceSize::Small {
            a.meta
        } else {
            a.copy
        };
        let word = self.shown().and_then(|v| self.place_word(v));
        // The name of the reading is always there: alone in Small, above the number in Medium and
        // in front of the place in Large.
        let words = match (self.card.size(), word) {
            (GlanceSize::Medium, Some(word)) => word.to_owned(),
            (GlanceSize::Large, Some(word)) => format!("{} \u{b7} {word}", self.name),
            _ => self.name.clone(),
        };
        if self.card.size() == GlanceSize::Medium && word.is_some() {
            let shown = p.surface.mix(p.muted, self.card.arrival());
            let name = self.card.drawn(NAME);
            text(
                c,
                t,
                name,
                &self.name,
                (size, FontWeight::Regular),
                shown,
                0.,
            );
        }
        match self.place().filter(|p| *p != VitalPlace::Within) {
            // An arrow says it too, not the words alone.
            Some(place) if self.card.state().is_live() => {
                let icon = if place == VitalPlace::Above {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                };
                let sign = Rect::new(row.x, row.center().y - size * 0.5, size, size);
                draw_icon(c, sign, icon, t.input_border_width(), p.text);
                row.x += size + s.s1;
                row.width -= size + s.s1;
                text(c, t, row, &words, (size, FontWeight::Medium), p.text, 0.);
            }
            _ => self.card.paint_detail(c, row, &words, size, p.muted, t),
        }
        if self.card.size() == GlanceSize::Large {
            self.paint_story(c, ctx);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let r = self.chart(ctx.theme);
        let count = self.points.len();
        let places: Vec<f32> = (0..count).map(|i| self.x(r, i)).collect();
        let hit = |x: f32| {
            let far = |i: &usize| (places[*i] - x).abs();
            (0..count).min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        let mut response = self.scrub.event(e, ctx.is_focused(self.id), count, hit);
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            response.request_tick |= self.card.is_moving();
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let count = self.points.len();
        self.scrub.action((self.id, target), action, count)
    }
}
