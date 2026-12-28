//! Several places on one small planet: up is noon, down is midnight, and each house stands where
//! its clock is.
use super::home_parts::{
    Act, Controls, DETAIL, Deed, PICTURE, TITLE, along, card_access, card_methods, cool, light,
    on_ring, paper, smooth, text, warm, word_button, word_width,
};
use super::time_parts::{chance, fade, for_finger, length, slider};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, civil::CivilDateTime, font, prelude::*, theme_presets::data_color};
use std::time::Duration;

/// The words of a [`WorldHours`] card.
#[derive(Clone, Debug)]
pub struct HoursWords {
    /// The time that is shown when nobody moved it, and the button that goes back to it.
    pub now: String,
    /// Below the number of places that can be called.
    pub can_call: String,
    /// Said of a place that can be called, and of one that rests.
    pub places: [String; 2],
    /// Name of the control that goes through the hours.
    pub shift: String,
    /// Behind a time that is on another day than in the first place: the day before, or after.
    pub days: [String; 2],
    /// The same where there is little room.
    pub days_short: [String; 2],
    /// How many can be called: "3 of 5".
    pub count: fn(usize, usize) -> String,
    /// How far the time was moved: "3 h later".
    pub moved: fn(Duration, bool) -> String,
}
impl Default for HoursWords {
    fn default() -> Self {
        Self {
            now: "Now".into(),
            can_call: "can talk".into(),
            places: ["Can talk", "Quiet hours"].map(Into::into),
            shift: "Time".into(),
            days: ["−1 day", "+1 day"].map(Into::into),
            days_short: ["−1 d", "+1 d"].map(Into::into),
            count: |can, all| format!("{can} of {all}"),
            moved: |by, later| {
                let word = if later { "later" } else { "earlier" };
                format!("{} {word}", length(by))
            },
        }
    }
}

const SHIFT: usize = 0;
const NOW: usize = 1;
/// The hand moves the time in quarters of an hour, up to half a day.
const STEP: i64 = 900;
const REACH: i64 = 12 * 3600;
/// Places a card has rows for. More than these are houses on the planet only.
const ROWS: usize = 4;

