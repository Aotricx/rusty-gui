//! The day of a baby or a pet: when it slept, ate and was out, and one tap for what happens now.
use super::daily_parts::{DAY, around, label, minutes, time};
use super::home_parts::{
    Act, Controls, DETAIL, Deed, Look, PICTURE, Story, Told, Wants, card_access, card_methods,
    text, tick, timed_line, well,
};
use super::live_parts::{Beat, Field, Tones, choice_place, eases, is_small, live_card};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::widgets::reading_size;
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};

/// The picture of a [`CareKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CareSign {
    /// A bottle with a teat.
    Bottle,
    /// A bowl of food.
    Bowl,
    /// The moon.
    Sleep,
    /// A diaper.
    Diaper,
    /// A paw.
    Paw,
    /// A drop of water.
    Drop,
}
impl CareSign {
    /// Closed shapes on a field of 24 by 24.
    const fn path(self) -> &'static str {
        match self {
            Self::Bottle => {
                "M10.4 4.6L10.7 2.9C10.9 1.5 13.1 1.5 13.3 2.9L13.6 4.6ZM8.2 5.6H15.8V7.8H8.2Z\
                 M8 9H16C17 10.3 17.2 11.2 17.2 12.6V19.8A2.2 2.2 0 0 1 15 22H9A2.2 2.2 0 0 1 \
                 6.8 19.8V12.6C6.8 11.2 7 10.3 8 9Z"
            }
            Self::Bowl => {
                "M3 11.4H21L18.8 18.6A2 2 0 0 1 16.9 20H7.1A2 2 0 0 1 5.2 18.6ZM5.8 10.2C6.4 \
                 7.4 9 6 12 6C15 6 17.6 7.4 18.2 10.2Z"
            }
            Self::Sleep => "M20 14.4A8.4 8.4 0 1 1 9.6 4A6.8 6.8 0 0 0 20 14.4Z",
            Self::Diaper => {
                "M4 5.4H20A1.4 1.4 0 0 1 21.4 6.8V11.6C18.2 12 16.7 14.4 16.3 17.6A1.6 1.6 0 0 1 \
                 14.7 19H9.3A1.6 1.6 0 0 1 7.7 17.6C7.3 14.4 5.8 12 2.6 11.6V6.8A1.4 1.4 0 0 1 4 5.4Z"
            }
            Self::Paw => {
                "M12 11.6C15 11.6 18 15 17.5 17.9C17 20.4 14.4 19.9 12 19.9C9.6 19.9 7 20.4 6.5 \
                 17.9C6 15 9 11.6 12 11.6ZM11.1 6.9A2 2.7 0 1 1 7.1 6.9A2 2.7 0 1 1 11.1 6.9Z\
                 M16.9 6.9A2 2.7 0 1 1 12.9 6.9A2 2.7 0 1 1 16.9 6.9ZM6.5 11.8A1.8 2.3 0 1 1 2.9 \
                 11.8A1.8 2.3 0 1 1 6.5 11.8ZM21.1 11.8A1.8 2.3 0 1 1 17.5 11.8A1.8 2.3 0 1 1 \
                 21.1 11.8Z"
            }
            Self::Drop => {
                "M12 3C15.5 7.4 18.5 11 18.5 14.6A6.5 6.5 0 0 1 5.5 14.6C5.5 11 8.5 7.4 12 3Z"
            }
        }
    }
    fn paint(self, c: &mut Canvas<'_>, r: Rect, ink: Color) {
        let mut f = Field::new(c, r, 24.);
        f.o.x = r.x;
        f.fill(self.path(), ink);
    }
}

/// Something that happens again and again in a [`CareDay`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CareKind {
    /// What it is called: "Bottle".
    pub name: String,
    /// Its picture.
    pub sign: CareSign,
    /// The number of its color among the data colors of the theme.
    pub color: usize,
    /// Whether it begins and ends, such as sleep. Everything else is a moment.
    pub lasts: bool,
}
impl CareKind {
    /// Something that happens in a moment.
    pub fn new(name: impl Into<String>, sign: CareSign, color: usize) -> Self {
        Self {
            name: name.into(),
            sign,
            color,
            lasts: false,
        }
    }
    /// It begins and ends.
    #[must_use]
    pub fn lasting(mut self) -> Self {
        self.lasts = true;
        self
    }
}

