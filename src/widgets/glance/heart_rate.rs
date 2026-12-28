//! The heart rate: a heart that beats, the line its beats draw, and the range of the day.
use super::pulse::{self, Beats, Trace};
use super::{GlanceCard, GlanceSize, GlanceState, line_label, reading};
use crate::theme_presets::data_color;
use crate::{
    AccessAction, AccessActionKind, AccessValue, font, prelude::*, untrusted::display_text,
    widget::keyboard_action,
};

const HEART: usize = 0;
const NUMBER: usize = 1;
const DETAIL: usize = 2;
const TRACE: usize = 3;
const TODAY: usize = 4;
/// How long a beat goes on in the rings around the heart, in milliseconds.
const RING: f32 = 900.;
/// The halo around the heart and the end of the rings, in widths of the heart.
const HALO: f32 = 0.84;
const REACH: f32 = 1.16;

/// A zone of effort from a rate upwards, and the time spent in it today. Names and limits are the
/// app's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeartZone {
    /// "Rest", "Easy", "Hard".
    pub name: String,
    /// The lowest rate that belongs to it, in beats per minute.
    pub from: u16,
    /// Minutes spent in it today.
    pub minutes: u32,
}
impl HeartZone {
    /// A zone that begins at `from` beats per minute.
    #[must_use]
    pub fn new(name: impl Into<String>, from: u16, minutes: u32) -> Self {
        Self {
            name: name.into(),
            from,
            minutes,
        }
    }
}

/// The words of a [`HeartRate`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeartWords {
    /// Spoken name of the card.
    pub name: String,
    /// Short unit beside the number.
    pub unit: String,
    /// The unit in full, for screen readers.
    pub spoken_unit: String,
    /// In front of the resting rate.
    pub resting: String,
    /// In front of the lowest and highest rate of the day.
    pub today: String,
    /// In front of the highest rate.
    pub highest: String,
    /// Spoken name of the range by hour.
    pub by_hour: String,
    /// Said about an hour without readings.
    pub no_reading: String,
    /// After a number of hours.
    pub hours: String,
    /// After a number of minutes.
    pub minutes: String,
}
impl Default for HeartWords {
    fn default() -> Self {
        Self {
            name: "Heart rate".into(),
            unit: "BPM".into(),
            spoken_unit: "beats per minute".into(),
            resting: "Resting".into(),
            today: "Today".into(),
            highest: "Highest".into(),
            by_hour: "Range by hour".into(),
            no_reading: "No reading".into(),
            hours: "h".into(),
            minutes: "m".into(),
        }
    }
}