/// Day and night over several places, and who can be called now. The first place is the
/// person's own.
///
/// Drag the planet to go through the hours. The card goes on with the time you give it.
#[derive(Debug)]
pub struct WorldHours {
    id: WidgetId,
    card: GlanceCard,
    /// Unix time in seconds, and the part of a second after it.
    now: i64,
    past: f32,
    places: Vec<LocalClock>,
    words: HoursWords,
    /// How far a person moved the time, in seconds.
    shift: i64,
    /// The shift before a drag, and where it began.
    held: Option<(i64, Point, bool)>,
    controls: Controls,
    track: Rect,
    rows: Rect,
    button: Rect,
    /// What is drawn of the shift. It glides to it.
    turn: Animated<f32>,
}
impl WorldHours {
    /// The places at `unix_seconds`. Their [`LocalClock`]s say when each can be called.
    pub fn new(unix_seconds: i64, places: impl IntoIterator<Item = LocalClock>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            now: unix_seconds,
            past: 0.,
            places: places.into_iter().map(|p| p.at(unix_seconds)).collect(),
            words: HoursWords::default(),
            shift: 0,
            held: None,
            controls: Controls::default(),
            track: Rect::ZERO,
            rows: Rect::ZERO,
            button: Rect::ZERO,
            turn: Animated::new(0., Pace::Normal, Easing::EaseOutCubic),
        }
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: HoursWords) -> Self {
        self.words = words;
        self
    }
    /// The time it is now, in Unix seconds.
    pub fn set_now(&mut self, unix_seconds: i64) {
        self.now = unix_seconds;
        self.past = 0.;
        self.follow();
    }
    /// The moment that is shown, in Unix seconds: now, or what a person moved it to.
    #[must_use]
    pub fn shown(&self) -> i64 {
        self.now.saturating_add(self.shift)
    }
    /// Shows a moment before or after now, up to half a day away.
    pub fn set_shift(&mut self, seconds: i64) {
        self.shift = seconds.clamp(-REACH, REACH);
        self.follow();
    }
    /// The places at the moment that is shown.
    #[must_use]
    pub fn places(&self) -> &[LocalClock] {
        &self.places
    }
    /// How many places can be called at the moment that is shown.
    #[must_use]
    pub fn reachable(&self) -> usize {
        self.places.iter().filter(|p| p.can_call()).count()
    }
    card_methods!();

    fn follow(&mut self) {
        let at = self.shown();
        for place in &mut self.places {
            *place = place.at(at);
        }
    }
    fn act(&mut self, act: Act) {
        let step = |me: &Self, n: f64| me.shift + n as i64 * STEP * 2;
        match act {
            Act::Press(NOW) => self.set_shift(0),
            Act::Drag(SHIFT, pos) => {
                let (from, start, on_track) = *self.held.get_or_insert((
                    self.shift,
                    pos,
                    self.track.y > 0. && pos.y >= self.track.y - 4.,
                ));
                let to = if on_track {
                    (along(self.track, pos.x) * 2. - 1.) * REACH as f64
                } else {
                    // The planet turns with the hand: its width is half a day.
                    let wide = f64::from(self.card.drawn(PICTURE).width.min(320.));
                    from as f64 + f64::from(pos.x - start.x) / wide * REACH as f64 * 1.2
                };
                self.set_shift((to / STEP as f64).round() as i64 * STEP);
            }
            Act::Drop(_) => self.held = None,
            Act::Undo(_) => {
                if let Some((from, ..)) = self.held.take() {
                    self.set_shift(from);
                }
            }
            Act::Step(_, n) => self.set_shift(step(self, n)),
            Act::End(_, last) => self.set_shift(if last { REACH } else { -REACH }),
            Act::Set(_, v) => self.set_shift((v * 3600.) as i64),
            Act::Press(_) | Act::Drag(..) => {}
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value() && !self.places.is_empty()
    }
    fn time(&self, at: CivilDateTime) -> String {
        let locale = crate::locale::current();
        locale.minutes(u16::from(at.hour) * 60 + u16::from(at.minute))
    }
    /// "+1 day" where the first place has another date, and in short.
    fn day(&self, place: &LocalClock) -> [&str; 2] {
        let date = |c: &LocalClock| {
            let at = c.local();
            (at.year, at.month, at.day)
        };
        let home = self.places.first().map_or_else(|| date(place), date);
        let day = match date(place).cmp(&home) {
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Equal => return [""; 2],
            std::cmp::Ordering::Greater => 1,
        };
        [&self.words.days[day], &self.words.days_short[day]]
    }
    fn moved(&self) -> String {
        match self.shift {
            0 => self.words.now.clone(),
            by => (self.words.moved)(Duration::from_secs(by.unsigned_abs()), by > 0),
        }
    }
    fn count(&self) -> String {
        if self.known() {
            (self.words.count)(self.reachable(), self.places.len())
        } else {
            "–".into()
        }
    }
    fn say(&self, place: &LocalClock) -> String {
        let rest = usize::from(!place.can_call());
        let [day, _] = self.day(place);
        let gap = if day.is_empty() { "" } else { " " };
        let time = self.time(place.local());
        format!(
            "{} {time}{gap}{day}, {}",
            place.place(),
            self.words.places[rest]
        )
    }
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.known() {
            parts.push(format!("{} {}", self.count(), self.words.can_call));
            parts.push(self.moved());
            parts.extend(self.places.iter().map(|p| self.say(p)));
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
        let shown = self.places.len().clamp(1, ROWS) as f32;
        self.track = Rect::ZERO;
        self.rows = Rect::ZERO;
        self.button = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, second);
            }
            GlanceSize::Medium => {
                // The names come first, and the picture takes what they leave.
                let left = inner.width - s.s3 - self.names_width(t);
                let wide = left.clamp(area.height * 0.5, area.height * 0.9);
                picture = Rect::new(area.x, area.y, wide, area.height);
                let x = picture.right() + s.s3;
                let wide = inner.right() - x;
                self.rows = Rect::new(x, inner.y, wide, inner.height);
                title = Rect::new(x, inner.y, wide, copy);
                detail = title;
            }
            GlanceSize::Large => {
                let high = shown * (copy + s.s1);
                self.rows = Rect::new(inner.x, inner.bottom() - high, inner.width, high);
                let track = t.spacing.s6;
                self.track = Rect::new(inner.x, self.rows.y - s.s2 - track, inner.width, track);
                picture = Rect::new(area.x, area.y, area.width, self.track.y - s.s2 - area.y);
                let x = picture.x + s.s2;
                let wide = picture.width * 0.4;
                title = Rect::new(x, picture.y + s.s2, wide, font::line_height(a.display));
                detail = Rect::new(x, title.bottom(), wide, copy);
                if self.shift != 0 {
                    let wide = word_width(false, &self.words.now, t);
                    let high = t.control_heights.sm;
                    let x = picture.right() - s.s2 - wide;
                    self.button = Rect::new(x, picture.y + s.s2, wide, high);
                }
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.controls.start();
        let on = self.usable() && self.known();
        if !self.button.is_empty() {
            let place = if ctx.compact {
                for_finger(self.button, t.control_heights.touch)
            } else {
                self.button
            };
            let name = self.words.now.clone();
            self.controls.add(NOW, place, name, Deed::Press, on);
        }
        let mut place = picture;
        if size == GlanceSize::Large {
            // Below the words and the button the whole planet can be taken.
            place.y = title.bottom() + s.s2;
            place.height = self.track.bottom() + s.s1 - place.y;
        }
        let now = self.shift as f64 / 3600.;
        let turn = Deed::Turn([now, -12., 12., 0.5], self.moved());
        self.controls
            .add(SHIFT, place, self.words.shift.clone(), turn, on);
    }

    /// Where a clock points on the planet, from noon at the top.
    fn turn_of(&self, place: &LocalClock) -> f32 {
        let at = place.local();
        let minutes = f32::from(at.hour) * 60. + f32::from(at.minute);
        // While it glides it is still a little behind.
        let late = (self.turn.value() - self.shift as f32) / 60.;
        ((minutes + late) / 1440. + 0.5).rem_euclid(1.)
    }
    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let size = self.card.size();
        let blue = cool(t, 0.2).to_oklch().h;
        let deep = cool(t, 0.).to_oklch().h;
        let tone = |hue: f32, light: f32, chroma: f32| {
            state.tint(Color::from_oklch(Oklch::new(light, chroma, hue)), t)
        };
        // From noon down over the evening to midnight.
        let sky = if dark {
            [
                (0., tone(blue, 0.5, 0.09)),
                (0.36, tone(blue, 0.42, 0.075)),
                (0.5, tone(350., 0.4, 0.075)),
                (0.62, tone(300., 0.27, 0.08)),
                (0.78, tone(deep, 0.17, 0.06)),
                (1., tone(deep, 0.12, 0.045)),
            ]
        } else {
            [
                (0., tone(blue, 0.84, 0.085)),
                (0.34, tone(blue, 0.93, 0.045)),
                (0.48, tone(50., 0.86, 0.085)),
                (0.6, tone(345., 0.65, 0.1)),
                (0.76, tone(290., 0.42, 0.1)),
                (1., tone(deep, 0.3, 0.085)),
            ]
        };
        fade(c, r, 0., &sky);
        let o = match size {
            GlanceSize::Large => Point::new(r.x + r.width * 0.62, r.center().y),
            _ => r.center(),
        };
        let radius = match size {
            GlanceSize::Large => r.height * 0.26,
            _ => (r.height * 0.25).min(r.width * 0.32),
        };
        let far = r.height * 0.5;
        // The sun stands over noon and the moon over midnight.
        let sun = Point::new(o.x, r.y);
        let shine = state.tint(warm(t, 0.), t).mix(paper(t), 0.45);
        light(c, r, 0., sun, Point::new(far * 1.5, far), shine, 0.9);
        c.fill_circle(sun, radius * 0.26, shine);
        let moon = Point::new(o.x, r.bottom() - radius * 0.05);
        let pale = state.tint(paper(t), t);
        for i in 0..if size == GlanceSize::Large {
            46
        } else {
            24_u32
        } {
            // They come out where it is dark.
            let (x, y) = (chance(i, 1), 0.64 + 0.34 * chance(i, 2));
            let size = 0.45 + 0.65 * chance(i, 3).powi(3);
            let seen = (0.2 + 0.7 * chance(i, 4)) * smooth((y - 0.6) * 5.);
            let at = Point::new(r.x + r.width * x, r.y + r.height * y);
            if (at.x - moon.x).hypot(at.y - moon.y) > radius * 0.35 {
                c.fill_circle(at, size, pale.with_alpha(seen));
            }
        }
        light(c, r, 0., moon, Point::new(far * 0.8, far * 0.6), pale, 0.3);
        c.fill_circle(moon, radius * 0.2, pale);
        self.paint_planet(c, o, radius, (dark, n.step(if dark { 1 } else { 12 })), t);
    }
    fn paint_planet(
        &self,
        c: &mut Canvas<'_>,
        o: Point,
        r: f32,
        (dark, shade): (bool, Color),
        t: &Theme,
    ) {
        let state = self.card.state();
        let mut grass = data_color(t, 5).to_oklch();
        grass.l = if dark { 0.56 } else { 0.72 };
        grass.c = grass.c.min(0.13);
        let grass = state.tint(Color::from_oklch(grass), t);
        // Air around it, and the light of the day on top.
        c.fill_circle(o, r * 1.07, state.tint(paper(t), t).with_alpha(0.16));
        let sunny = state.tint(warm(t, 0.), t).mix(paper(t), 0.2);
        let ground = [
            (0., grass.mix(sunny, 0.4)),
            (0.35, grass),
            (0.6, grass.mix(shade, 0.12)),
            (1., grass.mix(shade, 0.42)),
        ];
        let all = Rect::new(o.x - r, o.y - r, r * 2., r * 2.);
        fade(c, all, r, &ground);
        // Hills and trees turn with the first place, so that one sees the hours go.
        let home = self.places.first().map_or(0., |p| self.turn_of(p));
        for (turn, far, half) in [
            (0.13, 0.5, 0.3),
            (0.45, 0.6, 0.22),
            (0.7, 0.42, 0.34),
            (0.9, 0.7, 0.16),
        ] {
            let at = on_ring(o, r * far, home + turn);
            c.fill_circle(at, r * half, shade.with_alpha(0.055));
        }
        for i in 0..11_u32 {
            let turn = home + (i as f32 + 0.3 + 0.5 * chance(i, 7)) / 11.;
            let high = r * (0.1 + 0.07 * chance(i, 8));
            let night = smooth(0.5 - 0.5 * (turn * std::f32::consts::TAU).cos());
            let leaf = grass.mix(shade, 0.24 + 0.34 * night);
            let foot = on_ring(o, r * 0.99, turn);
            let top = on_ring(o, r * 0.99 + high, turn);
            c.draw_line(foot, top, (r * 0.018).max(0.6), leaf.mix(shade, 0.3));
            c.fill_circle(top, high * 0.5, leaf);
        }
        if !self.known() {
            return;
        }
        // Those that can be called stand in front.
        let mut order: Vec<usize> = (0..self.places.len()).collect();
        order.sort_by_key(|&i| (self.places[i].can_call(), i == 0));
        for i in order {
            self.paint_house(c, (o, r), i, shade, t);
        }
    }
    fn paint_house(
        &self,
        c: &mut Canvas<'_>,
        (o, r): (Point, f32),
        i: usize,
        shade: Color,
        t: &Theme,
    ) {
        let state = self.card.state();
        let place = &self.places[i];
        let turn = self.turn_of(place);
        let (up, right) = (
            on_ring(Point::ZERO, 1., turn),
            on_ring(Point::ZERO, 1., turn + 0.25),
        );
        let u = r * 0.0135;
        let at = |x: f32, y: f32| {
            let y = r / u - 1.5 + y;
            Point::new(
                o.x + (right.x * x + up.x * y) * u,
                o.y + (right.y * x + up.y * y) * u,
            )
        };
        let night = smooth((0.5 - (turn - 0.5).abs()) * 7. - 1.05);
        let dim = |color: Color| state.tint(color, t).mix(shade, 0.42 * night);
        let wall = dim(paper(t).mix(data_color(t, 1), 0.06));
        let roof = dim(Color::from_oklch({
            let mut roof = data_color(t, HUES[i % HUES.len()]).to_oklch();
            roof.l = 0.64;
            roof.c = roof.c.min(0.16);
            roof
        }));
        let block = |x: f32, y: f32, w: f32, h: f32| {
            [
                at(x - w * 0.5, y),
                at(x + w * 0.5, y),
                at(x + w * 0.5, y + h),
                at(x - w * 0.5, y + h),
            ]
        };
        c.fill_polygon(&block(7., 22., 5., 15.), dim(shade.mix(paper(t), 0.45)));
        c.fill_polygon(&block(0., 0., 26., 21.), wall);
        c.fill_polygon(&block(8.5, 0., 9., 21.), shade.with_alpha(0.08));
        let roofs = [at(-17., 19.5), at(17., 19.5), at(0., 37.)];
        c.fill_polygon(&roofs, roof);
        c.fill_polygon(
            &[at(2., 19.5), at(17., 19.5), at(0., 37.)],
            shade.with_alpha(0.12),
        );
        // A lit window is somebody who is up. At rest it is dark.
        let up = place.can_call();
        let lamp = state.tint(warm(t, 0.), t);
        let glass = if up {
            lamp.mix(paper(t), 0.25)
        } else {
            wall.mix(shade, 0.5)
        };
        if up && night > 0. {
            let middle = at(0., 10.);
            let reach = r * 0.5;
            let around = Rect::new(middle.x - reach, middle.y - reach, reach * 2., reach * 2.);
            light(
                c,
                around,
                0.,
                middle,
                Point::new(reach, reach),
                lamp,
                0.5 * night,
            );
        }
        for x in [-6., 6.] {
            c.fill_polygon(&block(x, 7., 7.5, 8.5), glass);
        }
    }

    /// How wide a row is that shows its name in full.
    fn names_width(&self, t: &Theme) -> f32 {
        let (a, s) = (t.type_scale, t.spacing);
        let measure = |words: &str, size: f32, weight| match words {
            "" => 0.,
            words => font::measure_text(words, size, weight).width.ceil() + s.s2,
        };
        let wide = |place: &LocalClock| {
            let bold = FontWeight::SemiBold;
            measure(place.place(), a.copy, bold)
                + measure(self.day(place)[1], a.meta, FontWeight::Regular)
        };
        // A time as wide as any, so that nothing moves from minute to minute.
        let time = measure(
            &crate::locale::current().minutes(1310),
            a.copy,
            FontWeight::SemiBold,
        );
        let shown = self.places.iter().take(ROWS);
        shown.map(wide).fold(0., f32::max) + time + s.s4
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let medium = self.card.size() == GlanceSize::Medium;
        let live = state.is_live();
        let mut r = self.rows;
        if medium && !live {
            // The last row says since when nothing is known.
            let high = font::line_height(a.copy);
            let row = Rect::new(r.x, r.bottom() - high, r.width, high);
            self.card.paint_detail(c, row, "", a.copy, p.muted, t);
            r.height -= high + s.s1;
        }
        if !self.known() {
            return;
        }
        let shown = self
            .places
            .len()
            .min(if medium && !live { ROWS - 1 } else { ROWS });
        let high = r.height / shown.max(1) as f32;
        let bold = FontWeight::SemiBold;
        let times: Vec<_> = self.places.iter().map(|x| self.time(x.local())).collect();
        let measure = |words: &str| font::measure_text(words, a.copy, bold).width.ceil() + 1.;
        let wide = times
            .iter()
            .take(shown)
            .map(|x| measure(x))
            .fold(0., f32::max);
        for (i, place) in self.places.iter().take(shown).enumerate() {
            let row = Rect::new(r.x, r.y + high * i as f32, r.width, high);
            let can = place.can_call();
            let ink = if can { state.ink(t) } else { p.muted }.with_alpha(seen);
            let x = row.right() - wide;
            let time = Rect::new(x, row.y, wide, high);
            text(c, t, time, &times[i], (a.copy, bold), ink, 1.);
            // A filled lamp for one that can be called, a ring for one that rests.
            let dot = t.spacing.s1;
            let o = Point::new(row.x + dot, row.center().y);
            let lamp = state.tint(data_color(t, 5), t).with_alpha(seen);
            if can {
                c.fill_circle(o, dot, lamp);
            } else {
                let ring = Rect::new(o.x - dot, o.y - dot, dot * 2., dot * 2.);
                let quiet = p.muted.with_alpha(seen);
                c.stroke_rounded_rect(ring, CornerRadii::all(dot), t.input_border_width(), quiet);
            }
            let from = row.x + dot * 2. + s.s2;
            let small = (a.meta, FontWeight::Regular);
            let weight = if i == 0 { bold } else { FontWeight::Regular };
            let named = font::measure_text(place.place(), a.copy, weight)
                .width
                .ceil();
            let measure = |day: &str| match day {
                "" => 0.,
                day => font::measure_text(day, small.0, small.1).width.ceil() + s.s2,
            };
            // The long form of the day where the name leaves room for it.
            let [long, short] = self.day(place);
            let fits = from + named + s.s2 + measure(long) <= x;
            let day = if fits { long } else { short };
            let after = measure(day);
            let name = Rect::new(from, row.y, (x - after - s.s2 - from).max(0.), high);
            text(c, t, name, place.place(), (a.copy, weight), ink, 0.);
            let note = Rect::new(x - after, row.y, after, high);
            text(c, t, note, day, small, p.muted.with_alpha(seen), 0.);
        }
    }
    /// The way from half a day ago to half a day ahead, with day and night of the first place.
    fn paint_track(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.track;
        if r.is_empty() {
            return;
        }
        let t = ctx.theme;
        let part = |shift: f32| shift / REACH as f32 * 0.5 + 0.5;
        let tone = self.card.state().tint(warm(t, 0.2), t);
        let look = self.controls.look(self.id, SHIFT, ctx);
        let ends = [0.5, part(self.turn.value())];
        slider(c, r, ends, (tone, self.known()), (look, seen), t);
    }
}
/// The colors of the roofs.
const HUES: [usize; 6] = [7, 0, 1, 6, 2, 4];

