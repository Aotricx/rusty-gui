//! The next bus, train or boat, and when one has to leave for it.
use super::{line::*, *};
use crate::{AccessAction, LivePoliteness};

const DIAL: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const MORE: usize = 3;
const STOPS: usize = 4;
const ROWS: usize = 5;
const GOING: &str = "going";
/// The list of the large size shows this many, and one more where no stops need the room.
const LISTED: usize = 3;
/// The dial goes once around in this many minutes, or in twice as many.
const ROUND: f32 = 30.;

/// A departure from the stop, with what is known about it.
#[derive(Clone, Debug, PartialEq)]
pub struct LineDeparture {
    line: String,
    to: String,
    planned: u16,
    delay: i16,
    from: String,
    moved: bool,
    cancelled: bool,
    last: bool,
    stops: Vec<String>,
    away: Option<f32>,
}
impl LineDeparture {
    /// The name of the line, where it goes, and when it leaves by the timetable, in minutes after
    /// midnight. Go on counting after the next midnight: ten past twelve is 1450.
    #[must_use]
    pub fn new(line: impl Into<String>, to: impl Into<String>, planned: u16) -> Self {
        Self {
            line: line.into(),
            to: to.into(),
            planned,
            delay: 0,
            from: String::new(),
            moved: false,
            cancelled: false,
            last: false,
            stops: Vec::new(),
            away: None,
        }
    }
    /// How many minutes it is late, or early below zero.
    #[must_use]
    pub fn with_delay(mut self, minutes: i16) -> Self {
        self.delay = minutes;
        self
    }
    /// Where it leaves, such as "Stand B" or "Platform 4".
    #[must_use]
    pub fn with_platform(mut self, name: impl Into<String>) -> Self {
        self.from = name.into();
        self
    }
    /// Tells that the platform is not the usual or the announced one, so that nobody waits at the
    /// wrong place. [`with_platform`](Self::with_platform) names the new one.
    #[must_use]
    pub fn with_platform_change(mut self, changed: bool) -> Self {
        self.moved = changed;
        self
    }
    /// Marks a departure that does not take place.
    #[must_use]
    pub fn with_cancelled(mut self, cancelled: bool) -> Self {
        self.cancelled = cancelled;
        self
    }
    /// Marks the last one of the day.
    #[must_use]
    pub fn with_last(mut self, last: bool) -> Self {
        self.last = last;
        self
    }
    /// The names of the stops before yours in the order they are reached, then the name of yours,
    /// and how many stops the vehicle is away from yours: 1.5 is half way between the last two
    /// before it. Without a position no vehicle is drawn.
    #[must_use]
    pub fn with_stops<S: Into<String>>(
        mut self,
        stops: impl IntoIterator<Item = S>,
        away: Option<f32>,
    ) -> Self {
        self.stops = stops.into_iter().map(Into::into).collect();
        self.away = away.filter(|v| v.is_finite()).map(|v| v.max(0.));
        self
    }
    /// The name of the line.
    #[must_use]
    pub fn line(&self) -> &str {
        &self.line
    }
    /// When it leaves with its delay, in minutes after midnight.
    #[must_use]
    pub fn expected(&self) -> i32 {
        i32::from(self.planned) + i32::from(self.delay)
    }
    fn is_same(&self, other: &Self) -> bool {
        self.planned == other.planned && self.line == other.line && self.to == other.to
    }
}

/// The words of a [`DepartureCard`], in English until the app sets others. `{time}` stands for a
/// time, `{n}` for a number of minutes and `{place}` for a platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepartureWords {
    /// Spoken name of the card.
    pub name: String,
    /// After a number of minutes.
    pub minutes: String,
    /// After hours and minutes, such as 1:05.
    pub hours: String,
    /// When to leave at the latest.
    pub leave_by: String,
    /// When less than a minute is left.
    pub go_now: String,
    /// In place of the number then.
    pub now: String,
    /// When the vehicle leaves.
    pub departs: String,
    /// A delay.
    pub late: String,
    /// Another platform than usual.
    pub moved: String,
    /// Before the timetable.
    pub early: String,
    /// Why the card shows a later one.
    pub was_cancelled: String,
    /// Why the card shows a later one.
    pub missed: String,
    /// In the list.
    pub cancelled: String,
    /// In the list.
    pub too_late: String,
    /// The last one of the day.
    pub last: String,
    /// When nothing is left.
    pub none: String,
    /// The way on foot.
    pub walk: String,
    /// Name of the button that keeps a departure.
    pub on_my_way: String,
}
impl Default for DepartureWords {
    fn default() -> Self {
        Self {
            name: "Next departure".into(),
            minutes: "min".into(),
            hours: "h".into(),
            leave_by: "Leave by {time}".into(),
            go_now: "Go now".into(),
            now: "Now".into(),
            departs: "Departs {time}".into(),
            late: "{n} min late".into(),
            moved: "Now from {place}".into(),
            early: "{n} min early".into(),
            was_cancelled: "{time} is cancelled".into(),
            missed: "Too late for {time}".into(),
            cancelled: "Cancelled".into(),
            too_late: "Too late".into(),
            last: "Last one today".into(),
            none: "Nothing more today".into(),
            walk: "{n} min on foot".into(),
            on_my_way: "I am on my way".into(),
        }
    }
}

