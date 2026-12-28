//! The next meeting: the day comes along a road, and what is planned stands on it.
use super::home_parts::{
    Act, BUTTON, Controls, DETAIL, Deed, PICTURE, Sign, TITLE, card_access, card_methods,
    draw_sign, light, paper, sign_disc, smooth, text, tick, warm, word_button,
};
use super::time_parts::{chance, fade, for_finger, length};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon};
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};
use std::time::Duration;

/// What a person wants from a [`NextMeeting`] card. Both carry the id of the meeting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeetingAction {
    /// Open the call.
    Join(String),
    /// Show the way there.
    Route(String),
}

/// The words of a [`NextMeeting`] card.
#[derive(Clone, Debug)]
pub struct MeetingWords {
    /// When a meeting has begun.
    pub now: String,
    /// When nothing is left today, in short and in full.
    pub free: [String; 2],
    /// Name of the button that opens the call.
    pub join: String,
    /// Name of the button that shows the way.
    pub route: String,
    /// When it is time to go.
    pub leave_now: String,
    /// In front of another meeting at the same time.
    pub also: String,
    /// The time until it starts: "12 min".
    pub until: fn(Duration) -> String,
    /// The time until one has to go: "Leave in 8 min".
    pub leave: fn(Duration) -> String,
    /// When it ends: "Until 11:15".
    pub ends: fn(&str) -> String,
    /// How many there are that have no row: "+2 more".
    pub more: fn(usize) -> String,
}
impl Default for MeetingWords {
    fn default() -> Self {
        Self {
            now: "Now".into(),
            free: ["Free", "Nothing more today"].map(Into::into),
            join: "Join".into(),
            route: "Show the way".into(),
            leave_now: "Leave now".into(),
            also: "Also".into(),
            until: length,
            leave: |d| format!("Leave in {}", length(d)),
            ends: |at| format!("Until {at}"),
            more: |n| format!("+{n} more"),
        }
    }
}

const GO: usize = 0;
/// Rows for the rest of the day in the large layout.
const ROWS: usize = 3;
/// This long before the start the next one takes the place of one that still runs, and its
/// button becomes the strong one.
const SOON: f32 = 10.;