impl Widget for WorldHours {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.card.bounds().is_empty() {
            self.turn.snap_to(self.shift as f32);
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
        let (p, a) = (&t.palette, t.type_scale);
        let seen = self.seen(t);
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let bold = FontWeight::SemiBold;
        let place = self.card.drawn(TITLE);
        let row = self.card.drawn(DETAIL);
        match self.card.size() {
            GlanceSize::Small => {
                text(
                    c,
                    t,
                    place,
                    &self.count(),
                    (a.copy_lg, bold),
                    state.ink(t),
                    0.,
                );
                let words = &self.words.can_call;
                self.card.paint_detail(c, row, words, a.meta, p.muted, t);
            }
            GlanceSize::Medium => self.paint_rows(c, t, seen),
            GlanceSize::Large => {
                let home = self.places.first().filter(|_| self.known());
                let time = home.map_or_else(|| "–".into(), |x| self.time(x.local()));
                // The words stand in the sky of the day.
                text(c, t, place, &time, (a.display, bold), state.ink(t), 0.);
                self.card
                    .paint_detail(c, row, &self.moved(), a.copy, p.text, t);
                self.paint_track(c, ctx, seen);
                self.paint_rows(c, t, seen);
                if !self.button.is_empty() {
                    let look = self.controls.look(self.id, NOW, ctx);
                    let on = self.usable();
                    let calm = (look, Some(p.surface));
                    word_button(c, self.button, (None, &self.words.now), calm, on, t, seen);
                }
            }
        }
        if self.track.is_empty() && self.controls.look(self.id, SHIFT, ctx).focus {
            let r = picture;
            let round = CornerRadii::all(t.radii.lg.min(r.height * 0.5));
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        let runs = self.card.state().is_live() && !self.places.is_empty();
        self.moves() || runs
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        // The next whole minute.
        let into = self.now.rem_euclid(60) as f32 * 1000. + self.past;
        (!self.moves()).then_some((60_000. - into).max(1.))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.card.state().is_live() {
                self.past += dt_ms.max(0.);
                let whole = (self.past / 1000.).floor();
                self.past -= whole * 1000.;
                let before = self.now.div_euclid(60);
                self.now = self.now.saturating_add(whole as i64);
                if before != self.now.div_euclid(60) {
                    self.follow();
                    response.needs_repaint = true;
                }
            }
        }
        let aim = self.shift as f32;
        if self.held.is_some() {
            // It stays under the hand.
            self.turn.snap_to(aim);
        }
        response = response.merge(super::home_parts::tick(&mut self.turn, aim, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl WorldHours {
    fn moves(&self) -> bool {
        self.card.is_moving() || self.turn.value() != self.shift as f32
    }
}