/// One entry of a [`CareDay`]. Minutes count from the midnight before now; what was yesterday is
/// below 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CareEntry {
    /// The number of its [`CareKind`].
    pub kind: usize,
    /// When it was, or began.
    pub from: i32,
    /// When it ended. `None` for a moment, and for what still goes on.
    pub to: Option<i32>,
}
impl CareEntry {
    /// A moment, or something that still goes on.
    #[must_use]
    pub fn at(kind: usize, minute: i32) -> Self {
        Self {
            kind,
            from: minute,
            to: None,
        }
    }
    /// Something that began and ended.
    #[must_use]
    pub fn between(kind: usize, from: i32, to: i32) -> Self {
        Self {
            kind,
            from,
            to: Some(to.max(from)),
        }
    }
}

/// What a person tapped in a [`CareDay`], with the number of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CareEvent {
    /// It happened now.
    Now(usize),
    /// It began now.
    Began(usize),
    /// It ended now.
    Ended(usize),
}

/// The words of a [`CareDay`].
#[derive(Clone, Debug)]
pub struct CareWords {
    /// How long ago the last one was: "2 h ago".
    pub ago: fn(u32) -> String,
    /// Something goes on, with its name and its length.
    pub going: fn(&str, &str) -> String,
    /// Before the first entry.
    pub empty: String,
}
impl Default for CareWords {
    fn default() -> Self {
        Self {
            ago: |m| match m {
                0 => "now".into(),
                m => format!("{} ago", minutes(m)),
            },
            going: |name, long| format!("{name} for {long}"),
            empty: "Nothing yet".into(),
        }
    }
}

/// The last 24 hours of a baby or a pet, in one lane for each thing that matters. One tap writes
/// down what happens now.
///
/// ```
/// use rusty_gui::{CareDay, CareEntry, CareEvent, CareKind, CareSign};
/// let mut day = CareDay::new("Mia", [
///     CareKind::new("Sleep", CareSign::Sleep, 6).lasting(),
///     CareKind::new("Bottle", CareSign::Bottle, 0),
/// ])
/// .with_now(14 * 60 + 20)
/// .with_entries([CareEntry::between(0, -120, 6 * 60), CareEntry::at(1, 13 * 60)]);
/// for event in day.take_events() {
///     if let CareEvent::Began(kind) = event {
///         println!("{kind} began");
///     }
/// }
/// ```
#[derive(Debug)]
pub struct CareDay {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The end of the lanes: a new entry grows in.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    kinds: Vec<CareKind>,
    entries: Vec<CareEntry>,
    now: i32,
    events: Vec<CareEvent>,
    words: CareWords,
    places: Story,
}
const KINDS: usize = 20;
/// Kinds that have room.
const MOST: usize = 4;
const HOURS: i32 = DAY as i32;

