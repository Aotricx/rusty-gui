//! What to see in the sky tonight, and when: planets, the moon, and a station that passes.
use super::home_parts::{
    Act, Controls, DETAIL, Deed, PICTURE, Story, TITLE, Told, Wants, along, card_access,
    card_methods, smooth, text, tick, timed_line, word_button,
};
use super::live_parts::{
    Beat, Field, Tones, choice_height, eases, is_small, live_card, part, title_button,
};
use super::time_parts::{chance, fade, slider};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};
use std::f32::consts::{PI, TAU};

/// Something to see in the sky.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SkyKind {
    /// A planet, which shines without a twinkle.
    #[default]
    Planet,
    /// A planet with a ring.
    Ringed,
    /// A reddish planet or star.
    Red,
    /// A star, a cluster or a galaxy.
    Star,
    /// The moon. The part of it that is lit, from 0 to 1, below zero when it gets less.
    Moon(f32),
    /// A station or a satellite that crosses the sky within minutes.
    Station,
}

/// One thing in the sky: when it comes, when it goes and how high it gets.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyObject {
    kind: SkyKind,
    name: String,
    from: u16,
    to: u16,
    height: f32,
    note: String,
}
impl SkyObject {
    /// Its name and the minutes of the day at which it rises and sets. It may be up before dusk
    /// and after dawn.
    pub fn new(kind: SkyKind, name: impl Into<String>, from: u16, to: u16) -> Self {
        Self {
            kind,
            name: name.into(),
            from: from % DAY,
            to: to % DAY,
            height: 45.,
            note: String::new(),
        }
    }
    /// How high it gets, in degrees from 0 at the horizon to 90 overhead.
    #[must_use]
    pub fn with_height(mut self, degrees: f32) -> Self {
        self.height = part(degrees / 90.) * 90.;
        self
    }
    /// Where to look, in your words: "West to south".
    #[must_use]
    pub fn with_note(mut self, words: impl Into<String>) -> Self {
        self.note = words.into();
        self
    }
    fn passes(&self) -> bool {
        self.kind == SkyKind::Station
    }
}
const DAY: u16 = 1440;

/// The words of a [`SkyTonight`].
#[derive(Clone, Debug)]
pub struct SkyWords {
    /// The title: "Tonight".
    pub tonight: String,
    /// The slider: "Time".
    pub time: String,
    /// What is up at the moment, from its names.
    pub up: fn(&[&str]) -> String,
    /// Before a time: "Rises", "Passes", "Dark from".
    pub signs: [String; 3],
    /// In place of the time while something passes: "Now".
    pub now: String,
    /// Below the facts: the moon, the clouds and the dawn.
    pub facts: [String; 3],
}
impl Default for SkyWords {
    fn default() -> Self {
        Self {
            tonight: "Tonight".into(),
            time: "Time".into(),
            up: |names| match names {
                [] => "Only stars".into(),
                [one] => format!("{one} is up"),
                [all @ .., last] => format!("{} and {last} are up", all.join(", ")),
            },
            signs: ["Rises", "Passes", "Dark from"].map(Into::into),
            now: "Now".into(),
            facts: ["Moon", "Clouds", "Dawn"].map(Into::into),
        }
    }
}

/// The sky of one night over your hills. Go along the time, and everything travels with it.
///
/// ```
/// use rusty_gui::{SkyKind, SkyObject, SkyTonight};
/// let mut sky = SkyTonight::new(17 * 60 + 30, 6 * 60 + 40, [
///     SkyObject::new(SkyKind::Planet, "Jupiter", 16 * 60, 5 * 60).with_height(62.),
///     SkyObject::new(SkyKind::Station, "Space station", 21 * 60 + 42, 21 * 60 + 47)
///         .with_note("West to north"),
/// ])
/// .with_now(21 * 60);
/// assert_eq!(sky.next(), Some(("Space station", 1302)));
/// sky.set_now(21 * 60 + 44);
/// ```
#[derive(Debug)]
pub struct SkyTonight {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// Minutes since dusk that the picture shows.
    ease: [Animated<f32>; Self::EASES],
    dusk: u16,
    dawn: u16,
    objects: Vec<SkyObject>,
    now: u16,
    clouds: Option<f32>,
    looked: Option<f32>,
    words: SkyWords,
    places: Story,
}
const TIME: usize = 10;
const BACK: usize = 11;