/// The time until the next meeting of today, how to get there, what overlaps with it, and the
/// rest of the day.
///
/// The card counts on from the time you give it.
#[derive(Debug)]
pub struct NextMeeting {
    id: WidgetId,
    card: GlanceCard,
    meetings: Vec<Meeting>,
    travel: Vec<(String, Duration)>,
    words: MeetingWords,
    /// Minutes after midnight.
    now: f64,
    /// Where the road is, which glides after `now`.
    at: Animated<f32>,
    action: Option<MeetingAction>,
    controls: Controls,
    rows: Rect,
    button: Rect,
}
impl NextMeeting {
    /// The meetings of today, and the time it is in minutes after midnight. Those a person
    /// declined are left out.
    pub fn new(now_minute: u16, meetings: impl IntoIterator<Item = Meeting>) -> Self {
        let mut me = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            meetings: Vec::new(),
            travel: Vec::new(),
            words: MeetingWords::default(),
            now: f64::from(now_minute),
            at: Animated::new(f32::from(now_minute), Pace::Slow, Easing::EaseOutCubic),
            action: None,
            controls: Controls::default(),
            rows: Rect::ZERO,
            button: Rect::ZERO,
        };
        me.set_meetings(meetings);
        me
    }
    /// How long it takes to get to the meeting with this id.
    #[must_use]
    pub fn with_travel(mut self, id: impl Into<String>, takes: Duration) -> Self {
        self.set_travel(id, takes);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: MeetingWords) -> Self {
        self.words = words;
        self
    }
    /// The meetings of today changed.
    pub fn set_meetings(&mut self, meetings: impl IntoIterator<Item = Meeting>) {
        let going = |m: &Meeting| m.response != Rsvp::Declined;
        self.meetings = meetings.into_iter().filter(going).collect();
        self.meetings.sort_by_key(|m| (m.start, m.end));
    }
    /// The way to the meeting with this id takes this long now.
    pub fn set_travel(&mut self, id: impl Into<String>, takes: Duration) {
        let id = id.into();
        self.travel.retain(|(of, _)| *of != id);
        self.travel.push((id, takes));
    }
    /// The time it is, in minutes after midnight.
    pub fn set_now(&mut self, minute: u16) {
        self.now = f64::from(minute);
    }
    /// What a person asked for since the last call.
    pub fn take_action(&mut self) -> Option<MeetingAction> {
        self.action.take()
    }
    /// The id of the meeting on the card.
    #[must_use]
    pub fn current(&self) -> Option<&str> {
        self.shown().map(|i| self.meetings[i].id.as_str())
    }
    card_methods!();

    /// The next one, or the one that runs until shortly before the next.
    fn shown(&self) -> Option<usize> {
        let now = self.now;
        let next = self.meetings.iter().position(|m| f64::from(m.start) > now);
        let runs = |m: &Meeting| f64::from(m.start) <= now && now < f64::from(m.end);
        let running = self.meetings.iter().position(runs);
        match (running, next) {
            (Some(run), Some(next)) => {
                let wait = f64::from(self.meetings[next].start) - now;
                Some(if wait <= f64::from(SOON) { next } else { run })
            }
            (run, next) => run.or(next),
        }
    }
    fn meeting(&self) -> Option<&Meeting> {
        let known = self.card.state().has_value();
        self.shown().filter(|_| known).map(|i| &self.meetings[i])
    }
    /// The time from now until `minute`, in whole minutes.
    fn until(&self, minute: f64) -> Duration {
        let left = (minute - self.now).ceil().max(0.);
        Duration::from_secs(left as u64 * 60)
    }
    /// When to leave for a meeting, in minutes after midnight.
    fn leaves(&self, m: &Meeting) -> Option<f64> {
        let (_, takes) = self.travel.iter().find(|(id, _)| *id == m.id)?;
        (f64::from(m.start) > self.now).then(|| f64::from(m.start) - takes.as_secs_f64() / 60.)
    }
    fn overlaps(&self, m: &Meeting) -> Vec<&Meeting> {
        let both = |x: &&Meeting| x.id != m.id && x.start < m.end && m.start < x.end;
        let gone = |x: &&Meeting| f64::from(x.end) > self.now;
        self.meetings.iter().filter(both).filter(gone).collect()
    }
    /// What comes besides the one on the card.
    fn rest(&self) -> Vec<&Meeting> {
        let shown = self.meeting().map(|m| m.id.as_str());
        let comes = |m: &&Meeting| f64::from(m.end) > self.now && shown != Some(m.id.as_str());
        self.meetings.iter().filter(comes).collect()
    }
    fn value(&self) -> String {
        if !self.card.state().has_value() {
            return "–".into();
        }
        match self.meeting() {
            None => self.words.free[0].clone(),
            Some(m) if f64::from(m.start) <= self.now => self.words.now.clone(),
            Some(m) => (self.words.until)(self.until(f64::from(m.start))),
        }
    }
    fn span(m: &Meeting) -> String {
        let l = crate::locale::current();
        format!("{} – {}", l.minutes(m.start), l.minutes(m.end))
    }
    /// The most pressing thing about the meeting: to go, until when it runs, or where it is.
    fn news(&self, m: &Meeting) -> String {
        let l = crate::locale::current();
        if f64::from(m.start) <= self.now {
            return (self.words.ends)(&l.minutes(m.end));
        }
        match self.leaves(m) {
            Some(at) if at <= self.now => self.words.leave_now.clone(),
            Some(at) => (self.words.leave)(self.until(at)),
            None if m.location.is_empty() => Self::span(m),
            None => m.location.clone(),
        }
    }
    /// Another one at the same time.
    fn also(&self, m: &Meeting) -> Option<String> {
        let others = self.overlaps(m);
        let first = others.first()?;
        Some(format!("{}: {}", self.words.also, first.title))
    }
    fn go(&self) -> Option<(MeetingAction, &str)> {
        let m = self.meeting()?;
        if m.online {
            Some((MeetingAction::Join(m.id.clone()), &self.words.join))
        } else if self.leaves(m).is_some() {
            Some((MeetingAction::Route(m.id.clone()), &self.words.route))
        } else {
            None
        }
    }
    /// Whether it is time to press the button.
    fn presses(&self) -> bool {
        self.meeting().is_some_and(|m| {
            let at = self.leaves(m).unwrap_or(f64::from(m.start));
            at - self.now <= f64::from(SOON)
        })
    }
    fn act(&mut self, act: Act) {
        if act == Act::Press(GO) {
            self.action = self.go().map(|(action, _)| action);
        }
    }
    fn summary(&self) -> String {
        let mut parts = vec![self.value()];
        if let Some(m) = self.meeting() {
            parts.extend([m.title.clone(), Self::span(m), m.location.clone()]);
            if self.news(m) != m.location && self.news(m) != Self::span(m) {
                parts.push(self.news(m));
            }
            for other in self.overlaps(m) {
                parts.push(format!("{}: {}", self.words.also, other.title));
            }
            let rest = self.rest();
            parts.extend(
                rest.iter()
                    .map(|m| format!("{} {}", Self::span(m), m.title)),
            );
        } else if self.card.state().has_value() {
            parts = vec![self.words.free[1].clone()];
        }
        parts.extend(self.card.state().words().map(Into::into));
        parts.retain(|p| !p.is_empty());
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }

    /// The sizes of the value and of the names in the medium layout, and the height of its button.
    /// Large text gets smaller, down to its usual size, until its lines stand above the button.
    fn medium(&self, high: f32, t: &Theme) -> (f32, f32, f32) {
        let (s, a) = (t.spacing, t.type_scale);
        let usual = |size: f32| crate::widgets::usual_size(size, t).map_or(size, |u| u.min(size));
        let least = (usual(a.display), usual(a.copy));
        let lines = |(value, name): (f32, f32)| {
            font::line_height(value) + 2. * (s.s0_5 + font::line_height(name))
        };
        let mut button = 0.;
        let mut room = high;
        if self.go().is_some() {
            let sm = t.control_heights.sm;
            let small = sm.min(crate::ControlHeights::default().sm);
            button = sm.min(high - lines(least) - s.s1).max(small);
            room -= button + s.s1;
        }
        const STEPS: u8 = 16;
        let part = |small: f32, large: f32, step: u8| {
            small + (large - small) * f32::from(step) / f32::from(STEPS)
        };
        let sizes = (0..=STEPS)
            .rev()
            .map(|step| (part(least.0, a.display, step), part(least.1, a.copy, step)));
        let fits = sizes.into_iter().find(|sizes| lines(*sizes) <= room);
        let (value, name) = fits.unwrap_or(least);
        (value, name, button)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (area, inner) = (
            r.inset(Insets::all(GlanceCard::margin(t))),
            self.card.content(t),
        );
        let go = self.go().map(|(_, name)| name.to_owned());
        let copy = font::line_height(a.copy);
        let disc = t.control_heights.md;
        self.rows = Rect::ZERO;
        self.button = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                let wide = inner.width - if go.is_some() { disc + s.s2 } else { 0. };
                title = Rect::new(inner.x, y, wide, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, wide, second);
                if go.is_some() {
                    let high = first + s.s0_5 + second;
                    let y = y + (high - disc) * 0.5;
                    self.button = Rect::new(inner.right() - disc, y, disc, disc);
                }
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.52).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                let wide = picture.x - s.s3 - inner.x;
                let (value, name, high) = self.medium(inner.height, t);
                title = Rect::new(inner.x, inner.y, wide, font::line_height(value));
                let y = title.bottom() + s.s0_5;
                detail = Rect::new(inner.x, y, wide, font::line_height(name));
                if go.is_some() {
                    self.button = Rect::new(inner.x, inner.bottom() - high, wide, high);
                }
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                if go.is_some() {
                    let high = ctx.control_height();
                    self.button = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = self.button.y - s.s3;
                }
                let rows = self.rest().len().min(ROWS) as f32;
                if rows > 0. {
                    let high = rows * (copy + s.s1);
                    self.rows = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = self.rows.y - s.s2;
                }
                let first = font::line_height(a.heading);
                let y = bottom - copy - s.s0_5 - first;
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, copy);
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.controls.start();
        if let Some(name) = go {
            self.card.part(BUTTON, self.button, ctx);
            let place = if ctx.compact {
                for_finger(self.button, t.control_heights.touch)
            } else {
                self.button
            };
            let live = self.usable();
            self.controls.add(GO, place, name, Deed::Press, live);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let now = self.at.value();
        let land = Land::new(state, now, t);
        let x = if self.card.size() == GlanceSize::Large {
            0.68
        } else {
            0.5
        };
        let road = Road {
            eye: Point::new(r.x + r.width * x, r.y + r.height * 0.56),
            deep: r.height * 0.46,
            // A sign over the road fits between the edges.
            wide: (r.height * 1.12).min(r.width * 0.82),
        };
        let horizon = road.eye.y;
        let sky = Rect::new(r.x, r.y, r.width, horizon - r.y);
        fade(c, sky, 0., &[(0., land.above), (1., land.below)]);
        let sun = Point::new(road.eye.x - r.height * 0.34, horizon - r.height * 0.06);
        let reach = Point::new(r.height * 0.8, r.height * 0.6);
        light(
            c,
            sky,
            0.,
            sun,
            reach,
            land.sun,
            if dark { 0.4 } else { 0.7 },
        );
        c.push_clip(sky);
        c.fill_circle(sun, r.height * 0.065, land.sun);
        // Two rows of hills, the far one paler.
        for (n, (high, long, color)) in [(0.15, 0.62, land.hills[0]), (0.085, 0.4, land.hills[1])]
            .into_iter()
            .enumerate()
        {
            let mut points = vec![
                Point::new(r.right(), horizon + 1.),
                Point::new(r.x, horizon + 1.),
            ];
            points.extend((0..=48).map(|i| {
                let x = r.width * i as f32 / 48.;
                let a = x / (r.height * long) + n as f32 * 1.9 + 0.6;
                let y = 0.55 + 0.3 * a.sin() + 0.15 * (a * 2.3).sin();
                Point::new(r.x + x, horizon - r.height * high * y)
            }));
            c.fill_polygon(&points, color);
        }
        c.pop_clip();
        let floor = Rect::new(r.x, horizon, r.width, r.bottom() - horizon);
        fade(
            c,
            floor,
            0.,
            &[
                (0., land.grass.mix(land.below, 0.45)),
                (0.3, land.grass),
                (1., land.grass),
            ],
        );
        self.paint_road(c, &road, now, &land);
        self.paint_things(c, &road, now, &land, t);
    }
    /// What stands along the road, from far away to here.
    fn paint_things(&self, c: &mut Canvas<'_>, road: &Road, now: f32, land: &Land, t: &Theme) {
        enum Thing {
            Tree(f32, f32),
            Post,
            Sign(usize),
        }
        let mut things = Vec::new();
        for i in 0..90_u32 {
            // A tree has its own minute of the day, so that they go by.
            let at = i as f32 * 17. + 9. * chance(i, 1);
            let side = if i % 2 == 0 { -1. } else { 1. };
            let x = side * (1.75 + 1.9 * chance(i, 2));
            things.push((at, Thing::Tree(x, 0.5 + 0.3 * chance(i, 3))));
        }
        things.extend((0..96).map(|i| (i as f32 * 15., Thing::Post)));
        let known = self.card.state().has_value();
        if known {
            let coming = self.meetings.iter().enumerate();
            things.extend(coming.map(|(i, m)| (f32::from(m.start), Thing::Sign(i))));
        }
        things.retain(|(at, _)| (0. ..420.).contains(&(at - now)));
        things.sort_by(|a, b| b.0.total_cmp(&a.0));
        let lanes = self.lanes();
        for (at, thing) in things {
            let ahead = at - now;
            let u = road.wide * road.near(ahead);
            // The air makes what is far away paler.
            let haze = 0.6 * (1. - road.near(ahead)).powi(3);
            match thing {
                Thing::Tree(x, high) => {
                    let foot = road.at(x, ahead);
                    let high = high * u;
                    let top = Point::new(foot.x, foot.y - high * 0.66);
                    let leaf = land.leaf.mix(land.below, haze);
                    let trunk = leaf.mix(land.shade, 0.3);
                    c.draw_line(foot, top, (high * 0.09).max(0.5), trunk);
                    c.fill_circle(top, high * 0.34, leaf);
                    let lit = Point::new(top.x - high * 0.08, top.y - high * 0.08);
                    c.fill_circle(lit, high * 0.24, leaf.mix(land.grass, 0.35));
                }
                Thing::Post => {
                    for x in [-1.14, 1.14] {
                        let foot = road.at(x, ahead);
                        let top = Point::new(foot.x, foot.y - u * 0.085);
                        c.draw_line(foot, top, (u * 0.018).max(0.5), land.line);
                    }
                }
                Thing::Sign(i) => self.paint_sign(c, road, (i, lanes[i], ahead), haze, land, t),
            }
        }
    }
    /// The place of each meeting beside those it overlaps with: from where to where on the road.
    fn lanes(&self) -> Vec<[f32; 2]> {
        let mut taken: Vec<usize> = Vec::new();
        for (i, m) in self.meetings.iter().enumerate() {
            let before = self.meetings[..i].iter().zip(&taken);
            let used: Vec<_> = before
                .filter(|(x, _)| x.start < m.end && m.start < x.end)
                .map(|(_, lane)| *lane)
                .collect();
            taken.push((0..).find(|lane| !used.contains(lane)).unwrap_or(0));
        }
        let lane = |(i, m): (usize, &Meeting)| {
            let both = |x: &(&Meeting, &usize)| x.0.start < m.end && m.start < x.0.end;
            let of = self.meetings.iter().zip(&taken).filter(both);
            let all = of.map(|(_, lane)| lane + 1).max().unwrap_or(1) as f32;
            let from = taken[i] as f32 / all;
            [from * 2. - 1., (from + 1. / all) * 2. - 1.]
        };
        self.meetings.iter().enumerate().map(lane).collect()
    }
    fn paint_road(&self, c: &mut Canvas<'_>, road: &Road, now: f32, land: &Land) {
        const FAR: f32 = 1500.;
        let strip = |c: &mut Canvas<'_>, [a, b]: [f32; 2], [from, to]: [f32; 2], color: Color| {
            let points = [
                road.at(a, from),
                road.at(a, to),
                road.at(b, to),
                road.at(b, from),
            ];
            c.fill_polygon(&points, color);
        };
        let here = -8.;
        strip(c, [-1.08, 1.08], [here, FAR], land.line);
        strip(c, [-1., 1.], [here, FAR], land.road);
        // The road is painted for as long as a meeting takes.
        let known = self.card.state().has_value();
        let lanes = self.lanes();
        let shown = self.shown();
        for (i, m) in self.meetings.iter().enumerate().filter(|_| known) {
            let (from, to) = (f32::from(m.start) - now, f32::from(m.end) - now);
            if to > 0. {
                let color = if shown == Some(i) {
                    land.next
                } else {
                    land.later
                };
                let [a, b] = lanes[i];
                strip(
                    c,
                    [a + 0.03, b - 0.03],
                    [from.max(here), to],
                    color.with_alpha(0.55),
                );
            }
        }
        // The line in the middle is orange from the moment one has to go.
        let way = self
            .meeting()
            .and_then(|m| Some((self.leaves(m)? as f32, f32::from(m.start))));
        let mut at = (now / 6.).floor() * 6.;
        while at - now < 400. {
            let going = way.is_some_and(|(leave, start)| at + 3. > leave && at < start);
            let near = road.near(at - now);
            let half = if going { 0.045 } else { 0.022 };
            let color = if going { land.go } else { land.line };
            let color = color.mix(land.road, 0.5 * (1. - near).powi(2));
            strip(
                c,
                [-half, half],
                [(at - now).max(here), at + 3.4 - now],
                color,
            );
            at += 6.;
        }
        if let Some((leave, _)) = way.filter(|(leave, _)| *leave > now) {
            let ahead = leave - now;
            strip(c, [-0.97, 0.97], [ahead, ahead + 1.6], land.go);
        }
    }
    /// A sign over the lane of a meeting. One that has the road to itself stands on two legs.
    fn paint_sign(
        &self,
        c: &mut Canvas<'_>,
        road: &Road,
        (i, [left, right], ahead): (usize, [f32; 2], f32),
        haze: f32,
        land: &Land,
        t: &Theme,
    ) {
        const HIGH: f32 = 0.86;
        const PANEL: f32 = 0.31;
        let u = road.wide * road.near(ahead);
        let strong = self.shown() == Some(i);
        let color = if strong { land.next } else { land.later };
        let color = color.mix(land.below, if strong { haze * 0.4 } else { haze });
        let at = |x: f32, up: f32| {
            let foot = road.at(x, ahead);
            Point::new(foot.x, foot.y - up * u)
        };
        let leg = land.leg.mix(land.below, haze);
        let thick = (u * 0.03).max(0.6);
        let out = if right - left > 1.9 { 1.2 } else { 1.46 };
        // Signs beside each other reach out over the edges of the road.
        let (l, r) = (
            if left <= -1. { -out } else { left + 0.03 },
            if right >= 1. { out } else { right - 0.03 },
        );
        for (x, stands) in [(l, left <= -1.), (r, right >= 1.)] {
            if stands {
                c.fill_circle(at(x, 0.), thick * 0.9, land.shade.with_alpha(0.25));
                c.draw_line(at(x, 0.), at(x, HIGH), thick, leg);
            }
        }
        let (a, b) = (at(l, HIGH), at(r, HIGH - PANEL));
        c.draw_line(
            Point::new(a.x, a.y + u * 0.05),
            Point::new(b.x, a.y + u * 0.05),
            thick,
            leg,
        );
        let inset = if left <= -1. && right >= 1. {
            u * 0.07
        } else {
            0.
        };
        let panel = Rect::new(a.x + inset, a.y, b.x - a.x - inset * 2., b.y - a.y);
        let round = CornerRadii::all((u * 0.035).min(panel.height * 0.25));
        c.fill_rounded_rect(panel, round, color);
        if panel.height < 13. {
            return;
        }
        let edge = panel.inset(Insets::all((u * 0.016).max(1.)));
        let line = (u * 0.009).max(0.7);
        c.stroke_rounded_rect(edge, round, line, land.on.with_alpha(0.6));
        let words = crate::locale::current().minutes(self.meetings[i].start);
        let a = t.type_scale;
        for size in [a.display, a.heading, a.copy_lg, a.copy, a.label] {
            let bold = FontWeight::SemiBold;
            let wide = font::measure_text(&words, size, bold).width;
            if wide + size * 0.5 < panel.width && size * 1.25 < panel.height {
                text(c, t, panel, &words, (size, bold), land.on, 0.5);
                return;
            }
        }
        // Too far away to read: it points down to its lane.
        let (o, half) = (panel.center(), panel.height * 0.26);
        let width = (u * 0.03).max(1.);
        let foot = Point::new(o.x, o.y + half);
        c.draw_line(Point::new(o.x, o.y - half), foot, width, land.on);
        for side in [-1., 1.] {
            let from = Point::new(o.x + half * 0.7 * side, o.y + half * 0.3);
            c.draw_line(from, foot, width, land.on);
        }
    }
    fn paint_words(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let bold = FontWeight::SemiBold;
        let regular = (a.copy, FontWeight::Regular);
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let ink = state.ink(t);
        let muted = p.muted.with_alpha(seen);
        let m = self.meeting();
        let free = if state.has_value() {
            self.words.free[1].as_str()
        } else {
            ""
        };
        match self.card.size() {
            GlanceSize::Small => {
                text(c, t, title, &self.value(), (a.copy_lg, bold), ink, 0.);
                let name = m.map_or(free, |m| &m.title);
                self.card.paint_detail(c, detail, name, a.meta, p.muted, t);
            }
            GlanceSize::Medium => {
                let (big, copy, _) = self.medium(self.card.content(t).height, t);
                let value = self.value();
                let wide = font::measure_text(&value, big, bold).width;
                let size = if wide > title.width {
                    a.heading.min(big)
                } else {
                    big
                };
                text(c, t, title, &value, (size, bold), ink, 0.);
                let name = m.map_or(free, |m| &m.title);
                text(c, t, detail, name, (copy, FontWeight::Medium), p.text, 0.);
                let mut row = Rect::new(
                    detail.x,
                    detail.bottom() + s.s0_5,
                    detail.width,
                    detail.height,
                );
                let news = m.map(|m| {
                    let news = self.news(m);
                    let wide = font::measure_text(&news, copy, FontWeight::Regular).width;
                    if wide > row.width && news == Self::span(m) {
                        // The beginning is in the line above already.
                        return (self.words.ends)(&crate::locale::current().minutes(m.end));
                    }
                    news
                });
                let news = news.unwrap_or_default();
                self.card.paint_detail(c, row, &news, copy, muted, t);
                row.y += row.height + s.s0_5;
                let also = m.and_then(|m| self.also(m));
                let end = if self.button.is_empty() {
                    self.card.content(t).bottom()
                } else {
                    self.button.y
                };
                let room = row.bottom() <= end;
                if let Some(also) = also.filter(|_| room && state.is_live()) {
                    text(c, t, row, &also, (copy, regular.1), muted, 0.);
                }
            }
            GlanceSize::Large => {
                let name = m.map_or(free, |m| &m.title);
                text(c, t, title, name, (a.heading, bold), p.text, 0.);
                let about = m.map(|m| {
                    let mut about = Self::span(m);
                    if !m.location.is_empty() {
                        about = format!("{about} · {}", m.location);
                    }
                    about
                });
                let about = about.unwrap_or_default();
                self.card
                    .paint_detail(c, detail, &about, a.copy, p.muted, t);
                self.paint_rows(c, t, seen);
            }
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let rest = self.rest();
        let rows = rest.len().min(ROWS);
        if rows == 0 || self.rows.is_empty() {
            return;
        }
        let high = self.rows.height / rows as f32;
        let l = crate::locale::current();
        let regular = (a.copy, FontWeight::Regular);
        let (ink, muted) = (p.text.with_alpha(seen), p.muted.with_alpha(seen));
        let times: Vec<_> = rest.iter().take(rows).map(|m| l.minutes(m.start)).collect();
        let measure = |x: &str| font::measure_text(x, a.copy, regular.1).width.ceil() + 1.;
        let wide = times.iter().map(|x| measure(x)).fold(0., f32::max);
        let same = self.meeting().map(|m| (m.start, m.end));
        for (i, m) in rest.iter().take(rows).enumerate() {
            let row = Rect::new(
                self.rows.x,
                self.rows.y + high * i as f32,
                self.rows.width,
                high,
            );
            text(
                c,
                t,
                Rect { width: wide, ..row },
                &times[i],
                regular,
                muted,
                0.,
            );
            // What is not on a row is counted at the end of the last one.
            let left = rest.len() - rows;
            let note = if i + 1 == rows && left > 0 {
                (self.words.more)(left)
            } else if same.is_some_and(|(from, to)| m.start < to && from < m.end) {
                self.words.also.clone()
            } else {
                String::new()
            };
            let after = measure(&note);
            text(c, t, row, &note, regular, muted, 1.);
            let x = row.x + wide + s.s3;
            let name = Rect::new(x, row.y, (row.right() - after - s.s2 - x).max(0.), high);
            text(c, t, name, &m.title, regular, ink, 0.);
        }
    }
}