impl CareDay {
    const EASES: usize = 1;
    /// A name, and up to four kinds.
    pub fn new(name: impl Into<String>, kinds: impl IntoIterator<Item = CareKind>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            kinds: kinds.into_iter().take(MOST).collect(),
            entries: Vec::new(),
            now: 0,
            events: Vec::new(),
            words: CareWords::default(),
            places: Story::default(),
        }
    }
    /// The minute of the day.
    #[must_use]
    pub fn with_now(mut self, minute: i32) -> Self {
        self.set_now(minute);
        self
    }
    /// What happened.
    #[must_use]
    pub fn with_entries(mut self, entries: impl IntoIterator<Item = CareEntry>) -> Self {
        self.set_entries(entries);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: CareWords) -> Self {
        self.words = words;
        self
    }
    /// The minute of the day. Call it once a minute.
    pub fn set_now(&mut self, minute: i32) {
        self.now = minute;
    }
    /// Other entries, in any order.
    pub fn set_entries(&mut self, entries: impl IntoIterator<Item = CareEntry>) {
        self.entries = entries.into_iter().collect();
        self.entries.sort_by_key(|e| e.from);
    }
    /// The entries, the oldest first.
    #[must_use]
    pub fn entries(&self) -> &[CareEntry] {
        &self.entries
    }
    /// Writes down what happens now, as a tap does.
    pub fn log(&mut self, kind: usize) {
        let Some(one) = self.kinds.get(kind) else {
            return;
        };
        let (lasts, now) = (one.lasts, self.now);
        let event = match self.going(kind) {
            Some(i) => {
                self.entries[i].to = Some(now.max(self.entries[i].from));
                CareEvent::Ended(kind)
            }
            None => {
                self.entries.push(CareEntry::at(kind, now));
                if lasts {
                    CareEvent::Began(kind)
                } else {
                    CareEvent::Now(kind)
                }
            }
        };
        self.events.push(event);
    }
    /// What a person tapped since the last call.
    pub fn take_events(&mut self) -> Vec<CareEvent> {
        std::mem::take(&mut self.events)
    }
    card_methods!();

    /// The entry of a kind that still goes on.
    fn going(&self, kind: usize) -> Option<usize> {
        let open = |e: &CareEntry| e.kind == kind && e.to.is_none();
        let lasts = self.kinds.get(kind).is_some_and(|k| k.lasts);
        self.entries.iter().rposition(open).filter(|_| lasts)
    }
    /// Minutes since the last one of a kind.
    fn since(&self, kind: usize) -> Option<u32> {
        let last = self.entries.iter().rev().find(|e| e.kind == kind)?;
        Some(
            (self.now - last.to.unwrap_or(last.from))
                .max(0)
                .unsigned_abs(),
        )
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.entries.len() as f32]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        self.headline()
            .map_or(String::new(), |(k, _)| self.kinds[k].name.clone())
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(key) = act {
            self.log(key - KINDS);
        }
    }
    /// What goes on, or else what was last, with its minutes.
    fn headline(&self) -> Option<(usize, u32)> {
        let on = (0..self.kinds.len()).find_map(|k| self.going(k).map(|i| (k, i)));
        if let Some((k, i)) = on {
            return Some((k, (self.now - self.entries[i].from).max(0).unsigned_abs()));
        }
        let last = |k: usize| self.since(k).map(|m| (k, m));
        (0..self.kinds.len())
            .filter_map(last)
            .min_by_key(|(_, m)| *m)
    }
    /// The headline in one line.
    fn line(&self) -> String {
        match self.headline().filter(|_| self.known()) {
            None => self.words.empty.clone(),
            Some((k, m)) if self.going(k).is_some() => {
                (self.words.going)(&self.kinds[k].name, &minutes(m))
            }
            Some((k, m)) => format!("{}  ·  {}", self.kinds[k].name, (self.words.ago)(m)),
        }
    }
    fn summary(&self) -> String {
        super::spoken([self.name.as_str(), &self.line()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let a = t.type_scale;
        let words = font::line_height(a.label) + font::line_height(a.meta);
        let bar = t.spacing.s5 + words + t.spacing.s5;
        let wants = Wants {
            bar: bar.max(ctx.control_height()).ceil(),
            ..Wants::default()
        };
        self.places = Story::timed(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        if self.places.bar.is_empty() {
            return;
        }
        let usable = self.usable();
        for (i, kind) in self.kinds.iter().enumerate() {
            let place = choice_place(self.places.bar, self.kinds.len(), i, t);
            let deed = if kind.lasts {
                Deed::Toggle(self.going(i).is_some())
            } else {
                Deed::Press
            };
            self.controls
                .add(KINDS + i, place, &kind.name, deed, usable);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_lanes(c, self.card.drawn(PICTURE), t, seen);
        let head = self.headline().filter(|_| self.known());
        let on = head.is_some_and(|(k, _)| self.going(k).is_some());
        let value = head.map_or("–".into(), |(_, m)| minutes(m));
        let name = head.map_or(&self.name, |(k, _)| &self.kinds[k].name);
        let mut told = Told {
            name: self.name.clone(),
            value,
            short: name.clone(),
            more: String::new(),
            detail: self.words.empty.clone(),
        };
        if let (GlanceSize::Large, Some((_, m))) = (self.card.size(), head) {
            let width = self.card.drawn(DETAIL).width;
            let size = t.type_scale.meta;
            told.detail = if on {
                timed_line(name, &told.value, size, width, |n| {
                    (self.words.going)(n, &told.value)
                })
            } else {
                let ago = (self.words.ago)(m);
                timed_line(name, &ago, size, width, |n| format!("{n}  ·  {ago}"))
            };
        }
        if let (GlanceSize::Medium, Some((shown, minutes))) = (self.card.size(), head) {
            told.name.clone_from(name);
            if !on {
                told.value = (self.words.ago)(minutes);
            }
            // The next thing that somebody may ask for.
            let other = (0..self.kinds.len()).filter(|k| *k != shown);
            let other = other.filter_map(|k| self.since(k).map(|m| (k, m)));
            if let Some((k, m)) = other.min_by_key(|(_, m)| *m) {
                let mut ago = (self.words.ago)(m);
                let width = self.places.more.width;
                let size = crate::TypeScale::default().meta;
                let name = &self.kinds[k].name;
                let full = format!("{name} {ago}");
                if font::measure_text(&full, size, FontWeight::Regular).width > width {
                    ago = compact_minutes(m);
                }
                told.more = timed_line(name, &ago, size, width, |n| format!("{n} {ago}"));
            }
        }
        self.places.paint(c, &self.card, &told, t, seen);
        for i in 0..self.kinds.len() {
            if self.controls.has(KINDS + i) {
                let look = self.controls.look(self.id, KINDS + i, ctx);
                self.paint_key(c, i, look, t, seen);
            }
        }
    }
    /// A big button: the sign, the name, and how long ago it was.
    fn paint_key(&self, c: &mut Canvas<'_>, i: usize, look: Look, t: &Theme, seen: f32) {
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let r = self.controls.rect(KINDS + i);
        let round = CornerRadii::all(t.radii.control());
        let kind = &self.kinds[i];
        let tone = self.card.state().tint(data_color(t, kind.color), t);
        let on = self.going(i).is_some() && self.known();
        let ground = well(t).mix(tone, if on { 0.3 } else { 0. });
        let fill = match look {
            Look { press: true, .. } => ground.mix(tone, 0.34),
            Look { hover: true, .. } => ground.mix(tone, 0.14),
            _ => ground,
        };
        c.fill_rounded_rect(r, round, fill.with_alpha(seen));
        if on {
            c.stroke_rounded_rect(r, round, t.input_border_width(), tone.with_alpha(seen));
        }
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        let (name, small) = (font::line_height(a.label), font::line_height(a.meta));
        let sign = s.s5;
        let mut y = r.y + (r.height - sign - s.s1 - name - small) * 0.5;
        let place = Rect::new(r.center().x - sign * 0.5, y, sign, sign);
        kind.sign.paint(c, place, tone.with_alpha(seen));
        y += sign + s.s1;
        let line = Rect::new(r.x, y, r.width, name);
        let ink = p.text.with_alpha(seen);
        // One size for all names, small enough for the longest.
        let sizes = self.kinds.iter().map(|k| {
            let name = crate::untrusted::display_text(&k.name);
            reading_size(&name, a.label, FontWeight::Medium, r.width)
        });
        let size = sizes.fold(a.label, f32::min);
        text(c, t, line, &kind.name, (size, FontWeight::Medium), ink, 0.5);
        let since = match self.going(i) {
            _ if !self.known() => None,
            Some(e) => Some((self.now - self.entries[e].from).max(0).unsigned_abs()),
            None => self.since(i),
        };
        let mut words = since.map_or_else(|| "–".into(), minutes);
        let weight = FontWeight::Regular;
        if let Some(m) = since {
            if m >= 60 && font::measure_text(&words, a.meta, weight).width > r.width {
                words = compact_minutes(m);
            }
        }
        let line = Rect::new(r.x, y + name, r.width, small);
        let quiet = p.muted.with_alpha(seen);
        let size = reading_size(&words, a.meta, weight, r.width);
        text(c, t, line, &words, (size, weight), quiet, 0.5);
    }

    fn paint_lanes(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let count = self.kinds.len().max(1) as f32;
        let (foot, left) = match (small, large) {
            (true, _) => (0., 0.),
            (_, true) => (s.s6, s.s8 + s.s1),
            _ => (s.s5, 0.),
        };
        let air = if large { s.s3 } else { s.s2 };
        let area = Rect::new(
            r.x + left,
            r.y + air,
            r.width - left - if small { 0. } else { s.s2 },
            r.height - air - foot,
        );
        let gap = if large { s.s2 } else { s.s1_5 };
        let step = (area.height + gap) / count;
        let high = (step - gap).min(if large { 38. } else { 26. });
        let from = self.now - HOURS;
        let x = |minute: i32| {
            let k = (minute - from).clamp(0, HOURS) as f32 / HOURS as f32;
            area.x + area.width * k
        };
        let round = CornerRadii::all(high * 0.32);
        for (i, kind) in self.kinds.iter().enumerate() {
            let y = area.y + step * i as f32 + (step - gap - high) * 0.5;
            let lane = Rect::new(area.x, y, area.width, high);
            let tone = ink.state.tint(data_color(t, kind.color), t);
            let soft = p.surface.mix(tone, if ink.dark { 0.14 } else { 0.1 });
            c.fill_rounded_rect(lane, round, soft);
            if large {
                let side = s.s6.min(step);
                let o = Point::new(r.x + left * 0.5 - s.s0_5, lane.center().y);
                kind.sign.paint(c, around(o, side), tone);
            }
        }
        // Night, and a line for every quarter of the day.
        let line = p.text.with_alpha(0.1);
        let now = (large && self.known()).then(|| time(self.now.rem_euclid(HOURS) as u16));
        let size = t.type_scale.meta.min(foot);
        let right = now.as_ref().map_or(area.right(), |words| {
            area.right() - font::measure_text(words, size, FontWeight::SemiBold).width - s.s2
        });
        let mut next = area.x;
        let first = from.div_euclid(360) + 1;
        for quarter in first..first + 4 {
            let at = x(quarter * 360);
            let place = Rect::new(at - 0.5, area.y, 1., area.height);
            c.fill_rect(place, line);
            if !small && at > area.x + s.s4 && at < area.right() - s.s4 {
                let hour = (quarter.rem_euclid(4) * 6) as u8;
                let words = crate::locale::current().hour(hour);
                let o = Point::new(at, r.bottom() - foot * 0.5);
                let font = (size, FontWeight::Regular);
                let half = font::measure_text(&words, font.0, font.1).width * 0.5;
                if at - half >= next && at + half <= right {
                    label(c, o, &words, font, p.muted.with_alpha(seen));
                    next = at + half + s.s2;
                }
            }
        }
        if !self.known() {
            return;
        }
        let grown = self.now()[0];
        for (n, entry) in self.entries.iter().enumerate() {
            let Some(kind) = self.kinds.get(entry.kind) else {
                continue;
            };
            let end = entry
                .to
                .unwrap_or(if kind.lasts { self.now } else { entry.from });
            if end < from || entry.from > self.now {
                continue;
            }
            let y = area.y + step * entry.kind as f32 + (step - gap - high) * 0.5;
            let tone = ink.state.tint(data_color(t, kind.color), t);
            let grow = (grown - n as f32).clamp(0., 1.);
            if kind.lasts {
                let (a, b) = (x(entry.from), x(end).max(x(entry.from) + 3.));
                let place = Rect::new(a, y, b - a, high);
                c.fill_rounded_rect(place, round, tone);
                let words = minutes((end - entry.from).max(0).unsigned_abs());
                let font = (t.type_scale.meta, FontWeight::SemiBold);
                let wide = font::measure_text(&words, font.0, font.1).width + s.s2;
                if large
                    && entry.from >= from
                    && wide < place.width
                    && high >= font::line_height(font.0)
                {
                    let ink = super::home_parts::ink_on(tone, t);
                    label(c, place.center(), &words, font, ink.with_alpha(seen));
                }
                if entry.to.is_none() {
                    // It goes on: a light at its end, inside of it.
                    let o = Point::new(b - high * 0.3, place.center().y);
                    if place.width > high * 0.6 {
                        c.fill_circle(o, high * 0.13, p.surface);
                    }
                }
            } else {
                let at = Point::new(x(entry.from), y + high * 0.5);
                let wide = (high * 0.3).clamp(5., 9.) * (0.4 + 0.6 * grow);
                let place = Rect::new(at.x - wide * 0.5, y, wide, high);
                let round = CornerRadii::all(wide * 0.5);
                c.fill_rounded_rect(place, round, tone);
            }
        }
        // The time of now, where the lanes end.
        if let Some(words) = now {
            let font = (t.type_scale.meta, FontWeight::SemiBold);
            let wide = font::measure_text(&words, font.0, font.1).width;
            let o = Point::new(area.right() - wide * 0.5, r.bottom() - foot * 0.5);
            label(c, o, &words, font, p.text.with_alpha(seen));
        }
    }
}
live_card!(CareDay);

fn compact_minutes(m: u32) -> String {
    format!("{}:{:02}", m / 60, m % 60)
}