/// A heart rate in three sizes: a beating heart and the number, the same with a live line, or with
/// the range of each hour and the time in each zone as well.
///
/// The heart and the line follow the beats the app reports with [`Self::beat`]. The mark of a beat
/// is a sign and not a measurement. Without beats the heart keeps the time of the number and there
/// is no line. Where readings are missing the line turns into dots; it never goes on flat.
///
/// ```
/// use rusty_gui::{GlanceState, HeartRate, HeartZone};
/// let mut heart = HeartRate::new(72)
///     .with_zones([HeartZone::new("Rest", 0, 540), HeartZone::new("Easy", 70, 95)])
///     .with_resting(58);
/// heart.beat(830.);
/// assert_eq!(heart.zone().map(|z| z.name.as_str()), Some("Easy"));
/// heart.set_state(GlanceState::Offline("Sensor is off".into()));
/// ```
#[derive(Debug)]
pub struct HeartRate {
    id: WidgetId,
    card: GlanceCard,
    words: HeartWords,
    bpm: Option<u16>,
    beats: Beats,
    /// Time in the current beat while only the number is known, from 0 to 1.
    phase: f32,
    /// The effort the color shows. It follows the rate softly.
    warmth: f32,
    /// Milliseconds since the heart was drawn last.
    waited: f32,
    zones: Vec<HeartZone>,
    resting: Option<u16>,
    highest: Option<(u16, u16)>,
    day: Vec<Option<(u16, u16)>>,
    now: Option<u8>,
    hour: Option<usize>,
    held: bool,
    still: bool,
    chart: Rect,
    zone_row: Rect,
    /// Lowest and highest rate of the day in words, or nothing.
    today: String,
    /// Name of each hour, in the clock style of the last layout.
    hours: Vec<String>,
}
impl HeartRate {
    /// The current rate in beats per minute, or `None` before the first reading.
    #[must_use]
    pub fn new(bpm: impl Into<Option<u16>>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: HeartWords::default(),
            bpm: bpm.into(),
            beats: Beats::default(),
            phase: 0.2,
            warmth: 0.,
            waited: 0.,
            zones: Vec::new(),
            resting: None,
            highest: None,
            day: Vec::new(),
            now: None,
            hour: None,
            held: false,
            still: true,
            chart: Rect::ZERO,
            zone_row: Rect::ZERO,
            today: String::new(),
            hours: Vec::new(),
        }
    }
    /// Always uses this layout instead of the one that fits the rectangle.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Uses this layout, or the one that fits the rectangle. The parts move to their new places.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// Zones of effort, from the lowest to the highest.
    #[must_use]
    pub fn with_zones(mut self, zones: impl IntoIterator<Item = HeartZone>) -> Self {
        self.set_zones(zones);
        self
    }
    /// Replaces the zones.
    pub fn set_zones(&mut self, zones: impl IntoIterator<Item = HeartZone>) {
        self.zones = zones.into_iter().collect();
        self.zones.sort_by_key(|z| z.from);
    }
    /// The resting rate, drawn as a line through the day.
    #[must_use]
    pub fn with_resting(mut self, bpm: impl Into<Option<u16>>) -> Self {
        self.resting = bpm.into();
        self
    }
    /// The highest rate of the day and when it was, in minutes after midnight.
    #[must_use]
    pub fn with_highest(mut self, bpm: u16, minute: u16) -> Self {
        self.highest = Some((bpm, minute % 1440));
        self
    }
    /// The lowest and highest rate of each hour from midnight, `None` for an hour without
    /// readings. `now` is the current hour; the ones after it have not happened yet.
    #[must_use]
    pub fn with_day(
        mut self,
        hours: impl IntoIterator<Item = Option<(u16, u16)>>,
        now: impl Into<Option<u8>>,
    ) -> Self {
        self.set_day(hours, now);
        self
    }
    /// Replaces the hours of the day. See [`Self::with_day`].
    pub fn set_day(
        &mut self,
        hours: impl IntoIterator<Item = Option<(u16, u16)>>,
        now: impl Into<Option<u8>>,
    ) {
        self.day = hours
            .into_iter()
            .take(24)
            .map(|h| h.map(|(a, b)| (a.min(b), a.max(b))))
            .collect();
        self.now = now.into();
    }
    /// The beats of the last seconds, each as the milliseconds since the one before.
    #[must_use]
    pub fn with_beats(mut self, intervals: impl IntoIterator<Item = f32>) -> Self {
        for interval in intervals {
            self.beats.push(interval);
        }
        self.beats.catch_up();
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: HeartWords) -> Self {
        self.words = words;
        self
    }
    /// Says whether the reading is current. The words are the app's.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.set_state(state);
        self
    }
    /// Changes how far the reading can be trusted. Nothing beats while it is not current.
    pub fn set_state(&mut self, state: GlanceState) {
        if !state.is_live() {
            self.beats.clear();
        }
        self.card.set_state(state);
    }
    /// Whether the reading is current.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.card.state().is_live()
    }
    /// A new rate in beats per minute.
    pub fn set_bpm(&mut self, bpm: impl Into<Option<u16>>) {
        self.bpm = bpm.into();
    }
    /// The rate in beats per minute.
    #[must_use]
    pub fn bpm(&self) -> Option<u16> {
        self.bpm
    }
    /// Reports a beat that came `interval_ms` after the one before. Sensors send them late and
    /// several at once; the picture keeps an even pace about a second behind.
    pub fn beat(&mut self, interval_ms: f32) {
        self.beats.push(interval_ms);
        if self.still {
            self.beats.catch_up();
        }
    }
    /// The zone of the current rate.
    #[must_use]
    pub fn zone(&self) -> Option<&HeartZone> {
        let bpm = self.shown()?;
        self.zones.iter().rev().find(|z| z.from <= bpm)
    }
    /// The hour a person looks at in the range of the day.
    #[must_use]
    pub fn selected_hour(&self) -> Option<u8> {
        self.hour.map(|h| h as u8)
    }

    fn shown(&self) -> Option<u16> {
        self.bpm.filter(|_| self.card.state().has_value())
    }
    /// The effort of the current rate.
    fn goal(&self) -> f32 {
        self.shown().map_or(0., |b| self.effort(f32::from(b)))
    }
    fn is_beating(&self) -> bool {
        self.card.state().is_live() && self.shown().is_some_and(|b| b > 0)
    }
    /// Milliseconds since the last beat.
    fn since_beat(&self) -> Option<f32> {
        if !self.is_beating() || self.still {
            return None;
        }
        if self.beats.is_empty() {
            return Some(self.phase * 60_000. / f32::from(self.bpm?.max(1)));
        }
        self.beats.since_beat()
    }
    fn duration(&self, minutes: u32) -> String {
        let (h, m) = (minutes / 60, minutes % 60);
        let w = &self.words;
        match (h, m) {
            (0, _) => format!("{m}{}", w.minutes),
            (_, 0) => format!("{h}{}", w.hours),
            _ => format!("{h}{} {m}{}", w.hours, w.minutes),
        }
    }
    /// How hard the heart works at a rate, from 0 to 1 in even steps from zone to zone.
    fn effort(&self, bpm: f32) -> f32 {
        let (low, high) = self.range();
        let steps = self.zones.len().saturating_sub(1);
        if steps == 0 {
            return ((bpm - low) / (high - low)).clamp(0., 1.);
        }
        let from = |i: usize| f32::from(self.zones[i].from).max(low);
        let zone = (1..=steps).rev().find(|i| from(*i) <= bpm).unwrap_or(0);
        let to = if zone < steps { from(zone + 1) } else { high };
        let inside = ((bpm - from(zone)) / (to - from(zone)).max(1.)).clamp(0., 1.);
        ((zone as f32 + inside) / steps as f32).min(1.)
    }
    /// The color of a rate in the picture of the day: paler the lower it is.
    fn tone(&self, bpm: f32, t: &Theme) -> Color {
        let effort = self.effort(bpm);
        let pale = if t.mode == ThemeMode::Dark {
            0.36
        } else {
            0.28
        };
        let part = pale + (1. - pale) * effort;
        t.palette.surface.mix(ink(effort, t), part)
    }
    /// The color of the heart and its line now.
    fn ink(&self, t: &Theme) -> Color {
        ink(self.warmth, t)
    }
    /// Lowest and highest rate of the hours that have been.
    fn extremes(&self) -> Option<(u16, u16)> {
        let hours = self.day.iter().take(self.last_hour()).flatten();
        let low = hours.clone().map(|h| h.0).min()?;
        let high = hours.map(|h| h.1).chain(self.highest.map(|h| h.0)).max()?;
        Some((low, high))
    }
    /// What the picture of the day has to show, the resting rate included.
    fn range(&self) -> (f32, f32) {
        let (low, high) = self.extremes().unwrap_or((50, 120));
        let low = self.resting.map_or(low, |r| r.min(low));
        (f32::from(low), f32::from(high.max(low + 10)))
    }
    /// How far what only Large has is there. It waits until the line has made room for it.
    fn late(&self) -> f32 {
        ((self.card.arrival() - 0.6) / 0.4).clamp(0., 1.)
    }
    fn has_chart(&self) -> bool {
        !self.chart.is_empty() && self.extremes().is_some()
    }
    /// The bars alone: without the labels above, below and to the right.
    fn plot(&self, t: &Theme) -> Rect {
        let line = font::line_height(t.type_scale.meta);
        Rect::new(
            self.chart.x,
            self.chart.y + line + t.spacing.s1,
            self.chart.width - self.gutter(t),
            self.chart.height - line * 2. - t.spacing.s1 - t.spacing.s1_5,
        )
    }
    /// Room beside the bars for the resting rate and its word.
    fn gutter(&self, t: &Theme) -> f32 {
        let Some(rate) = self.resting else {
            return 0.;
        };
        let wide =
            |text: &str| font::measure_text(text, t.type_scale.meta, FontWeight::Medium).width;
        let most = self.chart.width * 0.3;
        wide(&self.words.resting)
            .max(wide(&rate.to_string()))
            .min(most)
            + t.spacing.s2
    }
    fn hour_at(&self, x: f32, t: &Theme) -> Option<usize> {
        let plot = self.plot(t);
        let hour = ((x - plot.x) / plot.width * 24.).floor().clamp(0., 23.) as usize;
        (hour < self.last_hour()).then_some(hour)
    }
    /// The end of what has happened.
    fn last_hour(&self) -> usize {
        self.now.map_or(24, |n| usize::from(n) + 1).min(24)
    }
    fn hour_text(&self, hour: usize) -> String {
        let name = self.hours.get(hour).map_or("", String::as_str);
        match self.day.get(hour).copied().flatten() {
            Some((low, high)) if low == high => format!("{name}  {low}"),
            Some((low, high)) => format!("{name}  {low}\u{2013}{high}"),
            None => format!("{name}  {}", self.words.no_reading),
        }
    }
    fn description(&self) -> String {
        let w = &self.words;
        let mut text = match self.shown() {
            Some(bpm) => format!("{bpm} {}", w.spoken_unit),
            None => w.no_reading.clone(),
        };
        let mut add = |part: String| {
            text.push_str(", ");
            text.push_str(&part);
        };
        if let Some(words) = self.card.state().words() {
            add(words.to_owned());
        }
        if let Some(zone) = self.zone() {
            add(zone.name.clone());
        }
        if self.card.size() == GlanceSize::Medium && !self.today.is_empty() {
            add(self.today.clone());
        }
        if self.card.size() == GlanceSize::Large {
            if let Some(bpm) = self.resting {
                add(format!("{} {bpm}", w.resting));
            }
            if let Some((bpm, at)) = self.highest {
                let at = crate::locale::current().minutes(at);
                add(format!("{} {bpm}, {at}", w.highest));
            }
            for zone in &self.zones {
                add(format!("{} {}", zone.name, self.duration(zone.minutes)));
            }
        }
        display_text(&text).into_owned()
    }

    fn paint_heart(&self, c: &mut Canvas<'_>, t: &Theme) {
        let place = self.card.drawn(HEART);
        let (center, wide) = (place.center(), place.width);
        let paper = t.palette.surface;
        let mut red = self.card.state().tint(self.ink(t), t);
        if !self.card.state().is_live() {
            red = red.mix(paper, 0.3);
        }
        let beat = self.since_beat();
        if self.shown().is_none() {
            // An outline alone: there is nothing to show yet.
            let line = t.input_border_width();
            reading::outline(
                c,
                &pulse::heart(center, wide),
                line,
                t.palette.border_strong,
            );
            return;
        }
        let soft = if t.mode == ThemeMode::Dark { 0.2 } else { 0.13 };
        if self.card.state().is_live() {
            // The halo stands still. A ring leaves the heart with each beat and fades away.
            c.fill_circle(center, wide * HALO, red.with_alpha(soft));
            if let Some(ms) = beat.filter(|ms| *ms < RING) {
                let part = Motion::ease_enter(ms / RING);
                let fade = soft * (1. - part);
                let wide = wide * (HALO + (REACH - HALO) * part);
                c.fill_circle(center, wide, red.with_alpha(fade));
            }
        }
        let wide = wide * (1. + 0.09 * beat.map_or(0., pulse::swell));
        let shape = pulse::heart(center, wide);
        reading::outline(c, &shape, t.spacing.s1, paper);
        c.fill_polygon(&shape, red);
    }

    fn paint_number(&self, c: &mut Canvas<'_>, t: &Theme) {
        let place = self.card.drawn(NUMBER);
        let text = self.shown().map_or("\u{2013}".into(), |b| b.to_string());
        let ink = self.card.state().ink(t);
        reading::figure(c, place, &text, &self.words.unit, ink, t);
    }

    /// The lowest and highest rate of the day beside the heart, where there is no chart.
    fn paint_today(&self, c: &mut Canvas<'_>, t: &Theme) {
        if self.card.size() != GlanceSize::Medium || self.today.is_empty() {
            return;
        }
        let (p, size) = (&t.palette, t.type_scale.meta);
        let ink = p.surface.mix(p.muted, self.card.arrival());
        let r = self.card.drawn(TODAY);
        line_label(c, r, &self.today, size, FontWeight::Regular, ink, false);
    }

    fn paint_trace(&self, c: &mut Canvas<'_>, t: &Theme) {
        let shown = if self.card.size() == GlanceSize::Small {
            1. - self.card.arrival()
        } else {
            1.
        };
        let r = self.card.drawn(TRACE);
        if self.beats.is_empty() || !self.is_beating() || shown <= 0. || r.is_empty() {
            return;
        }
        let (s, red, paper) = (t.spacing, self.ink(t), t.palette.surface);
        self.card.paint_picture(c, r, None, t, |c, r| {
            let wash = if t.mode == ThemeMode::Dark {
                0.13
            } else {
                0.075
            };
            reading::wash(c, r, 0.72, paper, paper.mix(red, wash * shown));
            let line = Rect::new(r.x, r.y, r.width - s.s6, r.height);
            let trace = Trace {
                ink: paper.mix(red, shown),
                paper,
                gap: t.palette.muted,
                width: s.s0_5 + t.border_width() * 0.5,
                span: 3000.,
                solid: 0.8,
            };
            let head = trace.paint(c, line, &self.beats);
            if !self.beats.is_silent() {
                c.fill_circle(head, s.s3, red.with_alpha(0.16 * shown));
                c.fill_circle(head, s.s1_5, paper);
                c.fill_circle(head, s.s1, trace.ink);
            }
        });
    }

    fn paint_day(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let arrival = self.late();
        let plot = self.plot(t);
        let line = font::line_height(size);
        let (low, high) = self.range();
        let floor = s.s2;
        let y =
            |bpm: f32| plot.bottom() - floor - (bpm - low) / (high - low) * (plot.height - floor);
        let step = plot.width / 24.;
        let wide = (step * 0.56).min(s.s2);
        let x = |hour: usize| plot.x + step * (hour as f32 + 0.5);
        let show = |ink: Color| p.surface.mix(ink, arrival);
        if let Some(hour) = self.hour {
            let band = Rect::new(x(hour) - step * 0.5, plot.y, step, plot.height).inflate(s.s0_5);
            c.fill_rounded_rect(band, CornerRadii::all(t.radii.sm), p.surface_sunken);
        }
        // The resting rate as dashes behind the bars, with its number at the end.
        if let Some(rest) = self.resting {
            let at = y(f32::from(rest));
            let mut from = plot.x;
            while from < plot.right() {
                let to = (from + s.s1).min(plot.right());
                let (a, b) = (Point::new(from, at), Point::new(to, at));
                c.draw_line(a, b, t.border_width(), show(p.border_strong));
                from += s.s2;
            }
            let left = plot.right() + s.s2;
            let row = |y: f32| Rect::new(left, y, self.chart.right() - left, line);
            let (word, number) = (row(at - line), row(at));
            let (medium, bold) = (FontWeight::Regular, FontWeight::Medium);
            line_label(
                c,
                word,
                &self.words.resting,
                size,
                medium,
                show(p.muted),
                false,
            );
            line_label(
                c,
                number,
                &rest.to_string(),
                size,
                bold,
                show(p.text),
                false,
            );
        }
        for hour in 0..24 {
            let reading = self.day.get(hour).copied().flatten();
            if hour >= self.last_hour() {
                break;
            }
            // An hour without readings stays empty, and says so when somebody looks at it.
            let Some((from, to)) = reading else {
                continue;
            };
            let quiet = self.hour.is_some_and(|h| h != hour);
            let tone = |part: f32| {
                let bpm = f32::from(from) + f32::from(to - from) * part;
                let ink = self.card.state().tint(self.tone(bpm, t), t);
                show(if quiet { ink.mix(p.surface, 0.45) } else { ink })
            };
            let (top, bottom) = (y(f32::from(to)), y(f32::from(from)));
            let middle = (top + bottom) * 0.5;
            let half = ((bottom - top) * 0.5).max(wide * 0.5);
            let bar = Rect::new(x(hour) - wide * 0.5, middle - half, wide, half * 2.);
            reading::shaded_bar(c, bar, tone);
        }
        if let Some(hour) = self.hour {
            reading::bubble(c, plot, self.chart.y, x(hour), &self.hour_text(hour), t);
        } else if let Some((bpm, at)) = self.highest {
            let text = bpm.to_string();
            let size_of = font::measure_text(&text, size, FontWeight::SemiBold);
            let left = (x(usize::from(at / 60)) - size_of.width * 0.5)
                .clamp(plot.x, plot.right() - size_of.width);
            let at = Point::new(left, y(f32::from(bpm)) - s.s0_5 - line);
            c.draw_text(&text, at, size, FontWeight::SemiBold, show(p.text));
        }
        for hour in [0, 6, 12, 18] {
            let name = self.hours.get(hour).map_or("", String::as_str);
            let at = Point::new(plot.x + step * hour as f32, plot.bottom() + s.s1_5);
            c.draw_text(name, at, size, FontWeight::Regular, show(p.muted));
        }
        if ctx.is_focus_visible(self.id) {
            let (corners, wide) = (CornerRadii::all(t.radii.sm), t.focus_width);
            let r = self.chart;
            let r = Rect::new(r.x - s.s0_5, r.y, r.width + s.s1, r.height);
            c.draw_focus_ring(r, corners, wide, t.focus_offset, p.focus);
        }
    }

    fn paint_zones(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let r = self.zone_row;
        let total: u32 = self.zones.iter().map(|z| z.minutes).sum();
        if r.is_empty() || total == 0 || self.late() <= 0. {
            return;
        }
        let arrival = self.late();
        let show = |ink: Color| p.surface.mix(ink, arrival);
        let current = self.zone().map(|z| z.from);
        let count = self.zones.len() as f32;
        let gap = s.s0_5;
        let bar = s.s2;
        // Every zone keeps a piece one can see, however short it was.
        let least = bar;
        let room = r.width - gap * (count - 1.) - least * count;
        let column = r.width / count;
        let line = font::line_height(size);
        let mut x = r.x;
        for (i, zone) in self.zones.iter().enumerate() {
            let tone = self.tone(f32::from(zone.from), t);
            let tone = show(self.card.state().tint(tone, t));
            let wide = least + room * zone.minutes as f32 / total as f32;
            let (first, last) = (i == 0, i + 1 == self.zones.len());
            let end = |outer: bool| if outer { bar * 0.5 } else { gap * 0.5 };
            let corners = CornerRadii {
                top_left: end(first),
                bottom_left: end(first),
                top_right: end(last),
                bottom_right: end(last),
            };
            c.fill_rounded_rect(Rect::new(x, r.y, wide, bar), corners, tone);
            x += wide + gap;
            let here = current == Some(zone.from);
            let left = r.x + column * i as f32;
            let top = r.y + bar + s.s2;
            let dot = s.s1_5;
            let at = Point::new(left + dot * 0.5, top + line * 0.5);
            c.fill_circle(at, dot * 0.5, tone);
            let name = Rect::new(left + dot + s.s1, top, column - dot - s.s1_5, line);
            let (weight, ink) = if here {
                (FontWeight::SemiBold, p.text)
            } else {
                (FontWeight::Regular, p.muted)
            };
            line_label(c, name, &zone.name, size, weight, show(ink), false);
            let spent = Rect::new(name.x, top + line, name.width, line);
            let hours = zone.minutes / 60;
            let mut texts = vec![self.duration(zone.minutes)];
            if hours > 0 {
                texts.push(self.duration(hours * 60));
            }
            let text = super::that_fits(texts, spent.width, size, FontWeight::Medium);
            line_label(
                c,
                spent,
                &text,
                size,
                FontWeight::Medium,
                show(p.text),
                false,
            );
        }
    }
    fn select(&mut self, hour: Option<usize>) -> bool {
        let changed = self.hour != hour;
        self.hour = hour;
        changed
    }
}