/// The way from here to the horizon.
struct Road {
    eye: Point,
    deep: f32,
    wide: f32,
}
impl Road {
    /// Minutes after which something looks half as large.
    const HALF: f32 = 46.;
    /// How large something looks that comes in so many minutes, where 1 is here.
    fn near(&self, ahead: f32) -> f32 {
        1. / (1. + ahead.max(-6.) / Self::HALF)
    }
    /// The point `x` of the way between the edges at -1 and 1.
    fn at(&self, x: f32, ahead: f32) -> Point {
        let near = self.near(ahead);
        Point::new(
            self.eye.x + x * self.wide * 0.5 * near,
            self.eye.y + self.deep * near,
        )
    }
}

/// The colors of the road and what is around it.
struct Land {
    above: Color,
    below: Color,
    sun: Color,
    hills: [Color; 2],
    grass: Color,
    leaf: Color,
    road: Color,
    line: Color,
    leg: Color,
    /// The signs of the next meeting and of the others, and the words on them.
    next: Color,
    later: Color,
    on: Color,
    /// Time to go.
    go: Color,
    shade: Color,
}
impl Land {
    fn new(state: &GlanceState, minute: f32, t: &Theme) -> Self {
        let dark = t.mode == ThemeMode::Dark;
        let tone = |hue: f32, light: f32, chroma: f32| {
            state.tint(Color::from_oklch(Oklch::new(light, chroma, hue)), t)
        };
        let hue = |i: usize| data_color(t, i).to_oklch().h;
        let (blue, green, sign) = (hue(0), hue(5), hue(6));
        // The sky is warm when the sun is low.
        let low = |at: f32| 1. - ((minute - at).abs() / 150.).min(1.);
        let warmth = smooth(low(405.).max(low(1140.)));
        let pick = |on_dark: Color, on_light: Color| if dark { on_dark } else { on_light };
        let above = pick(tone(blue, 0.24, 0.06), tone(blue, 0.84, 0.075));
        let dusk = pick(tone(320., 0.24, 0.07), tone(300., 0.84, 0.06));
        let clear = pick(tone(blue, 0.42, 0.075), tone(blue, 0.95, 0.03));
        let glow = pick(tone(35., 0.48, 0.09), tone(60., 0.92, 0.07));
        let below = clear.mix(glow, warmth);
        Self {
            above: above.mix(dusk, warmth),
            below,
            sun: state
                .tint(warm(t, 0.05), t)
                .mix(paper(t), if dark { 0.1 } else { 0.35 }),
            hills: [
                pick(tone(green, 0.36, 0.045), tone(green, 0.84, 0.065)).mix(below, 0.4),
                pick(tone(green, 0.33, 0.055), tone(green, 0.78, 0.09)).mix(below, 0.12),
            ],
            grass: pick(tone(green, 0.31, 0.05), tone(green, 0.82, 0.12)),
            leaf: pick(tone(green, 0.48, 0.085), tone(green, 0.6, 0.12)),
            road: pick(tone(blue, 0.2, 0.012), tone(blue, 0.52, 0.015)),
            line: pick(tone(blue, 0.62, 0.01), tone(blue, 0.98, 0.005)),
            leg: pick(tone(blue, 0.5, 0.012), tone(blue, 0.68, 0.012)),
            next: tone(sign, if dark { 0.54 } else { 0.5 }, 0.19),
            later: pick(tone(blue, 0.44, 0.045), tone(blue, 0.56, 0.05)),
            on: paper(t),
            go: state.tint(warm(t, 0.25), t),
            shade: t.palette.neutral_scale.step(if dark { 1 } else { 12 }),
        }
    }
}