/// When to leave for the next bus, train or boat.
///
/// The dial begins at now. The arc is the time that is left, the dots are the way on foot, and the
/// vehicle waits at their end. A departure that is cancelled, or too close to reach on foot, makes
/// room for the next one, and the card says why.
///
/// The card has no clock of its own: your app calls [`set_now`](Self::set_now).
pub struct DepartureCard {
    card: GlanceCard,
    strip: ActionStrip,
    words: DepartureWords,
    now: f32,
    walk: f32,
    departures: Vec<LineDeparture>,
    /// The departure somebody is on the way to.
    going: Option<LineDeparture>,
    changed: bool,
    /// Minutes until one leaves, minutes until it departs, minutes around the dial.
    leave: Glide,
    depart: Glide,
    round: Glide,
    away: Glide,
    button: Rect,
    /// Whether it was on the screen, so that a change has something to move from.
    seen: bool,
    live: WidgetId,
}
impl DepartureCard {
    /// Departures from a stop that is `walk` minutes away on foot. `now` is the time in minutes
    /// after midnight, with seconds as a fraction.
    pub fn new(now: f32, walk: f32, departures: impl IntoIterator<Item = LineDeparture>) -> Self {
        let mut card = Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            words: DepartureWords::default(),
            now: finite(now),
            walk: finite(walk).max(0.),
            departures: Vec::new(),
            going: None,
            changed: false,
            leave: Glide::default(),
            depart: Glide::default(),
            round: Glide::at(ROUND),
            away: Glide::default(),
            button: Rect::ZERO,
            seen: false,
            live: WidgetId::next(),
        };
        card.departures = sorted(departures);
        card.follow();
        card
    }
    glance_accessors!();
    /// Sets the words of your language.
    #[must_use]
    pub fn with_words(mut self, words: DepartureWords) -> Self {
        self.words = words;
        self
    }
    /// Tells the time, in minutes after midnight with seconds as a fraction. Go on counting after
    /// midnight, as the departures do. Once in a few seconds is enough.
    pub fn set_now(&mut self, minutes: f32) {
        self.now = finite(minutes);
        self.follow();
    }
    /// Changes the minutes to the stop on foot, for example while one walks there.
    pub fn set_walk(&mut self, minutes: f32) {
        self.walk = finite(minutes).max(0.);
        self.follow();
    }
    /// Replaces the departures, for example with a new delay.
    pub fn set_departures(&mut self, departures: impl IntoIterator<Item = LineDeparture>) {
        self.departures = sorted(departures);
        self.follow();
    }
    /// The departure the card is about: the first one that takes place and can be reached on foot,
    /// or the one somebody is on the way to.
    #[must_use]
    pub fn chosen(&self) -> Option<&LineDeparture> {
        self.pick().map(|i| &self.departures[i])
    }
    /// The whole minutes until one has to leave.
    #[must_use]
    pub fn leave_in(&self) -> Option<u32> {
        let left = self.chosen()?.expected() as f32 - self.walk - self.now;
        Some(left.max(0.) as u32)
    }
    /// Whether somebody is on the way to the departure.
    #[must_use]
    pub fn is_on_my_way(&self) -> bool {
        self.going.is_some()
    }
    /// Keeps the departure the card shows, although the way on foot no longer fits, or lets it go.
    /// It lets go by itself when that one leaves or is cancelled.
    pub fn set_on_my_way(&mut self, going: bool) {
        self.going = if going { self.chosen().cloned() } else { None };
        self.follow();
    }
    /// Whether the person pressed the button since the last call.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn pick(&self) -> Option<usize> {
        if let Some(going) = &self.going {
            let same = |d: &LineDeparture| d.is_same(going);
            return self.departures.iter().position(same);
        }
        let fits = |d: &LineDeparture| !d.cancelled && d.expected() as f32 - self.walk >= self.now;
        self.departures.iter().position(fits)
    }
    /// The last one before the chosen one that did not leave yet, and cannot be taken.
    fn skipped(&self) -> Option<&LineDeparture> {
        let end = self.pick().unwrap_or(self.departures.len());
        let before = self.departures[..end].iter().rev();
        before.into_iter().find(|d| !self.is_gone(d))
    }
    fn is_gone(&self, d: &LineDeparture) -> bool {
        (d.expected() as f32) < self.now
    }
    /// Moves everything to what is true now.
    fn follow(&mut self) {
        let at_once = !self.seen;
        if let Some(going) = &self.going {
            let kept = self.departures.iter().find(|d| d.is_same(going));
            if kept.is_none_or(|d| d.cancelled || self.is_gone(d)) {
                self.going = None;
            }
        }
        let (mut depart, mut away) = (0., None);
        if let Some(d) = self.chosen() {
            depart = d.expected() as f32 - self.now;
            away = d.away;
        }
        let walk = if self.going.is_some() {
            depart
        } else {
            self.walk
        };
        let leave = (depart - walk).max(0.);
        let round = if depart > ROUND { ROUND * 2. } else { ROUND };
        for (glide, to) in [
            (&mut self.leave, leave),
            (&mut self.depart, depart),
            (&mut self.round, round),
        ] {
            // A second more or less needs no pictures in between.
            if at_once || (to - glide.value()).abs() < 0.4 {
                *glide = Glide::at(to);
            } else if to != glide.target() {
                glide.go(to, 400.);
            }
        }
        if let Some(to) = away {
            if at_once {
                self.away = Glide::at(to);
            } else if to != self.away.target() {
                self.away.go(to, 1000.);
            }
        }
    }
    fn toggle(&mut self) {
        self.set_on_my_way(self.going.is_none());
        self.changed = true;
    }
    fn time(minutes: i32) -> String {
        crate::locale::current().minutes(minutes.rem_euclid(1440) as u16)
    }
    /// The number in the dial and what stands under it.
    fn number(&self) -> (String, String) {
        let Some(d) = self.chosen().filter(|_| self.card.state().has_value()) else {
            return ("\u{2013}".into(), String::new());
        };
        let left = if self.going.is_some() {
            (d.expected() as f32 - self.now).max(0.) as u32
        } else {
            self.leave_in().unwrap_or(0)
        };
        match left {
            0 => (self.words.now.clone(), String::new()),
            1..60 => (left.to_string(), self.words.minutes.clone()),
            _ => (
                format!("{}:{:02}", left / 60, left % 60),
                self.words.hours.clone(),
            ),
        }
    }
    /// What to do: leave by a time, or go. Then the same in fewer words.
    fn advice(&self) -> Vec<String> {
        let Some(d) = self.chosen() else {
            return vec![self.words.none.clone()];
        };
        let with = |words: &str, time: String| vec![words.replace("{time}", &time), time];
        if self.going.is_some() {
            return with(&self.words.departs, Self::time(d.expected()));
        }
        if self.leave_in() == Some(0) {
            return vec![self.words.go_now.clone()];
        }
        // Rounded down, so that nobody is a minute late.
        let by = (d.expected() as f32 - self.walk).floor() as i32;
        with(&self.words.leave_by, Self::time(by))
    }
    fn delay_words(&self, d: &LineDeparture) -> Option<String> {
        let words = match d.delay {
            0 => return None,
            1.. => &self.words.late,
            _ => &self.words.early,
        };
        Some(words.replace("{n}", &d.delay.unsigned_abs().to_string()))
    }
    /// Where it leaves, and whether that is news.
    fn place(&self, d: &LineDeparture) -> (String, bool) {
        if d.moved && !d.from.is_empty() {
            (self.words.moved.replace("{place}", &d.from), true)
        } else {
            (d.from.clone(), false)
        }
    }
    /// Why the card does not show an earlier one: in full and in short.
    fn reason(&self) -> Option<Vec<String>> {
        let d = self.skipped()?;
        let w = &self.words;
        let (long, short) = if d.cancelled {
            (&w.was_cancelled, &w.cancelled)
        } else {
            (&w.missed, &w.too_late)
        };
        let time = Self::time(d.expected());
        Some(vec![long.replace("{time}", &time), short.clone()])
    }
    /// The one thing worth knowing about the chosen one, and whether it is bad news.
    fn note(&self) -> Option<(Vec<String>, bool)> {
        let chosen = self.chosen();
        // The other sizes name the platform anyway.
        if let Some(d) = chosen.filter(|_| self.card.size() == GlanceSize::Small) {
            if let (place, true) = self.place(d) {
                return Some((vec![place, d.from.clone()], true));
            }
        }
        if let Some(late) = chosen.and_then(|d| self.delay_words(d)) {
            return Some((vec![late], true));
        }
        if let Some(reason) = self.reason() {
            return Some((reason, true));
        }
        chosen
            .filter(|d| d.last)
            .map(|_| (vec![self.words.last.clone()], false))
    }
    /// Everything that is worth an announcement when it changes. The minutes are not.
    fn news(&self) -> String {
        let first = |texts: Vec<String>| texts.into_iter().next();
        let mut said: Vec<_> = self.reason().and_then(first).into_iter().collect();
        said.extend(first(self.advice()));
        if let Some(d) = self.chosen() {
            said.push(format!("{} {}", d.line, d.to));
            if self.going.is_none() {
                said.push(
                    self.words
                        .departs
                        .replace("{time}", &Self::time(d.expected())),
                );
            }
            said.push(self.place(d).0);
            said.extend(self.delay_words(d));
            if d.last {
                said.push(self.words.last.clone());
            }
        }
        spoken(said.iter().map(String::as_str))
    }
    fn has_stops(&self) -> bool {
        self.chosen().is_some_and(|d| d.stops.len() > 1)
    }
    /// The next departures that did not leave yet, with the chosen one among them.
    fn listed(&self) -> Vec<usize> {
        let most = LISTED + usize::from(!self.has_stops());
        let mut all: Vec<_> = (0..self.departures.len())
            .filter(|i| !self.is_gone(&self.departures[*i]))
            .collect();
        if let Some(at) = self.pick().and_then(|i| all.iter().position(|k| *k == i)) {
            if at >= most {
                all.drain(..=at - most);
            }
        }
        all.truncate(most);
        all
    }
    fn paint_dial(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let side = r.width.min(r.height);
        let pen = (side * 0.085).max(s.s2);
        let radius = (side - pen) * 0.5;
        let center = r.center();
        let near = r.inflate(pen);
        let blue = state.tint(glance_color(t, 0), t);
        let more = if t.mode == ThemeMode::Dark {
            0.75
        } else {
            0.45
        };
        let track = p.surface_sunken.mix(p.border_subtle, more);
        let full = std::f32::consts::TAU;
        // A little more than once around, so that no seam shows.
        let ring = arc(center, radius, 0., full + 0.03);
        stroke(c, &ring, (pen, false), track, near);
        let on = |angle: f32, far: f32| add(center, times(toward(angle), far));
        let round = self.round.value().max(1.);
        // Every five minutes a mark inside the ring.
        let inner = radius - pen * 0.5 - s.s1;
        let marks = (round / 5.).round().max(1.) as usize;
        for i in 0..marks {
            let angle = full * i as f32 / marks as f32;
            c.fill_circle(
                on(angle, inner),
                t.border_width() * 0.8,
                p.muted.mix(p.surface, 0.4),
            );
        }
        let has = state.has_value() && self.chosen().is_some();
        if has {
            let angle = |minutes: f32| full * (minutes / round).clamp(0., 0.985);
            let (leave, depart) = (angle(self.leave.value()), angle(self.depart.value()));
            // The way on foot in dots, from the end to the start.
            let step = pen * 0.86 / radius;
            let mut at = depart - step * 1.35;
            while at > leave + step * if leave > 0. { 1.05 } else { 0. } {
                c.fill_circle(on(at, radius), pen * 0.24, blue);
                at -= step;
            }
            if leave > 0. {
                stroke(c, &arc(center, radius, 0., leave), (pen, false), blue, near);
                for end in [0., leave] {
                    c.fill_circle(on(end, radius), pen * 0.5, blue);
                }
            }
            let end = on(depart, radius);
            let dot = pen * 0.62;
            c.fill_circle(end, dot + t.focus_width, p.surface);
            c.fill_circle(end, dot, blue);
            c.fill_circle(end, dot * 0.42, p.surface);
        }
        let (number, unit) = self.number();
        let bold = FontWeight::SemiBold;
        let size = (side * 0.27).round();
        let room = (inner - s.s1_5) * 1.8;
        let size = fitted(&number, [size, size * 0.8, size * 0.62], bold, room);
        let tall = font::line_height(size);
        let small = if side > 110. { a.copy } else { a.meta };
        let low = if unit.is_empty() {
            0.
        } else {
            font::line_height(small) * 0.9
        };
        let y = center.y - (tall + low) * 0.5;
        let row = Rect::new(center.x - radius, y, radius * 2., tall);
        line_label(c, row, &number, size, bold, state.ink(t), true);
        if low > 0. {
            let row = Rect::new(row.x, y + tall * 0.93, row.width, font::line_height(small));
            let regular = FontWeight::Regular;
            line_label(c, row, &unit, small, regular, p.muted, true);
        }
    }
    /// The name of a line on its own field. Returns where the words after it begin.
    fn badge(c: &mut Canvas<'_>, at: Point, line: &str, color: Color, t: &Theme) -> f32 {
        let (a, s) = (t.type_scale, t.spacing);
        let bold = FontWeight::SemiBold;
        let tall = s.s5;
        let wide = font::measure_text(line, a.meta, bold).width + s.s1_5 * 2.;
        let r = Rect::new(at.x, at.y - tall * 0.5, wide.clamp(tall, s.s8 * 2.), tall);
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.sm), color);
        let ink = navigation::on_color(color, t);
        line_label(c, r, line, a.meta, bold, ink, true);
        r.right() + s.s2
    }
    /// The stops before yours, and the vehicle between them.
    fn paint_stops(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let Some(d) = self.chosen().filter(|d| d.stops.len() > 1) else {
            return;
        };
        let state = self.card.state();
        if r.is_empty() || !state.has_value() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let shown = self.card.arrival();
        let blue = state.tint(glance_color(t, 0), t);
        // At most five fit with their names. The first ones give way.
        let stops = &d.stops[d.stops.len().saturating_sub(5)..];
        let last = stops.len() - 1;
        let y = r.y + s.s2;
        let wide = r.width / stops.len() as f32;
        let x = |i: f32| r.x + s.s2 + (r.width - s.s4) * (i / last as f32).clamp(0., 1.);
        let near = r.inflate(s.s2);
        let pen = s.s1;
        let track = p.surface.mix(p.text, 0.18);
        let line = |c: &mut Canvas<'_>, from: f32, to: f32, color: Color| {
            let ends = [Point::new(from, y), Point::new(to, y)];
            stroke(c, &ends, (pen, true), color, near);
        };
        line(c, x(0.), x(last as f32), track);
        let vehicle = d.away.map(|_| last as f32 - self.away.value());
        if let Some(at) = vehicle {
            line(c, x(at), x(last as f32), blue);
        }
        // From yours to the first one: a name takes its place, and the next one gives way.
        let mut free = r.right();
        for (i, name) in stops.iter().enumerate().rev() {
            let yours = i == last;
            let ahead = vehicle.is_some_and(|at| i as f32 >= at);
            let at = Point::new(x(i as f32), y);
            let size = if yours { s.s1_5 } else { s.s1 };
            c.fill_circle(
                at,
                size + t.border_width(),
                if ahead { blue } else { track },
            );
            c.fill_circle(at, size - t.border_width() * 0.5, p.surface);
            let (weight, ink) = if yours {
                (FontWeight::SemiBold, state.ink(t))
            } else {
                (FontWeight::Regular, p.muted)
            };
            let most = if yours { wide * 1.5 } else { wide - s.s1 };
            let used = font::measure_text(name, a.meta, weight).width.min(most) + 1.;
            let left = (at.x - used * 0.5).min(free - used).max(r.x);
            let used = used.min(free - left);
            // Too little for a word says nothing.
            if used < s.s6 {
                continue;
            }
            let row = Rect::new(left, y + s.s3, used, font::line_height(a.meta));
            free = left - s.s2;
            line_label(c, row, name, a.meta, weight, ink.with_opacity(shown), false);
        }
        if let Some(at) = vehicle {
            // From the side, with its windows, a little above the line it runs on.
            let (long, high) = (s.s8 - s.s1, s.s4 - s.s0_5);
            let left = (x(at) - long * 0.5).clamp(r.x, (r.right() - long).max(r.x));
            let body = Rect::new(left, y - high * 0.5, long, high);
            let edge = t.focus_width;
            let round = CornerRadii::all(s.s1);
            c.fill_rounded_rect(body.inflate(edge), CornerRadii::all(s.s1 + edge), p.surface);
            c.fill_rounded_rect(body, round, blue);
            let glass = navigation::on_color(blue, t);
            let (gap, foot) = (s.s0_5, s.s1_5);
            let pane = (long - gap * 5.) / 4.;
            for i in 0..4 {
                let left = body.x + gap + (pane + gap) * i as f32;
                let window = Rect::new(left, body.y + gap * 1.25, pane, high - foot - gap * 1.25);
                c.fill_rounded_rect(window, CornerRadii::all(1.), glass);
            }
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        if r.is_empty() || !state.has_value() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let shown = self.card.arrival();
        let blue = state.tint(glance_color(t, 0), t);
        let listed = self.listed();
        if listed.len() < 2 {
            return;
        }
        let tall = r.height / listed.len() as f32;
        let chosen = self.pick();
        let regular = FontWeight::Regular;
        for (k, i) in listed.into_iter().enumerate() {
            let d = &self.departures[i];
            let row = Rect::new(r.x, r.y + tall * k as f32, r.width, tall);
            c.fill_rect(
                Rect::new(row.x, row.y, row.width, t.border_width()),
                p.border_subtle.with_opacity(0.6 * shown),
            );
            let yours = chosen == Some(i);
            let out = !yours && (d.cancelled || d.expected() as f32 - self.walk < self.now);
            let field = if yours {
                blue
            } else {
                p.surface.mix(p.text, 0.12)
            };
            let y = row.center().y;
            let x = Self::badge(c, Point::new(row.x, y), &d.line, field, t);
            let ink = if out || !state.is_live() {
                p.muted
            } else {
                p.text
            };
            let ink = ink.with_opacity(shown);
            let weight = if yours { FontWeight::SemiBold } else { regular };
            // The time stands at the end. An old one is crossed out beside the new one.
            let time = Self::time(d.expected());
            let line = font::line_height(a.copy);
            let at = Rect::new(x, y - line * 0.5, (row.right() - x).max(0.), line);
            right_label(c, at, &time, (a.copy, weight), ink);
            let used = font::measure_text(&time, a.copy, weight).width;
            if d.cancelled {
                let from = Point::new(row.right() - used, y);
                c.draw_line(from, Point::new(row.right(), y), t.border_width(), ink);
            }
            let status = if d.cancelled {
                Some((self.words.cancelled.clone(), p.danger))
            } else if out {
                Some((self.words.too_late.clone(), p.muted))
            } else if let Some(late) = self.delay_words(d) {
                Some((late, p.warning))
            } else if d.last {
                Some((self.words.last.clone(), p.muted))
            } else {
                None
            };
            let mut end = row.right() - used - s.s2;
            if let Some((words, color)) = status {
                let color = if state.is_live() { color } else { p.muted };
                let low = font::line_height(a.meta);
                let at = Rect::new(x, y - low * 0.5, (end - x).max(0.), low);
                right_label(c, at, &words, (a.meta, regular), color.with_opacity(shown));
                end -= font::measure_text(&words, a.meta, regular).width + s.s2;
            }
            let at = Rect::new(x, y - line * 0.5, (end - x).max(0.), line);
            line_label(c, at, &d.to, a.copy, weight, ink, false);
        }
    }
    /// When it departs and where, then a note.
    fn paint_more(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        if r.is_empty() || !state.has_value() {
            return;
        }
        let (p, a) = (&t.palette, t.type_scale);
        let shown = self.card.arrival();
        let row = font::line_height(a.meta);
        let regular = FontWeight::Regular;
        let mut lines = Vec::new();
        // Small has room for the note alone.
        let small = self.card.size() == GlanceSize::Small;
        if let Some(d) = self.chosen().filter(|_| !small) {
            if self.going.is_none() {
                let time = Self::time(d.expected());
                let departs = self.words.departs.replace("{time}", &time);
                lines.push((vec![departs, time], p.muted, regular));
            }
            let walk = (self.walk.ceil() as u32).to_string();
            let walk = self.words.walk.replace("{n}", &walk);
            let (place, moved) = self.place(d);
            let (ink, weight) = match moved {
                true if state.is_live() => (p.warning, FontWeight::Medium),
                true => (p.muted, FontWeight::Medium),
                false => (p.muted, regular),
            };
            let walks = self.going.is_none();
            let mut own_line = true;
            if walks && !moved && !place.is_empty() {
                let both = format!("{place}  \u{b7}  {walk}");
                // Without a note there is a line for each.
                own_line = font::measure_text(&both, a.meta, regular).width > r.width;
                if !own_line {
                    lines.push((vec![both], ink, weight));
                }
            }
            if own_line {
                if !place.is_empty() {
                    lines.push((vec![place, d.from.clone()], ink, weight));
                }
                if walks && (d.from.is_empty() || self.note().is_none()) {
                    lines.push((vec![walk], p.muted, regular));
                }
            }
        }
        if let Some((note, bad)) = self.note() {
            let ink = if bad && state.is_live() {
                p.warning
            } else {
                p.text
            };
            lines.push((note, ink, FontWeight::Medium));
        }
        let step = row + t.spacing.s0_5;
        // Medium has them at the foot of the card, Large right below the advice.
        let top = if self.card.size() == GlanceSize::Medium {
            r.bottom() - step * lines.len() as f32 + t.spacing.s0_5
        } else {
            r.y
        };
        for (i, (texts, ink, weight)) in lines.into_iter().enumerate() {
            let at = Rect::new(r.x, top + step * i as f32, r.width, row);
            let words = that_fits(texts, r.width, a.meta, weight);
            line_label(
                c,
                at,
                &words,
                a.meta,
                weight,
                ink.with_opacity(shown),
                false,
            );
        }
    }
    /// The button that keeps a departure, with its name on it.
    fn paint_button(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, r) = (&t.palette, self.button);
        if r.is_empty() {
            return;
        }
        let blue = self.card.state().tint(glance_color(t, 0), t);
        let round = CornerRadii::all(r.height * 0.5);
        let (held, over) = (self.strip.pressed() == GOING, self.strip.hovered() == GOING);
        let on = self.going.is_some();
        let fill = if on { blue } else { p.surface_sunken };
        let fill = match (held, over) {
            (true, _) => fill.mix(p.text, 0.14),
            (_, true) => fill.mix(p.text, 0.07),
            _ => fill,
        };
        c.fill_rounded_rect(r, round, fill);
        let ink = if on {
            navigation::on_color(blue, t)
        } else {
            p.text
        };
        let (size, weight) = (t.type_scale.copy, FontWeight::Medium);
        let words = &self.words.on_my_way;
        let size = fitted(
            words,
            [size, t.type_scale.meta],
            weight,
            r.width - t.spacing.s4,
        );
        line_label(c, r.inflate(-t.spacing.s1), words, size, weight, ink, true);
        if self.strip.keyboard && ctx.is_focused(self.strip.id()) {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0. }
}
/// In the order they leave.
fn sorted(departures: impl IntoIterator<Item = LineDeparture>) -> Vec<LineDeparture> {
    let mut all: Vec<_> = departures.into_iter().collect();
    all.sort_by_key(LineDeparture::expected);
    all
}
impl Widget for DepartureCard {
    fn id(&self) -> WidgetId {
        self.strip.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(bounds, ctx);
        self.seen = true;
        let words = self.card.content(t);
        let line = font::line_height;
        self.strip.start();
        self.button = Rect::ZERO;
        let (dial, mut title, detail);
        let (mut more, mut stops, mut rows) = (Rect::ZERO, Rect::ZERO, Rect::ZERO);
        let below = (line(a.meta) + s.s0_5) * 3. - s.s0_5;
        match size {
            GlanceSize::Small => {
                let mut y = words.bottom() - line(a.meta);
                if self.card.state().is_live() && self.note().is_some() {
                    more = Rect::new(words.x, y, words.width, line(a.meta));
                    y -= line(a.meta);
                }
                detail = Rect::new(words.x, y, words.width, line(a.meta));
                title = Rect::ZERO;
                let side = (y - s.s1_5 - words.y).min(words.width);
                dial = Rect::new(words.x, words.y, side, side);
            }
            GlanceSize::Medium => {
                let side = words.height;
                dial = Rect::new(words.x, words.y, side, side);
                let x = dial.right() + s.s5;
                let width = words.right() - x;
                title = Rect::new(x, words.y, width, line(a.heading));
                if self.chosen().is_none() {
                    title.height = 0.;
                }
                let y = title.bottom() + if title.is_empty() { 0. } else { s.s0_5 };
                detail = Rect::new(x, y, width, line(a.copy));
                more = Rect::new(x, words.bottom() - below, width, below);
            }
            GlanceSize::Large => {
                let count = self.listed().len();
                let has_stops = self.has_stops();
                let button = ctx.control_height();
                let any = self.chosen().is_some();
                // When nothing is left there is no line to name and only one note.
                let first = if any { line(a.heading) + s.s0_5 } else { 0. };
                let below = if any { below } else { line(a.meta) };
                let height = first + line(a.copy) + s.s1 + below;
                let mut tall = s.s8 + s.s1;
                if !has_stops {
                    // The rows take the room of the stops.
                    let head = (words.width * 0.5).max(height + s.s1 + button);
                    let room = words.height - head - s.s3;
                    tall = (room / count.max(1) as f32).clamp(tall, s.s8 + s.s6);
                }
                // One alone is already in the words, so it needs no list.
                let list = count > 1;
                let mut y = words.bottom();
                if list {
                    let high = tall * count as f32;
                    rows = Rect::new(words.x, y + s.s2 - high, words.width, high);
                    y = rows.y - s.s3;
                }
                let string = s.s2 + s.s3 + line(a.meta);
                if list {
                    let room = y - words.y - if has_stops { string + s.s5 } else { 0. };
                    let side = room.min(words.width * 0.5);
                    // What is left over stands above and below the stops.
                    let gap = (room - side) * 0.5;
                    if has_stops {
                        stops = Rect::new(words.x, y - gap - string, words.width, string);
                    }
                    dial = Rect::new(words.x, words.y, side, side);
                    let x = dial.right() + s.s5;
                    let width = words.right() - x;
                    title = Rect::new(x, words.y, width, line(a.heading));
                    // Beside the foot of the dial, and lower when a tall one meets the words.
                    let foot = (words.y + height + s.s1).max(dial.bottom() - button);
                    self.button = Rect::new(x, foot, width, button);
                } else {
                    // The dial stands above the words.
                    y -= height;
                    let half = words.width * 0.5;
                    title = Rect::new(words.x, y, words.width, line(a.heading));
                    let foot = words.bottom() - button;
                    let width = half - s.s2;
                    self.button = Rect::new(words.right() - width, foot, width, button);
                    y -= s.s4;
                    if has_stops {
                        y -= string;
                        stops = Rect::new(words.x, y, words.width, string);
                        y -= s.s4;
                    }
                    let side = (y - words.y).min(words.width);
                    dial = Rect::new(words.center().x - side * 0.5, words.y, side, side);
                }
                let y = title.y + first;
                detail = Rect::new(title.x, y, title.width, line(a.copy));
                let width = if list {
                    title.width
                } else {
                    self.button.x - s.s2 - title.x
                };
                more = Rect::new(title.x, detail.bottom() + s.s1, width, below);
            }
        }
        for (key, place) in [
            (DIAL, dial),
            (TITLE, title),
            (DETAIL, detail),
            (MORE, more),
            (STOPS, stops),
            (ROWS, rows),
        ] {
            self.card.part(key, place, ctx);
        }
        let has = self.card.state().has_value();
        if self.chosen().is_some() && has {
            let name = self.words.on_my_way.clone();
            self.strip
                .add(GOING, &name, self.button, None, self.going.is_some());
        } else {
            self.button = Rect::ZERO;
        }
        let state = self.card.state();
        let mut children = self.strip.nodes();
        let mut said = Vec::new();
        if has {
            let (number, unit) = self.number();
            if self.chosen().is_some() {
                said.push(format!("{number} {unit}").trim().to_owned());
            }
            for i in self.listed() {
                let d = &self.departures[i];
                let status = if d.cancelled {
                    self.words.cancelled.clone()
                } else {
                    self.delay_words(d).unwrap_or_default()
                };
                let time = Self::time(d.expected());
                said.push(
                    format!("{time} {} {} {status}", d.line, d.to)
                        .trim()
                        .to_owned(),
                );
            }
            let news = self.news();
            children.push(
                LayoutNode::new(self.live, &news, WidgetRole::Text, detail).with_semantics(
                    Semantics::new(AccessRole::StaticText)
                        .named(&news)
                        .live(LivePoliteness::Polite),
                ),
            );
        }
        said.extend(state.words().map(String::from));
        let p = &t.palette;
        LayoutNode::new(self.id(), &self.words.name, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.words.name.as_str()]))
                    .described(spoken(said.iter().map(String::as_str))),
            )
            .with_contrast(p.muted, p.surface, false)
            .with_contrast(p.warning, p.surface, false)
            .with_contrast(p.danger, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        let small = self.card.size() == GlanceSize::Small;
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        self.paint_dial(c, self.card.drawn(DIAL), t);
        let title = self.card.drawn(TITLE);
        let detail = self.card.drawn(DETAIL);
        let blue = state.tint(glance_color(t, 0), t);
        let shown = self.card.arrival();
        let chosen = self.chosen();
        if let Some(d) = chosen.filter(|_| !title.is_empty()) {
            let at = Point::new(title.x, title.center().y);
            let x = Self::badge(c, at, &d.line, blue.with_opacity(shown), t);
            let row = Rect::new(x, title.y, (title.right() - x).max(0.), title.height);
            let bold = FontWeight::SemiBold;
            let size = fitted(&d.to, [a.heading, a.copy_lg], bold, row.width);
            let ink = state.ink(t).with_opacity(shown);
            line_label(c, row, &d.to, size, bold, ink, false);
        }
        let low = if small { a.meta } else { a.copy };
        let ink = if chosen.is_some() { p.text } else { p.muted };
        let advice = that_fits(self.advice(), detail.width, low, FontWeight::Regular);
        self.card.paint_detail(c, detail, &advice, low, ink, t);
        self.paint_more(c, self.card.drawn(MORE), t);
        self.paint_stops(c, self.card.drawn(STOPS), t);
        self.paint_rows(c, self.card.drawn(ROWS), t);
        if small {
            // Which line it is stands in the free corner beside the dial.
            if let Some(d) = chosen.filter(|_| state.has_value()) {
                let bold = FontWeight::SemiBold;
                let wide = font::measure_text(&d.line, a.meta, bold).width + t.spacing.s3;
                let wide = wide.clamp(t.spacing.s5, t.spacing.s8 * 2.);
                let right = self.card.content(t).right();
                let at = Point::new(right - wide, self.card.content(t).y + t.spacing.s5 * 0.5);
                Self::badge(c, at, &d.line, blue, t);
            }
        }
        self.paint_button(c, ctx);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        let glides = [&self.leave, &self.depart, &self.round, &self.away];
        self.card.is_moving() || glides.into_iter().any(Glide::is_moving)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            let motion = &ctx.theme.motion;
            self.card.advance(*dt_ms, motion);
            for glide in [
                &mut self.leave,
                &mut self.depart,
                &mut self.round,
                &mut self.away,
            ] {
                glide.advance(*dt_ms, motion);
            }
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let mut result = self.strip.handle_event(e, ctx);
        if self.strip.take_action().is_some() {
            self.toggle();
            result.request_tick |= self.wants_tick();
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.strip.key_of(id).is_some() && *action == AccessAction::Press {
            self.toggle();
            return EventResponse {
                request_tick: self.wants_tick(),
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