/// The color of a heart at an effort from 0 to 1: rose at rest, red, and glowing at the top. It is
/// not the color of danger. A heart that works hard is no warning.
fn ink(effort: f32, t: &Theme) -> Color {
    let [rose, red] = [4, 7].map(|i| glance_color(t, i));
    // The deeper orange of the pictures would be brown on white.
    let ember = data_color(t, 1);
    let warm = rose.mix(red, (0.62 + effort).min(1.));
    warm.mix(ember, ((effort - 0.55) * 1.5).clamp(0., 0.7))
}

impl Widget for HeartRate {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || (!self.still && self.is_beating())
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let fresh = self.card.bounds().is_empty();
        self.still = t.motion.reduced;
        if fresh || self.still || !self.is_beating() {
            self.warmth = self.goal();
        }
        let size = self.card.begin(r, ctx);
        let words = self.card.content(t);
        let margin = GlanceCard::margin(t);
        let small = size == GlanceSize::Small;
        // The upper part is the same in Medium and Large.
        let top = if size == GlanceSize::Large {
            GlanceSize::Medium.ideal_size().height - s.s3
        } else {
            r.height
        };
        let pad = words.y - r.y;
        let base = r.y + top - pad;
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let high = reading::height(size, t);
        let left = if small {
            words.width
        } else {
            words.width * 0.46
        };
        let number = Rect::new(words.x, base - detail - high, left, high);
        let heart = if small {
            // The widest ring ends just inside the card.
            let room = number.y - r.y;
            let wide = (room * 0.5 - s.s0_5) / REACH;
            let center = Point::new(r.center().x, r.y + room * 0.5 + s.s0_5);
            Rect::new(center.x - wide * 0.5, center.y - wide * 0.5, wide, wide)
        } else {
            let wide = s.s6;
            Rect::new(words.x + s.s1, words.y + s.s1, wide, wide)
        };
        self.card.part(HEART, heart, ctx);
        self.card.part(NUMBER, number, ctx);
        let line = Rect::new(words.x, base - detail, words.width * 0.6, detail);
        self.card.part(DETAIL, line, ctx);
        let from = r.x + (r.width * 0.34).round();
        let trace = Rect::new(
            from,
            r.y + margin,
            r.right() - margin - from,
            top - margin * 2.,
        );
        if !small {
            self.card.part(TRACE, trace, ctx);
            let left = heart.right() + s.s4;
            let line = font::line_height(a.meta);
            let y = heart.center().y - line * 0.5;
            let today = Rect::new(left, y, words.x + words.width * 0.5 - left, line);
            self.card.part(TODAY, today, ctx);
        }
        self.today = match self.extremes() {
            Some((low, high)) if self.card.state().has_value() => {
                format!("{} {low}\u{2013}{high}", self.words.today)
            }
            _ => String::new(),
        };
        (self.chart, self.zone_row) = (Rect::ZERO, Rect::ZERO);
        if size == GlanceSize::Large {
            let zones = if self.zones.iter().any(|z| z.minutes > 0) {
                s.s4 + font::line_height(a.meta) * 2.
            } else {
                0.
            };
            self.zone_row = Rect::new(words.x, words.bottom() - zones, words.width, zones);
            let from = r.y + top + s.s1;
            let to = self.zone_row.y - if zones > 0. { s.s3 } else { 0. };
            self.chart = Rect::new(words.x, from, words.width, (to - from).max(0.));
            let formats = crate::locale::current();
            self.hours = (0..24).map(|h| formats.hour(h)).collect();
        }
        if !self.has_chart() {
            self.hour = None;
        }
        let name = display_text(&self.words.name).into_owned();
        let mut node = LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(self.card.state().ink(t), t.palette.surface, true);
        if self.has_chart() {
            let hour = self.hour.unwrap_or(self.last_hour() - 1);
            let label = &self.words.by_hour;
            node = node.with_children(vec![
                LayoutNode::new(self.id.derived(0), label, WidgetRole::Control, self.chart)
                    .with_contrast(t.palette.muted, t.palette.surface, false)
                    .with_semantics(
                        Semantics::new(AccessRole::Slider)
                            .named(label)
                            .with_actions(&[
                                AccessActionKind::Increment,
                                AccessActionKind::Decrement,
                            ])
                            .with_value(AccessValue::Number {
                                now: hour as f64,
                                min: 0.,
                                max: (self.last_hour() - 1) as f64,
                                step: 1.,
                                text: Some(display_text(&self.hour_text(hour)).into_owned()),
                            }),
                    ),
            ]);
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
        self.paint_trace(c, t);
        self.paint_heart(c, t);
        self.paint_number(c, t);
        self.paint_today(c, t);
        let small = self.card.size() == GlanceSize::Small;
        let size = if small {
            t.type_scale.meta
        } else {
            t.type_scale.copy
        };
        let detail = self.zone().map_or("", |z| z.name.as_str());
        let place = self.card.drawn(DETAIL);
        self.card
            .paint_detail(c, place, detail, size, t.palette.muted, t);
        if self.has_chart() && self.late() > 0. {
            self.paint_day(c, ctx);
        }
        self.paint_zones(c, t);
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let t = ctx.theme;
        let focused = ctx.is_focused(self.id);
        match e {
            Event::Tick { dt_ms } => {
                let mut moved = self.card.advance(*dt_ms, &t.motion);
                self.waited += dt_ms.max(0.);
                // Thirty pictures a second are a smooth heart, and half the work for a phone.
                if self.waited >= 32. && self.is_beating() && !t.motion.reduced {
                    let gone = std::mem::take(&mut self.waited);
                    self.beats.advance(gone);
                    let left = (-gone / 500.).exp();
                    self.warmth = self.goal() + (self.warmth - self.goal()) * left;
                    if let Some(bpm) = self.bpm {
                        let step = gone * f32::from(bpm) / 60_000.;
                        self.phase = (self.phase + step).fract();
                    }
                    moved = true;
                }
                EventResponse {
                    needs_repaint: moved,
                    request_tick: self.wants_tick(),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerMove(pos) if self.has_chart() => {
                let inside = self.chart.contains_half_open(*pos);
                if !inside && !self.held && focused {
                    return EventResponse::IGNORED;
                }
                let hour = if inside || self.held {
                    self.hour_at(pos.x, t)
                } else {
                    None
                };
                EventResponse {
                    needs_repaint: self.select(hour),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.has_chart() || !self.chart.contains_half_open(*pos) {
                    let changed = self.select(None);
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused || changed,
                        ..EventResponse::IGNORED
                    };
                }
                self.held = true;
                let hour = self.hour_at(pos.x, t);
                self.select(hour);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { .. } if self.held => {
                self.held = false;
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key, .. } if focused && self.has_chart() => {
                let last = self.last_hour() - 1;
                let hour = self.hour;
                let next = match key {
                    Key::ArrowLeft | Key::ArrowDown => {
                        Some(hour.map_or(last, |h| h.saturating_sub(1)))
                    }
                    Key::ArrowRight | Key::ArrowUp => {
                        Some(hour.map_or(last, |h| (h + 1).min(last)))
                    }
                    Key::Home => Some(0),
                    Key::End => Some(last),
                    Key::Escape if hour.is_some() => None,
                    _ => return EventResponse::IGNORED,
                };
                self.select(next);
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                self.held = false;
                EventResponse {
                    needs_repaint: self.select(None),
                    ..EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !self.has_chart() || (target != self.id && target != self.id.derived(0)) {
            return EventResponse::IGNORED;
        }
        if let AccessAction::SetValueNumber(hour) = action {
            let hour = hour.clamp(0., (self.last_hour() - 1) as f64) as usize;
            self.select(Some(hour));
            return EventResponse::HANDLED_REPAINT;
        }
        let id = self.id;
        keyboard_action(self, id, action, ctx)
    }
}