impl Widget for NextMeeting {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.card.bounds().is_empty() {
            self.at.snap_to(self.now as f32);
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
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card.paint_picture(c, picture, None, t, |c, r| {
            self.paint_scene(c, r, t);
            if self.card.size() == GlanceSize::Large {
                let (s, a) = (t.spacing, t.type_scale);
                let ink = state.ink(t).with_alpha(seen);
                let high = font::line_height(a.display);
                let row = Rect::new(r.x + s.s2, r.y + s.s2, r.width - s.s4, high);
                text(
                    c,
                    t,
                    row,
                    &self.value(),
                    (a.display, FontWeight::SemiBold),
                    ink,
                    0.,
                );
                let news = self.meeting().filter(|m| self.news(m) != m.location);
                if let Some(m) = news.filter(|_| state.is_live()) {
                    let news = self.news(m);
                    if news != Self::span(m) {
                        let row =
                            Rect::new(row.x, row.bottom(), row.width, font::line_height(a.copy));
                        text(c, t, row, &news, (a.copy, FontWeight::Medium), ink, 0.);
                    }
                }
            }
        });
        self.paint_words(c, t, seen);
        let Some((action, name)) = self.go() else {
            c.pop_clip();
            return;
        };
        let look = self.controls.look(self.id, GO, ctx);
        let live = self.usable();
        let tone = (self.presses() && live).then(|| {
            let mut color = data_color(t, 6).to_oklch();
            color.l = if t.mode == ThemeMode::Dark { 0.72 } else { 0.5 };
            state.tint(Color::from_oklch(color), t)
        });
        let place = self.card.drawn(BUTTON);
        if self.card.size() == GlanceSize::Small {
            sign_disc(c, place, look, tone, live, t, |c, r, ink| {
                let width = t.input_border_width();
                match action {
                    MeetingAction::Join(_) => draw_sign(c, r, Sign::Camera, width, ink),
                    MeetingAction::Route(_) => draw_icon(c, r, IconName::Forward, width, ink),
                }
            });
        } else {
            word_button(c, place, (None, name), (look, tone), live, t, seen);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || (self.card.state().is_live() && self.meeting().is_some())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let into = (self.now.fract() * 60_000.) as f32;
        (!self.moves()).then_some((60_000. - into).max(1.))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            if self.card.state().is_live() {
                self.now += f64::from(dt_ms.max(0.)) / 60_000.;
            }
        }
        response = response.merge(tick(&mut self.at, self.now.floor() as f32, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl NextMeeting {
    fn moves(&self) -> bool {
        self.card.is_moving() || self.at.value() != self.now.floor() as f32
    }
}