impl SkyTonight {
    const EASES: usize = 1;
    /// The minutes of the day at which the sun sets and rises, and what there is to see.
    pub fn new(dusk: u16, dawn: u16, objects: impl IntoIterator<Item = SkyObject>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            dusk: dusk % DAY,
            dawn: dawn % DAY,
            objects: objects.into_iter().collect(),
            now: dusk % DAY,
            clouds: None,
            looked: None,
            words: SkyWords::default(),
            places: Story::default(),
        }
    }
    /// The minute of the day it is now.
    #[must_use]
    pub fn with_now(mut self, minute: u16) -> Self {
        self.set_now(minute);
        self
    }
    /// The part of the sky that clouds cover, from 0 to 1.
    #[must_use]
    pub fn with_clouds(mut self, cover: f32) -> Self {
        self.set_clouds(Some(cover));
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: SkyWords) -> Self {
        self.words = words;
        self
    }
    /// The minute of the day it is now.
    pub fn set_now(&mut self, minute: u16) {
        self.now = minute % DAY;
    }
    /// The part of the sky that clouds cover, or `None` when nobody knows.
    pub fn set_clouds(&mut self, cover: Option<f32>) {
        self.clouds = cover.map(part);
    }
    /// What there is to see.
    pub fn set_objects(&mut self, objects: impl IntoIterator<Item = SkyObject>) {
        self.objects = objects.into_iter().collect();
    }
    /// The next thing that rises or passes, with the minute of the day.
    #[must_use]
    pub fn next(&self) -> Option<(&str, u16)> {
        let i = self.coming(self.since(self.now) as f32)?;
        Some((self.objects[i].name.as_str(), self.objects[i].from))
    }
    /// The minute of the day a person looks at, while they go through the night.
    #[must_use]
    pub fn looked_at(&self) -> Option<u16> {
        self.looked.map(|m| self.clock(m))
    }
    card_methods!();

    /// Minutes since dusk. By day it is a time before dusk.
    fn since(&self, minute: u16) -> i32 {
        let after = i32::from((minute + DAY - self.dusk) % DAY);
        // The day belongs to the night that comes.
        if after > (self.night() as i32 + i32::from(DAY)) / 2 {
            after - i32::from(DAY)
        } else {
            after
        }
    }
    fn night(&self) -> f32 {
        f32::from((self.dawn + DAY - self.dusk) % DAY).max(60.)
    }
    fn clock(&self, since: f32) -> u16 {
        (i32::from(self.dusk) + since.round() as i32).rem_euclid(i32::from(DAY)) as u16
    }
    /// When it comes and goes, in minutes since dusk.
    fn stay(&self, o: &SkyObject) -> [f32; 2] {
        let to = f32::from((o.to + DAY - self.dusk) % DAY);
        let long = f32::from((o.to + DAY - o.from) % DAY).max(1.);
        let to = if to <= 0. { f32::from(DAY) } else { to };
        [to - long, to]
    }
    fn coming(&self, at: f32) -> Option<usize> {
        let night = self.night();
        let when = |i: &usize| self.stay(&self.objects[*i])[0];
        let will = |i: &usize| when(i) > at && when(i) < night;
        let all = 0..self.objects.len();
        // One that passes is the rarest, so it is named until it is gone.
        let passes = all.clone().filter(|i| {
            let o = &self.objects[*i];
            o.passes() && self.stay(o)[1] > at && when(i) < night
        });
        let soonest =
            |list: &mut dyn Iterator<Item = usize>| list.min_by(|a, b| when(a).total_cmp(&when(b)));
        soonest(&mut passes.into_iter()).or_else(|| soonest(&mut all.filter(will)))
    }
    fn is_up(&self, i: usize, at: f32) -> bool {
        let [from, to] = self.stay(&self.objects[i]);
        (from..=to).contains(&at)
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    /// The time of the picture: what a person looks at, or now.
    fn target(&self) -> f32 {
        let now = self.since(self.now) as f32;
        self.looked.unwrap_or(now).clamp(-90., self.night() + 60.)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.target()]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn act(&mut self, act: Act) {
        let night = self.night();
        let now = (self.since(self.now) as f32).clamp(0., night);
        let at = self.looked.unwrap_or(now);
        let look = |m: f32| Some(m.clamp(0., night));
        self.looked = match act {
            Act::Drag(_, pos) => look(along(self.controls.rect(TIME), pos.x) as f32 * night),
            Act::Drop(_) => self.looked,
            Act::Undo(_) => None,
            Act::Step(_, by) => look(at + by as f32 * 10.),
            Act::End(_, last) => look(if last { night } else { 0. }),
            Act::Set(_, value) => look(value as f32),
            Act::Press(_) => None,
        };
        // Back at the present it goes on with the clock.
        if self.looked.is_some_and(|m| (m - now).abs() < 4.) {
            self.looked = None;
        }
    }
    fn time(&self, minute: u16) -> String {
        crate::locale::current().minutes(minute)
    }
    /// What matters next at a time: a sign, a time, a name and where to look.
    fn news(&self, at: f32) -> [String; 4] {
        let [rises, passes, dark] = &self.words.signs;
        if at < 0. {
            let time = self.time(self.dusk);
            return [dark.clone(), time, String::new(), String::new()];
        }
        let Some(o) = self.coming(at).map(|i| &self.objects[i]) else {
            return Default::default();
        };
        let sign = if o.passes() { passes } else { rises };
        let time = if self.stay(o)[0] <= at {
            self.words.now.clone()
        } else {
            self.time(o.from)
        };
        [sign.clone(), time, o.name.clone(), o.note.clone()]
    }
    fn up(&self, at: f32) -> String {
        let seen = |i: &usize| self.is_up(*i, at);
        let all = (0..self.objects.len()).filter(seen);
        let names: Vec<_> = all.map(|i| self.objects[i].name.as_str()).collect();
        (self.words.up)(&names)
    }
    fn aloud(&self) -> String {
        String::new()
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.words.tonight.clone();
        }
        let at = self.target();
        let [sign, time, name, note] = self.news(at);
        let next = format!("{name} {sign} {time}");
        super::spoken([
            self.words.tonight.as_str(),
            &self.up(at),
            next.trim(),
            &note,
        ])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: choice_height(ctx),
            beside: None,
            small_button: false,
        };
        self.places = Story::timed(&mut self.card, r, ctx, wants, true);
        self.controls.start();
        let bar = self.places.bar;
        if !bar.is_empty() {
            let at = self.target().clamp(0., self.night());
            let said = self.time(self.clock(at));
            let range = [at, 0., self.night(), 10.].map(f64::from);
            let on = self.known();
            self.controls
                .add(TIME, bar, &self.words.time, Deed::Turn(range, said), on);
            if self.looked.is_some() && on {
                let place = self.back(ctx.theme);
                let more = ((ctx.control_height() - place.height) * 0.5).max(0.);
                self.controls
                    .add(BACK, place.inflate(more), &self.words.now, Deed::Press, on);
            }
        }
    }
    /// The button that leads back to now.
    fn back(&self, t: &Theme) -> Rect {
        title_button(&self.places, &self.words.now, t)
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let a = self.places.sizes(t);
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t, seen));
        let at = self.target();
        let known = self.known();
        let [sign, time, name, note] = if known {
            self.news(at)
        } else {
            Default::default()
        };
        let up = if known { self.up(at) } else { String::new() };
        let large = self.card.size() == GlanceSize::Large;
        let width = self.card.drawn(DETAIL).width;
        let told = Told {
            name: match () {
                () if large && known => String::new(),
                () if large => self.words.tonight.clone(),
                () if name.is_empty() => sign.clone(),
                () => name.clone(),
            },
            value: match () {
                () if !known => "–".into(),
                () if time.is_empty() => self.words.tonight.clone(),
                () => time.clone(),
            },
            short: match () {
                () if time.is_empty() => up.clone(),
                () if name.is_empty() => sign.clone(),
                () => name.clone(),
            },
            more: if time.is_empty() {
                up.clone()
            } else {
                note.clone()
            },
            // The picture shows what is up. This line says what comes.
            detail: match () {
                () if time.is_empty() => up,
                () if name.is_empty() => {
                    timed_line(&sign, &time, a.meta, width, |n| format!("{n} {time}"))
                }
                () => timed_line(&name, &time, a.meta, width, |n| format!("{n}  ·  {time}")),
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        if !large {
            return;
        }
        // The time of the picture stands at the right of the title.
        if known {
            let mut title = self.card.drawn(TITLE);
            if self.controls.has(BACK) {
                let look = self.controls.look(self.id, BACK, ctx);
                let (place, words) = (self.back(t), (None, self.words.now.as_str()));
                word_button(c, place, words, (look, None), true, t, seen);
                title.width = place.x - t.spacing.s2 - title.x;
            }
            let shown = self.time(self.clock(at));
            let (ink, weight) = match self.looked {
                Some(_) => (t.palette.text, FontWeight::SemiBold),
                None => (t.palette.muted, FontWeight::Regular),
            };
            let size = crate::widgets::reading_size(&shown, a.heading, weight, title.width);
            let wide = font::measure_text(&shown, size, weight).width.ceil();
            text(
                c,
                t,
                title,
                &shown,
                (size, weight),
                ink.with_alpha(seen),
                1.,
            );
            title.width -= wide + t.spacing.s2;
            let name = &self.words.tonight;
            let weight = FontWeight::SemiBold;
            let size = crate::widgets::reading_size(name, a.heading, weight, title.width);
            text(c, t, title, name, (size, weight), t.palette.text, 0.);
        }
        let [moon_word, clouds_word, dawn_word] = &self.words.facts;
        let mut facts = Vec::new();
        if known {
            let moon = self.objects.iter().find_map(|o| match o.kind {
                SkyKind::Moon(lit) => Some(part(lit.abs())),
                _ => None,
            });
            if let Some(lit) = moon {
                facts.push((format!("{:.0} %", lit * 100.), moon_word.as_str()));
            }
            if let Some(cover) = self.clouds {
                facts.push((format!("{:.0} %", cover * 100.), clouds_word.as_str()));
            }
            facts.push((self.time(self.dawn), dawn_word.as_str()));
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        self.paint_time(c, ctx, seen);
    }
    /// The night as a line, with a mark for all that comes.
    fn paint_time(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let bar = self.places.bar;
        if bar.is_empty() {
            return;
        }
        let t = ctx.theme;
        let night = self.night();
        let ink = Tones::new(t, &self.card);
        let at = (self.now()[0] / night).clamp(0., 1.);
        let look = self.controls.look(self.id, TIME, ctx);
        let tone = ink.of(6, [0.62, 0.7], 0.14);
        let at = if self.known() { at } else { 0. };
        let half = bar.height * 0.5;
        slider(c, bar, [0., at], (tone, self.known()), (look, seen), t);
        for (i, o) in self.objects.iter().enumerate() {
            let k = self.stay(o)[0] / night;
            if !self.known() || !(0.02..0.98).contains(&k) {
                continue;
            }
            let x = bar.x + half + (bar.width - half * 2.) * k;
            let color = self.color(i, &ink, false).with_alpha(seen);
            c.fill_circle(Point::new(x, bar.y + half - 9.), 2.2, color);
        }
    }
    /// In the sky it is always night. A mark on the card has to be darker on a pale one.
    fn color(&self, i: usize, ink: &Tones<'_>, sky: bool) -> Color {
        let of = |index: usize, [pale, dark]: [f32; 2], chroma: f32| {
            ink.of(index, [if sky { dark } else { pale }, dark], chroma)
        };
        match self.objects[i].kind {
            SkyKind::Planet => of(1, [0.74, 0.86], 0.08),
            SkyKind::Ringed => of(3, [0.74, 0.86], 0.1),
            SkyKind::Red => of(7, [0.66, 0.74], 0.15),
            SkyKind::Star => of(0, [0.68, 0.86], 0.07),
            SkyKind::Moon(_) => of(3, [0.8, 0.94], 0.03),
            SkyKind::Station => of(2, [0.68, 0.86], 0.09),
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        // It is night in both themes, a little lighter on a pale card.
        let ink = Tones::new(t, &self.card);
        let [at] = self.now();
        let night = self.night();
        let clouds = self.clouds.unwrap_or(0.);
        // How dark it is, from 0 at dusk and dawn to 1.
        let dark = smooth((at + 25.) / 85.) * smooth((night - at + 25.) / 85.);
        let two = |light: f32, less: f32| [light, light - less];
        let deep = ink.of(0, two(0.24, 0.07), 0.07);
        let mid = ink.of(0, two(0.34, 0.09), 0.09);
        let low = ink.of(6, two(0.46, 0.12), 0.08);
        let day_top = ink.of(0, [0.5, 0.4], 0.11);
        let day_low = ink.of(1, [0.8, 0.7], 0.12);
        let sky = [
            (0., day_top.mix(deep, dark)),
            (0.5, day_top.mix(low, 0.4).mix(mid, dark)),
            (0.82, day_low.mix(low, dark)),
            (1., day_low.mix(low, 0.2).mix(low, dark)),
        ];
        fade(c, r, 0., &sky);
        let small = is_small(&self.card);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        // The band of the galaxy.
        let clear = dark * (1. - clouds * 0.9);
        let turn = at / f32::from(DAY) * TAU * 0.55;
        let haze = ink.of(6, [0.76, 0.7], 0.07);
        for i in 0..9 {
            let k = i as f32 / 8.;
            let x = half * (-1.1 + 2.1 * k) + 20. * turn;
            let y = 74. - 78. * k + (k * 9.).sin() * 5.;
            let size = 24. + 10. * chance(i, 5);
            f.light((x, y), [size, size * 0.72], haze, 0.2 * clear);
        }
        // Stars turn around the pole, high and a little to the left.
        let pole = (-half * 0.2, 6.);
        let star = ink.of(0, [0.95, 0.95], 0.02);
        for i in 0..150_u32 {
            let far = (4. + (half * 1.3 + 30.) * chance(i, 1).sqrt()) * 1.05;
            let angle = chance(i, 2) * TAU + turn;
            let (x, y) = (pole.0 + angle.cos() * far, pole.1 + angle.sin() * far);
            if x.abs() > half || !(0. ..86.).contains(&y) {
                continue;
            }
            let big = chance(i, 3).powi(5);
            // The air near the ground takes light away.
            let air = part((84. - y) / 26.);
            let strong = (0.28 + 0.72 * chance(i, 4)) * clear * air;
            f.dot(x, y, 0.32 + 0.6 * big, star.with_alpha(strong));
            if big > 0.62 {
                f.light((x, y), [4., 4.], star, 0.4 * strong);
            }
        }
        self.paint_objects(&mut f, half, [at, dark], &ink, seen);
        // Clouds from the side, as many as there are.
        if clouds > 0.02 && self.known() {
            let puff = ink.of(0, [0.62, 0.42], 0.025);
            let count = (clouds * 12.).ceil() as u32;
            for i in 0..count {
                let x = half * (2. * chance(i, 11) - 1.);
                let y = 20. + 46. * chance(i, 12);
                let wide = 26. + 26. * chance(i, 13);
                f.light((x, y), [wide, wide * 0.3], puff, 0.75);
                f.light((x + 8., y - 4.), [wide * 0.6, wide * 0.24], puff, 0.6);
            }
        }
        self.paint_ground(&mut f, half, dark, &ink, small);
    }
    /// A place on the way through the sky, from the east at 0 to the west at 1.
    fn way(o: &SkyObject, half: f32, k: f32) -> (f32, f32) {
        let top = 78. - 70. * (o.height / 90.).clamp(0.12, 1.);
        let x = half * (-0.94 + 1.88 * k);
        (
            x,
            84. - (84. - top) * (PI * k.clamp(0., 1.)).sin().powf(0.85),
        )
    }
    fn paint_objects(
        &self,
        f: &mut Field<'_, '_>,
        half: f32,
        [at, dark]: [f32; 2],
        ink: &Tones<'_>,
        seen: f32,
    ) {
        if !self.known() {
            return;
        }
        let small = is_small(&self.card);
        let large = self.card.size() == GlanceSize::Large;
        let next = self.coming(at);
        let clouds = self.clouds.unwrap_or(0.);
        let mut taken: Vec<Rect> = Vec::new();
        for (i, o) in self.objects.iter().enumerate() {
            let [from, to] = self.stay(o);
            let k = (at - from) / (to - from);
            let color = self.color(i, ink, true);
            let up = (0. ..=1.).contains(&k);
            if o.passes() {
                // Its way is drawn before it comes.
                if next != Some(i) && !up {
                    continue;
                }
                let line = |k: f32| Self::way(o, half, k);
                for n in 4..29 {
                    if n % 2 == 0 {
                        let (a, b) = (n as f32 / 32., (n + 1) as f32 / 32.);
                        let ink = color.with_alpha(0.62 * dark.max(0.4));
                        f.line(line(a), line(b), 0.7, ink);
                    }
                }
                let k = if up { k.clamp(0.02, 1.) } else { 0.5 };
                if up {
                    for n in 0..12 {
                        let a = n as f32 / 12.;
                        let from = (k - 0.2 * (1. - a)).max(0.);
                        let to = (k - 0.2 * (1. - a) + 0.02).max(0.);
                        f.line(line(from), line(to), 0.3 + 1.1 * a, color.with_alpha(a * a));
                    }
                }
                let place = line(k);
                f.light(place, [9., 9.], color, if up { 0.8 } else { 0.35 });
                Self::station(f, place, if small { 1.5 } else { 1. }, color, ink);
                if large {
                    let name = if up {
                        o.name.clone()
                    } else {
                        self.time(o.from)
                    };
                    self.label(f, place, &name, &mut taken, [seen, 1.], ink);
                }
                continue;
            }
            if !up {
                continue;
            }
            let place = Self::way(o, half, k);
            // Near the ground it is dim, and by day only the moon is seen.
            let day = if matches!(o.kind, SkyKind::Moon(_)) {
                0.75
            } else {
                0.12
            };
            let strong = (day + (1. - day) * dark) * (1. - 0.55 * clouds);
            let grow = if small { 1.5 } else { 1.12 };
            Self::body(f, o.kind, place, [grow, strong], color, ink);
            if large && strong > 0.4 {
                self.label(f, place, &o.name, &mut taken, [seen, strong], ink);
            }
        }
    }
    /// A name beside its light, if no other one stands there.
    fn label(
        &self,
        f: &mut Field<'_, '_>,
        at: (f32, f32),
        name: &str,
        taken: &mut Vec<Rect>,
        [seen, strong]: [f32; 2],
        ink: &Tones<'_>,
    ) {
        let size = self.places.sizes(ink.t).meta;
        let wide = font::measure_text(name, size, FontWeight::Medium)
            .width
            .ceil()
            + 1.;
        let high = font::line_height(size);
        let o = f.at(at.0, at.1);
        let clip = f.c.current_clip();
        let gap = 8. * f.scale + 2.;
        let right = Rect::new(o.x + gap, o.y - high * 0.5, wide, high);
        let left = Rect::new(o.x - gap - wide, right.y, wide, high);
        let below = Rect::new(o.x - wide * 0.5, o.y + gap, wide, high);
        let ground = clip.y + clip.height * 0.86;
        let free = |r: &Rect| {
            r.x >= clip.x + 6.
                && r.right() <= clip.right() - 6.
                && r.y >= clip.y
                && r.bottom() <= ground
                && !taken.iter().any(|t| t.intersection(r).is_some())
        };
        if let Some(r) = [right, left, below].into_iter().find(free) {
            let white = ink.white().with_alpha(0.92 * seen * strong);
            text(f.c, ink.t, r, name, (size, FontWeight::Medium), white, 0.);
            taken.push(r.inflate(ink.t.spacing.s1));
        }
    }
    fn station(
        f: &mut Field<'_, '_>,
        (x, y): (f32, f32),
        size: f32,
        color: Color,
        ink: &Tones<'_>,
    ) {
        let wing = color.mix(ink.white(), 0.2);
        let s = size;
        f.line((x - 4.2 * s, y), (x + 4.2 * s, y), 0.5 * s, wing);
        for side in [-1., 1.] {
            for at in [2.2, 3.7] {
                let x = x + side * at * s - 0.5 * s;
                f.rect([x, y - 2.2 * s, 1. * s, 4.4 * s], 0.2, wing);
            }
        }
        f.rect(
            [x - 1.1 * s, y - 0.8 * s, 2.2 * s, 1.6 * s],
            0.6 * s,
            ink.white(),
        );
    }
    fn body(
        f: &mut Field<'_, '_>,
        kind: SkyKind,
        (x, y): (f32, f32),
        [size, strong]: [f32; 2],
        color: Color,
        ink: &Tones<'_>,
    ) {
        let s = size;
        let lit = color.with_alpha(strong);
        match kind {
            SkyKind::Moon(part_lit) => {
                f.light((x, y), [24. * s, 24. * s], color, 0.5 * strong);
                let radius = 6.2 * s;
                let shade = ink.of(0, [0.36, 0.26], 0.04).with_alpha(strong * 0.9);
                f.dot(x, y, radius, shade);
                // The lit side ends in half an ellipse.
                let k = part(part_lit.abs());
                let grows = if part_lit < 0. { -1. } else { 1. };
                let edge = 1. - 2. * k;
                let mut points = Vec::new();
                for i in 0..=24 {
                    let a = PI * i as f32 / 24. - PI * 0.5;
                    points.push((x + grows * a.cos() * radius, y + a.sin() * radius));
                }
                for i in (0..=24).rev() {
                    let a = PI * i as f32 / 24. - PI * 0.5;
                    points.push((x + grows * a.cos() * radius * edge, y + a.sin() * radius));
                }
                f.poly(&points, lit);
                if k > 0.35 {
                    let spot = color.mix(ink.of(0, [0.6, 0.6], 0.02), 0.35);
                    for (dx, dy, r) in [(0.45, -0.3, 0.2), (0.6, 0.25, 0.15), (0.2, 0.42, 0.12)] {
                        let at = (x + grows * dx * radius, y + dy * radius);
                        f.dot(at.0, at.1, r * radius, spot.with_alpha(strong * 0.7));
                    }
                }
            }
            SkyKind::Star => {
                f.light((x, y), [8. * s, 8. * s], color, 0.6 * strong);
                for (dx, dy) in [(0., 3.2), (3.2, 0.)] {
                    let (dx, dy) = (dx * s, dy * s);
                    f.line((x - dx, y - dy), (x + dx, y + dy), 0.4, lit);
                }
                f.dot(x, y, 1.1 * s, lit);
            }
            _ => {
                f.light((x, y), [12. * s, 12. * s], color, 0.55 * strong);
                let radius = if kind == SkyKind::Red { 2.1 } else { 2.7 } * s;
                f.dot(x, y, radius, lit);
                let shade = lit.mix(ink.night(), 0.28);
                if kind == SkyKind::Planet {
                    for dy in [-0.36, 0.3] {
                        let half = radius * (1_f32 - dy * dy).sqrt();
                        let y = y + dy * radius;
                        f.line(
                            (x - half * 0.92, y),
                            (x + half * 0.92, y),
                            radius * 0.24,
                            shade,
                        );
                    }
                }
                if kind == SkyKind::Ringed {
                    let ring: Vec<_> = (0..=30)
                        .map(|i| {
                            // Behind the planet the ring is hidden.
                            let a = -PI * 0.13 + PI * 1.26 * i as f32 / 30.;
                            let (px, py) = (a.cos() * 5.4 * s, a.sin() * 1.5 * s);
                            (x + px * 0.95 + py * 0.32, y + py * 0.95 - px * 0.32)
                        })
                        .collect();
                    f.ribbon(&ring, [0.9 * s, 0.9 * s], lit.mix(ink.white(), 0.25));
                }
            }
        }
    }
    /// Hills, a house with a light, and somebody with a telescope.
    fn paint_ground(
        &self,
        f: &mut Field<'_, '_>,
        half: f32,
        dark: f32,
        ink: &Tones<'_>,
        small: bool,
    ) {
        let hill = |k: f32, seed: f32, high: f32, foot: f32| {
            foot - high * (0.5 + 0.5 * (k * 5. + seed).sin()) - high * 0.3 * (k * 11. + seed).sin()
        };
        let mist = ink.of(6, [0.46, 0.3], 0.06);
        for (seed, high, foot, color) in [
            (
                1.3,
                7.,
                87.,
                mist.mix(ink.of(0, [0.26, 0.14], 0.05), 0.35 + 0.3 * dark),
            ),
            (4.1, 5., 93., ink.of(0, [0.22, 0.1], 0.045)),
        ] {
            let mut points: Vec<_> = (0..=40)
                .map(|i| {
                    let k = i as f32 / 40.;
                    (-half + 2. * half * k, hill(k * 1.4, seed, high, foot))
                })
                .collect();
            points.extend([(half, 101.), (-half, 101.)]);
            f.poly(&points, color);
        }
        let black = ink.of(0, [0.15, 0.06], 0.03);
        let ground = |x: f32| hill((x + half) / (2. * half) * 1.4, 4.1, 5., 93.) + 0.6;
        // Fir trees at the left.
        for (x, high) in [(-0.86, 13.), (-0.78, 17.), (-0.7, 11.), (0.9, 14.)] {
            let (x, y) = (half * x, ground(half * x));
            for i in 0..3 {
                let k = i as f32;
                let (top, wide) = (y - high + k * high * 0.2, high * (0.15 + 0.07 * k));
                let low = top + high * 0.42;
                f.poly(&[(x, top), (x + wide, low), (x - wide, low)], black);
            }
            f.line((x, y), (x, y - high * 0.4), 1.2, black);
        }
        // Somebody looks through a telescope.
        let x = half * if small { 0.3 } else { 0.5 };
        let y = ground(x);
        let s = if small { 1.35 } else { 1. };
        let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
        for (a, b) in [
            ((0., -6.2), (-2.6, 0.4)),
            ((0., -6.2), (2.6, 0.4)),
            ((0., -6.2), (0.2, 0.4)),
        ] {
            f.line(at(a.0, a.1), at(b.0, b.1), 0.6 * s, black);
        }
        f.line(at(2.8, -4.6), at(-4.6, -11.), 2. * s, black);
        f.line(at(-3.8, -10.3), at(-5.4, -11.7), 2.8 * s, black);
        f.line(at(5.4, -0.2), at(4.9, -5.), 2.3 * s, black);
        f.line(at(4.9, -4.6), at(2.8, -5.2), 0.9 * s, black);
        let head = at(4.3, -7.2);
        f.dot(head.0, head.1, 1.5 * s, black);
        // A small lamp stands beside them.
        let lamp = ink.of(1, [0.8, 0.8], 0.15);
        let at = at(8.6, -1.2);
        f.light(at, [11. * s, 8. * s], lamp, 0.7);
        f.dot(at.0, at.1, 0.9 * s, lamp.mix(ink.white(), 0.4));
    }
}
live_card!(SkyTonight);
