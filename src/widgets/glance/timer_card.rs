//! Several timers as candles that stand side by side and burn down.
use super::home_parts::{
    Act, BUTTON, Controls, DETAIL, Deed, Look, PICTURE, Sign, TITLE, card_access, card_methods,
    draw_sign, light, paper, sign_disc, text, tick, warm, well, word_button,
};
use super::line::ribbon;
use super::time_parts::{for_finger, length, oval};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon};
use crate::{
    AccessAction, LivePoliteness, font, prelude::*, theme_presets::data_color,
    widgets::voice::clock,
};
use std::time::Duration;

/// A timer of a [`TimerCard`].
#[derive(Clone, Debug, PartialEq)]
pub struct NamedTimer {
    name: String,
    total: Duration,
    left: Duration,
    running: bool,
    /// How long ago it finished.
    over: Duration,
}
impl NamedTimer {
    /// A timer that has just begun.
    pub fn new(name: impl Into<String>, total: Duration) -> Self {
        Self {
            name: name.into(),
            total,
            left: total,
            running: true,
            over: Duration::ZERO,
        }
    }
    /// How much of it is left.
    #[must_use]
    pub fn with_left(mut self, left: Duration) -> Self {
        self.left = left;
        self.total = self.total.max(left);
        self
    }
    /// It waits.
    #[must_use]
    pub fn paused(mut self) -> Self {
        self.running = false;
        self
    }
    /// It finished this long ago.
    #[must_use]
    pub fn finished(mut self, ago: Duration) -> Self {
        self.left = Duration::ZERO;
        self.over = ago;
        self
    }
    /// What it is called.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// How much of it is left.
    #[must_use]
    pub fn left(&self) -> Duration {
        self.left
    }
    /// Whether it is over.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.left.is_zero()
    }
    /// Whether it counts at the moment.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running && !self.is_finished()
    }
    fn part(&self) -> f32 {
        if self.total.is_zero() {
            0.
        } else {
            (self.left.as_secs_f32() / self.total.as_secs_f32()).clamp(0., 1.)
        }
    }
    /// A second counts until it is over.
    fn seconds(&self) -> Duration {
        Duration::from_secs(self.left.as_secs() + u64::from(self.left.subsec_nanos() > 0))
    }
}

/// What a person did on a [`TimerCard`]. The number is the place of the timer in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerChange {
    /// It has a minute more. One that was over runs again.
    Minute(usize),
    /// It counts, or waits.
    Running(usize, bool),
    /// The finished one is gone from the list. Those after it moved up.
    Cleared(usize),
}

/// The words of a [`TimerCard`].
#[derive(Clone, Debug)]
pub struct TimerWords {
    /// In the place of the time of one that is over.
    pub done: String,
    /// Said of one that waits.
    pub paused: String,
    /// Names of the buttons that let it wait and go on.
    pub button: [String; 2],
    /// Name of the button that adds a minute, and the short form that stands on it.
    pub minute: [String; 2],
    /// Name of the button that takes a finished one away.
    pub clear: String,
    /// When there is no timer.
    pub none: String,
    /// The length of a timer: "of 10 min".
    pub of: fn(Duration) -> String,
    /// When it finished: "2 min ago".
    pub ago: fn(Duration) -> String,
}
impl Default for TimerWords {
    fn default() -> Self {
        Self {
            done: "Done".into(),
            paused: "Paused".into(),
            button: ["Pause", "Resume"].map(Into::into),
            minute: ["Add a minute", "+1"].map(Into::into),
            clear: "Clear".into(),
            none: "No timers".into(),
            of: |d| format!("of {}", length(d)),
            ago: |d| match d.as_secs() / 60 {
                0 => "Just now".into(),
                m if m < 60 => format!("{m} min ago"),
                m => format!("{} h ago", m / 60),
            },
        }
    }
}

/// What moves on a candle.
#[derive(Clone, Copy, Debug)]
struct Glow {
    /// 1 with a flame, 0 without.
    lit: Animated<f32>,
    /// What an added minute has still to grow, as a part of the candle.
    grow: Animated<f32>,
}

const PAUSE: usize = 1000;
const MINUTE: usize = 1001;
/// From one picture of the flames to the next.
const FRAME: f32 = 50.;
/// How much of the room a new candle takes. The rest is for the flame.
const TALL: f32 = 0.66;
const A_MINUTE: Duration = Duration::from_secs(60);

/// Timers that burn down like candles, up to five at a time.
///
/// The card counts on from the times you give it, says once when one is over and leaves the sound
/// to you. After the computer slept, call [`Self::set_timers`] with the true times.
#[derive(Debug)]
pub struct TimerCard {
    id: WidgetId,
    news: WidgetId,
    card: GlanceCard,
    timers: Vec<NamedTimer>,
    glow: Vec<Glow>,
    words: TimerWords,
    chosen: Option<usize>,
    change: Option<TimerChange>,
    controls: Controls,
    /// The timers that are shown, from left to right, and the columns under them.
    shown: Vec<usize>,
    columns: Rect,
    rows: Rect,
    buttons: [Rect; 2],
    lively: bool,
    /// Where the flames are in their flicker, in seconds.
    sway: f32,
    waited: f32,
}
impl TimerCard {
    /// The timers in the order they stand.
    pub fn new(timers: impl IntoIterator<Item = NamedTimer>) -> Self {
        let mut me = Self {
            id: WidgetId::next(),
            news: WidgetId::next(),
            card: GlanceCard::new(),
            timers: Vec::new(),
            glow: Vec::new(),
            words: TimerWords::default(),
            chosen: None,
            change: None,
            controls: Controls::default(),
            shown: Vec::new(),
            columns: Rect::ZERO,
            rows: Rect::ZERO,
            buttons: [Rect::ZERO; 2],
            lively: false,
            sway: 0.,
            waited: 0.,
        };
        me.set_timers(timers);
        me
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: TimerWords) -> Self {
        self.words = words;
        self
    }
    /// The timers as they are now.
    pub fn set_timers(&mut self, timers: impl IntoIterator<Item = NamedTimer>) {
        self.timers = timers.into_iter().collect();
        let old = std::mem::take(&mut self.glow);
        for (i, timer) in self.timers.iter().enumerate() {
            let lit = f32::from(timer.is_running());
            self.glow.push(old.get(i).copied().unwrap_or(Glow {
                lit: Animated::new(lit, Pace::Slow, Easing::EaseOutCubic),
                grow: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            }));
        }
        self.chosen = self.chosen.filter(|i| *i < self.timers.len());
    }
    /// The timers with what is left of them now.
    #[must_use]
    pub fn timers(&self) -> &[NamedTimer] {
        &self.timers
    }
    /// The timer the buttons are for: the one that was pressed, or the one that ends first.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        self.chosen.or_else(|| {
            let ends = |i: &usize| {
                let t = &self.timers[*i];
                // Those that run come first, then those that wait, then those that are over.
                let last = t.is_finished();
                (last, !t.running, if last { t.over } else { t.left })
            };
            (0..self.timers.len()).min_by_key(ends)
        })
    }
    /// What a person did since the last call.
    pub fn take_change(&mut self) -> Option<TimerChange> {
        self.change.take()
    }
    card_methods!();

    /// Whether the time goes on. An old reading stands still.
    fn counts(&self) -> bool {
        self.card.state().is_live()
    }
    fn burns(&self) -> bool {
        self.counts() && self.timers.iter().any(NamedTimer::is_running)
    }
    fn moves(&self) -> bool {
        let moves = |(g, t): (&Glow, &NamedTimer)| {
            g.grow.active() || g.lit.active() || g.lit.value() != self.aim(t)
        };
        self.card.is_moving() || self.glow.iter().zip(&self.timers).any(moves)
    }
    fn aim(&self, timer: &NamedTimer) -> f32 {
        f32::from(timer.is_running() && self.card.state().has_value())
    }
    fn time(&self, timer: &NamedTimer) -> String {
        if !self.card.state().has_value() {
            "–".into()
        } else if timer.is_finished() {
            self.words.done.clone()
        } else {
            clock(timer.seconds())
        }
    }
    /// The time in the longest form that is not wider than `room`: 1:12:40, 1 h 12 or 1 h. A time
    /// that is cut off could be any other.
    fn fitting(&self, timer: &NamedTimer, (size, weight): (f32, FontWeight), room: f32) -> String {
        let full = self.time(timer);
        let seconds = timer.seconds().as_secs();
        if !self.card.state().has_value() || timer.is_finished() || seconds < 3600 {
            return full;
        }
        let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
        let least = format!("{hours} h");
        [full, format!("{hours} h {minutes:02}")]
            .into_iter()
            .find(|words| font::measure_text(words, size, weight).width.ceil() <= room)
            .unwrap_or(least)
    }
    /// The line about a timer that says more than its time.
    fn about(&self, timer: &NamedTimer) -> String {
        if timer.is_finished() {
            (self.words.ago)(timer.over)
        } else if !timer.running {
            self.words.paused.clone()
        } else {
            (self.words.of)(timer.total)
        }
    }
    /// Takes the time off the timers. Returns whether one shows something else.
    fn count(&mut self, ms: f32) -> bool {
        let dt = Duration::from_secs_f64(f64::from(ms) / 1000.);
        let mut news = false;
        for timer in &mut self.timers {
            if timer.is_finished() {
                let before = timer.over.as_secs() / 60;
                timer.over += dt;
                news |= before != timer.over.as_secs() / 60;
            } else if timer.running {
                let before = timer.seconds();
                timer.over = dt.saturating_sub(timer.left);
                timer.left = timer.left.saturating_sub(dt);
                news |= before != timer.seconds();
            }
        }
        if self.lively && self.burns() {
            self.waited += ms;
            if self.waited >= FRAME - 1. {
                self.sway += std::mem::take(&mut self.waited).min(100.) / 1000.;
                news = true;
            }
        }
        news
    }
    fn summary(&self) -> String {
        let state = self.card.state();
        let mut parts: Vec<String> = Vec::new();
        for timer in &self.timers {
            parts.push(format!("{} {}", timer.name, self.time(timer)));
        }
        if parts.is_empty() {
            parts.push(self.words.none.clone());
        }
        parts.extend(state.words().map(Into::into));
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else { return };
        if key < PAUSE {
            self.chosen = Some(key);
            return;
        }
        let Some(i) = self.current() else { return };
        let Some(timer) = self.timers.get_mut(i) else {
            return;
        };
        self.change = Some(if key == MINUTE {
            let before = timer.part();
            // One that is over burns again, as high as a minute of it.
            timer.running |= timer.is_finished();
            timer.over = Duration::ZERO;
            timer.left += A_MINUTE;
            timer.total = timer.total.max(timer.left);
            if let Some(glow) = self.glow.get_mut(i) {
                let now = glow.grow.value() + timer.part() - before;
                glow.grow.snap_to(now);
            }
            TimerChange::Minute(i)
        } else if timer.is_finished() {
            self.timers.remove(i);
            self.glow.remove(i);
            self.chosen = None;
            TimerChange::Cleared(i)
        } else {
            timer.running = !timer.running;
            TimerChange::Running(i, timer.running)
        });
        // The buttons stay with the timer they were pressed for.
        if self.chosen.is_none() && !matches!(self.change, Some(TimerChange::Cleared(_))) {
            self.chosen = Some(i);
        }
    }

    /// Which timers there is room for, in their own order.
    fn choose(&mut self, room: usize) {
        self.shown = (0..self.timers.len()).collect();
        if self.shown.len() > room {
            let now = self.current();
            let timers = &self.timers;
            self.shown.sort_by_key(|&i| {
                let t = &timers[i];
                (Some(i) != now, t.is_finished(), !t.running, t.left)
            });
            self.shown.truncate(room);
            self.shown.sort_unstable();
        }
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), self.card.content(t));
        let disc = t.control_heights.md;
        let copy = font::line_height(a.copy);
        self.buttons = [Rect::ZERO; 2];
        self.columns = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, second);
                self.choose(3);
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.36).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                let wide = picture.x - s.s3 - inner.x;
                title = Rect::new(inner.x, inner.y, wide, font::line_height(a.display));
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, wide, copy);
                let y = inner.bottom() - disc;
                let gap = if ctx.compact { s.s4 } else { s.s2 };
                self.buttons = [0., disc + gap].map(|x| Rect::new(inner.x + x, y, disc, disc));
                let high = font::line_height(a.meta) + s.s3;
                self.columns = Rect::new(picture.x, picture.bottom() - high, picture.width, high);
                self.choose((picture.width / 48.) as usize);
            }
            GlanceSize::Large => {
                let high = ctx.control_height();
                let y = inner.bottom() - high;
                let half = (inner.width - s.s2) * 0.5;
                self.buttons = [0., half + s.s2].map(|x| Rect::new(inner.x + x, y, half, high));
                let rows = font::line_height(a.copy) + font::line_height(a.meta) + s.s3;
                self.columns = Rect::new(area.x, y - s.s3 - rows, area.width, rows);
                picture = Rect::new(area.x, area.y, area.width, self.columns.y - s.s2 - area.y);
                title = Rect::new(
                    picture.x + s.s3,
                    picture.y + s.s2,
                    picture.width - s.s6,
                    font::line_height(a.display),
                );
                detail = Rect::new(title.x, title.bottom(), title.width, copy);
                self.choose((area.width / 58.).min(5.) as usize);
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        for (i, place) in self.buttons.into_iter().enumerate() {
            if !place.is_empty() {
                self.card.part(BUTTON + i, place, ctx);
            }
        }
        self.rows = Rect::new(picture.x, picture.y, picture.width, picture.height);
        self.place_controls(picture, ctx);
    }
    fn place_controls(&mut self, picture: Rect, ctx: &UiContext<'_>) {
        self.controls.start();
        let on = self.usable();
        let now = self.current();
        if self.card.size() != GlanceSize::Small && self.shown.len() > 1 {
            let bottom = self.columns.bottom();
            for (n, &i) in self.shown.iter().enumerate() {
                let column = self.column(n);
                let timer = &self.timers[i];
                let name = [timer.name.clone(), self.time(timer), self.about(timer)];
                let place = Rect::new(column.x, picture.y, column.width, bottom - picture.y);
                let deed = Deed::Pick(now == Some(i));
                self.controls.add(i, place, name.join(", "), deed, on);
            }
        }
        let Some(timer) = now.and_then(|i| self.timers.get(i)) else {
            return;
        };
        let w = &self.words;
        let pause = match (timer.is_finished(), timer.running) {
            (true, _) => &w.clear,
            (_, true) => &w.button[0],
            _ => &w.button[1],
        };
        let live = self.counts();
        for (key, place, name) in [
            (MINUTE, self.buttons[0], &w.minute[0]),
            (PAUSE, self.buttons[1], pause),
        ] {
            let place = if ctx.compact {
                for_finger(place, ctx.theme.control_heights.touch)
            } else {
                place
            };
            let name = format!("{name}, {}", timer.name);
            self.controls.add(key, place, name, Deed::Press, live);
        }
    }
    /// The column of the timer that stands at place `n`.
    fn column(&self, n: usize) -> Rect {
        let r = self.columns;
        let wide = r.width / self.shown.len().max(1) as f32;
        Rect::new(r.x + wide * n as f32, r.y, wide, r.height)
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let size = self.card.size();
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let wall = n.step(if dark { 1 } else { 3 });
        let wall = wall.mix(state.tint(warm(t, 0.), t), if dark { 0.03 } else { 0.07 });
        c.fill_rect(r, wall);
        let small = size == GlanceSize::Small;
        // The table begins where the candles stand.
        let floor = match size {
            GlanceSize::Small => r.bottom() - r.height * 0.19,
            GlanceSize::Medium => self.columns.y - t.spacing.s3,
            GlanceSize::Large => r.bottom() - t.spacing.s6,
        };
        let table = Rect::new(r.x, floor - t.spacing.s2, r.width, r.height);
        c.fill_rect(table, n.step(if dark { 3 } else { 1 }));
        let now = self.current();
        let longest = self.timers.iter().map(|x| x.total).max();
        let longest = longest.unwrap_or_default().as_secs_f32().max(1.);
        let top = match size {
            GlanceSize::Large => r.y + t.spacing.s8 + t.spacing.s8,
            _ => r.y,
        };
        let room = floor - top;
        let mut stand: Vec<(usize, f32, f32, f32)> = Vec::new();
        if small {
            // The others stand behind the one that ends first.
            let others = self.shown.iter().copied().filter(|i| Some(*i) != now);
            for (i, x) in others.zip([0.17, 0.85]) {
                stand.push((i, r.x + r.width * x, floor - t.spacing.s1, room * 0.62));
            }
            if let Some(i) = now {
                stand.push((i, r.center().x, floor + t.spacing.s1, room));
            }
        } else {
            for (k, &i) in self.shown.iter().enumerate() {
                let x = self.column(k).center().x;
                stand.push((i, x, floor, room));
            }
        }
        // First all the light, so that it lies on the wall and not on a candle.
        for &(i, x, floor, room) in &stand {
            let lit = self.glow[i].lit.value();
            let height = self.height(i, longest) * room * TALL;
            let at = Point::new(x, floor - height - room * 0.16);
            let glow = state.tint(warm(t, 0.12), t);
            let strength = lit * if dark { 0.42 } else { 0.34 } * self.flicker(i, 0.04);
            let reach = room * if small { 0.95 } else { 0.8 };
            light(c, r, 0., at, Point::new(reach, reach), glow, strength);
            // And on the table.
            let on = Point::new(x, table.y + t.spacing.s2);
            let reach = Point::new(room * 0.6, t.spacing.s5);
            light(c, table, 0., on, reach, glow, strength * 0.9);
        }
        for (i, x, floor, room) in stand {
            let behind = small && now != Some(i);
            let color = data_color(t, [6, 4, 0, 5, 3, 1][i % 6]);
            let mut wax = color.to_oklch();
            wax.l = if dark { 0.7 } else { 0.76 };
            wax.c = wax.c.min(0.115);
            let mut wax = state.tint(Color::from_oklch(wax), t);
            let lit = self.glow[i].lit.value();
            if behind {
                wax = wax.mix(wall, 0.45);
            } else if dark {
                // Without its flame it stands in the dark.
                wax = wax.mix(wall, 0.4 * (1. - lit));
            }
            let candle = Candle {
                foot: Point::new(x, floor),
                width: (room * if small { 0.52 } else { 0.25 }).min(if small { 48. } else { 36. }),
                height: self.height(i, longest) * room * TALL,
                marks: self.marks(i),
                wax,
                lit,
                sway: self.sway * 1.3 + i as f32 * 2.1,
                breath: self.flicker(i, 0.07),
                known: state.has_value(),
                seed: i,
            };
            candle.paint(c, state, t);
        }
    }
    /// How high a candle is now, where 1 is a new one of the longest timer.
    fn height(&self, i: usize, longest: f32) -> f32 {
        let timer = &self.timers[i];
        if !self.card.state().has_value() {
            return 0.6;
        }
        // A short timer is a shorter candle, but never a stump. Alone in front it is one of its own.
        let whole = if self.card.size() == GlanceSize::Small {
            1.
        } else {
            0.62 + 0.38 * (timer.total.as_secs_f32() / longest).sqrt()
        };
        let part = timer.part() - self.glow[i].grow.value();
        whole * part.clamp(0., 1.)
    }
    /// Lines on the wax in even steps of time: their distance as a part of the whole height.
    fn marks(&self, i: usize) -> (f32, f32) {
        let total = self.timers[i].total.as_secs_f32() / 60.;
        let steps = [1., 2., 5., 10., 15., 30., 60., 120., 240.];
        let step = steps.into_iter().find(|s| total / s <= 6.).unwrap_or(480.);
        (step / total.max(0.01), self.timers[i].part())
    }
    /// The brightness of a flame around 1.
    fn flicker(&self, i: usize, by: f32) -> f32 {
        let at = self.sway + i as f32 * 1.7;
        1. + by * ((at * 5.3).sin() * 0.6 + (at * 8.9).sin() * 0.4)
    }

    fn paint_words(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let size = self.card.size();
        let state = self.card.state();
        let bold = FontWeight::SemiBold;
        let ink = state.ink(t);
        let timer = self.current().and_then(|i| self.timers.get(i));
        let (value, name) = match timer {
            Some(timer) => (self.time(timer), timer.name.clone()),
            None => (self.words.none.clone(), String::new()),
        };
        let place = self.card.drawn(TITLE);
        let big = if size == GlanceSize::Small {
            a.copy_lg
        } else {
            a.display
        };
        let wide = font::measure_text(&value, big, bold).width;
        let big = if wide > place.width {
            a.heading.min(big)
        } else {
            big
        };
        let value = match timer {
            Some(timer) => self.fitting(timer, (big, bold), place.width),
            None => value,
        };
        text(c, t, place, &value, (big, bold), ink, 0.);
        let about = timer
            .map(|timer| self.about(timer))
            .filter(|_| state.is_live());
        let regular = (a.copy, FontWeight::Regular);
        if let (GlanceSize::Large, Some(about)) = (size, &about) {
            // It stands on the same line as the number.
            let x = place.x + font::measure_text(&value, big, bold).width.ceil() + s.s2;
            let y = place.y + big * 0.13;
            let row = Rect::new(x, y, (place.right() - x).max(0.), place.height);
            text(c, t, row, about, regular, p.text.with_alpha(seen), 0.);
        }
        let row = self.card.drawn(DETAIL);
        match (size, timer) {
            (GlanceSize::Small, _) => self.card.paint_detail(c, row, &name, a.meta, p.muted, t),
            (GlanceSize::Medium, _) => {
                self.card.paint_detail(c, row, &name, a.copy, p.muted, t);
                let below = Rect::new(row.x, row.bottom() + s.s0_5, row.width, row.height);
                let muted = p.muted.with_alpha(seen);
                text(
                    c,
                    t,
                    below,
                    about.as_deref().unwrap_or(""),
                    regular,
                    muted,
                    0.,
                );
            }
            _ => self.card.paint_detail(c, row, &name, a.copy, p.text, t),
        }
        if size == GlanceSize::Small {
            return;
        }
        for (n, &i) in self.shown.iter().enumerate() {
            let column = self.column(n);
            let timer = &self.timers[i];
            let on = self.current() == Some(i);
            let ink = if on { ink } else { p.muted }.with_alpha(seen);
            let cell = column.inset(Insets::symmetric(s.s1, s.s1_5));
            let line = font::line_height(a.meta);
            if size == GlanceSize::Medium {
                let row = Rect::new(
                    column.x,
                    column.bottom() - line - s.s1_5,
                    column.width,
                    line,
                );
                let weight = if on { bold } else { FontWeight::Medium };
                let time = self.fitting(timer, (a.meta, weight), column.width - s.s0_5);
                text(c, t, row, &time, (a.meta, weight), ink, 0.5);
            } else {
                let high = font::line_height(a.copy);
                let row = Rect::new(cell.x, cell.y, cell.width, high);
                let time = self.fitting(timer, (a.copy, bold), cell.width);
                text(c, t, row, &time, (a.copy, bold), ink, 0.5);
                let row = Rect::new(cell.x, row.bottom(), cell.width, line);
                let muted = p.muted.with_alpha(seen);
                text(
                    c,
                    t,
                    row,
                    &timer.name,
                    (a.meta, FontWeight::Regular),
                    muted,
                    0.5,
                );
            }
        }
    }
    fn paint_buttons(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let Some(timer) = self.current().and_then(|i| self.timers.get(i)) else {
            return;
        };
        let live = self.counts();
        let look = |key| self.controls.look(self.id, key, ctx);
        let sign = if timer.running {
            Sign::Pause
        } else {
            Sign::Play
        };
        let w = &self.words;
        let done = timer.is_finished();
        match self.card.size() {
            GlanceSize::Small => {}
            GlanceSize::Medium => {
                let bold = (t.type_scale.meta, FontWeight::SemiBold);
                let place = self.card.drawn(BUTTON);
                sign_disc(c, place, look(MINUTE), None, live, t, |c, _, ink| {
                    text(c, t, place, &w.minute[1], bold, ink, 0.5);
                });
                let place = self.card.drawn(BUTTON + 1);
                sign_disc(c, place, look(PAUSE), None, live, t, |c, r, ink| {
                    if done {
                        draw_icon(c, r, IconName::Check, t.input_border_width(), ink);
                    } else {
                        draw_sign(c, r, sign, t.input_border_width(), ink);
                    }
                });
            }
            GlanceSize::Large => {
                let place = self.card.drawn(BUTTON);
                let calm = (look(MINUTE), None);
                word_button(c, place, (None, &w.minute[0]), calm, live, t, seen);
                let words = match (done, timer.running) {
                    (true, _) => &w.clear,
                    (_, true) => &w.button[0],
                    _ => &w.button[1],
                };
                let place = self.card.drawn(BUTTON + 1);
                let sign = (!done).then_some(sign);
                word_button(c, place, (sign, words), (look(PAUSE), None), live, t, seen);
            }
        }
    }
    /// The chosen column stands on a quiet field, with the ring of the keyboard around it.
    fn paint_choice(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        if self.card.size() == GlanceSize::Small || self.shown.len() < 2 {
            return;
        }
        for (n, &i) in self.shown.iter().enumerate() {
            let look: Look = self.controls.look(self.id, i, ctx);
            let field = self.column(n).inflate(-t.spacing.s0_5);
            let field = match self.card.size() {
                GlanceSize::Medium => field.inset(Insets {
                    top: -t.spacing.s0_5,
                    ..Insets::symmetric(t.spacing.s0_5, t.spacing.s0_5)
                }),
                _ => field,
            };
            let round = CornerRadii::all(t.radii.md);
            if self.current() == Some(i) {
                let fill = match self.card.size() {
                    GlanceSize::Medium => t.palette.surface,
                    _ => well(t),
                };
                c.fill_rounded_rect(field, round, fill.with_alpha(seen));
            } else if look.hover {
                c.fill_rounded_rect(field, round, t.palette.hover);
            }
            if look.focus {
                c.draw_focus_ring(field, round, t.focus_width, 0., t.palette.focus);
            }
        }
    }
}

/// A candle, seen a little from above.
struct Candle {
    foot: Point,
    width: f32,
    height: f32,
    /// The distance of the lines on it, and how much of the whole is left.
    marks: (f32, f32),
    wax: Color,
    lit: f32,
    sway: f32,
    breath: f32,
    known: bool,
    seed: usize,
}
impl Candle {
    /// How flat its round top looks.
    const FLAT: f32 = 0.17;

    fn paint(&self, c: &mut Canvas<'_>, state: &GlanceState, t: &Theme) {
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let shade = n.step(if dark { 1 } else { 12 });
        let (w, half) = (self.width, self.width * 0.5);
        let o = self.foot;
        // The dish.
        let dish = n.step(if dark { 6 } else { 1 });
        let below = Point::new(o.x, o.y + w * 0.1);
        oval(
            c,
            Point::new(below.x, below.y + w * 0.09),
            w * 0.92,
            0.2,
            shade.with_alpha(if dark { 0.6 } else { 0.16 }),
        );
        oval(c, below, w * 0.88, 0.24, dish.mix(shade, 0.16));
        oval(
            c,
            Point::new(o.x, below.y - w * 0.045),
            w * 0.88,
            0.22,
            dish,
        );
        let pale = self.wax.mix(paper(t), 0.42);
        let deep = self.wax.mix(shade, 0.3);
        // What has melted lies around its foot. At the end nothing else is left.
        let left = (self.height / (w * 0.5)).clamp(0., 1.);
        let pool = half * (1.32 - left * 0.22);
        oval(c, Point::new(o.x, o.y + 0.6), pool, 0.24, deep);
        oval(c, Point::new(o.x, o.y - 0.4), pool, 0.22, self.wax);
        let top = Point::new(o.x, o.y - self.height);
        if self.height > 1. {
            self.paint_body(c, top, (pale, deep), state, t);
        } else {
            oval(c, Point::new(o.x, o.y - 0.4), pool * 0.6, 0.2, pale);
        }
        if !self.known {
            return;
        }
        // The wick, bent like one that has burned.
        let ink = n.step(if dark { 6 } else { 11 });
        let wick = w * 0.2;
        let bend = Point::new(top.x + w * 0.02, top.y - wick * 0.6);
        let tip = Point::new(top.x + w * 0.06, top.y - wick);
        c.draw_line(top, bend, w * 0.055, ink);
        c.draw_line(bend, tip, w * 0.055, ink);
        if self.height <= 1. {
            self.paint_smoke(c, tip, t);
        }
        if self.lit > 0.01 {
            self.paint_flame(c, Point::new(top.x + w * 0.02, top.y - w * 0.06), state, t);
        }
    }
    fn paint_body(
        &self,
        c: &mut Canvas<'_>,
        top: Point,
        (pale, deep): (Color, Color),
        state: &GlanceState,
        t: &Theme,
    ) {
        const PARTS: usize = 30;
        let (w, half, o) = (self.width, self.width * 0.5, self.foot);
        // From the left each part covers the rest, so that no joint shows.
        for i in 0..PARTS {
            let from = i as f32 / PARTS as f32 * 2. - 1.;
            let mut points = Vec::with_capacity(PARTS * 2 + 2);
            let edge = |x: f32| (1. - x * x).max(0.).sqrt() * half * Self::FLAT;
            for k in i..=PARTS {
                let x = k as f32 / PARTS as f32 * 2. - 1.;
                points.push(Point::new(o.x + x * half, top.y + edge(x)));
            }
            for k in (i..=PARTS).rev() {
                let x = k as f32 / PARTS as f32 * 2. - 1.;
                points.push(Point::new(o.x + x * half, o.y + edge(x)));
            }
            // The light falls from the left.
            let x = from + 1. / PARTS as f32;
            let bright = (1. - ((x + 0.42) / 0.5).powi(2)).max(0.);
            let gone = ((x + 0.1) / 1.1).max(0.).powi(2);
            let color = self.wax.mix(pale, bright * 0.55).mix(deep, gone * 0.85);
            c.fill_polygon(&points, color);
        }
        // Lines in even steps of time, counted from the end.
        let (step, part) = self.marks;
        if part > 0. && step > 0. {
            let whole = self.height / part;
            for k in 1..12 {
                let far = step * k as f32;
                let y = o.y - far * whole;
                if far >= 0.99 || y < top.y + w * 0.16 {
                    break;
                }
                let at = |x: f32| {
                    let down = (1. - x * x).max(0.).sqrt() * half * Self::FLAT;
                    Point::new(o.x + x * half, y + down)
                };
                for i in 0..5 {
                    let x = |i: i32| 0.12 + 0.8 * i as f32 / 5.;
                    c.draw_line(at(x(i)), at(x(i + 1)), (w * 0.03).max(0.8), deep);
                }
            }
        }
        // Warm light shines through the wax below the flame.
        let body = Rect::new(o.x - half, top.y, w, self.height);
        if self.lit > 0. {
            let glow = state.tint(warm(t, 0.05).mix(paper(t), 0.3), t);
            let at = Point::new(top.x, top.y);
            let reach = Point::new(w * 1.1, w * 1.7);
            light(c, body, 0., at, reach, glow, 0.7 * self.lit * self.breath);
        }
        // Drops that ran down and became hard.
        let drops = [(-0.66_f32, 0.8), (0.46, 0.5), (-0.3, 0.3)];
        for (k, (x, long)) in drops.into_iter().enumerate() {
            let x = if self.seed % 2 == 1 { -x } else { x };
            let long = (long + 0.12 * ((self.seed * 7 + k * 3) % 5) as f32) * w * 0.62;
            let long = long.min(self.height * 0.62);
            let wide = w * (0.17 - 0.025 * k as f32);
            let down = (1. - x * x).max(0.).sqrt() * half * Self::FLAT;
            let r = Rect::new(
                o.x + x * half - wide * 0.5,
                top.y + down - wide,
                wide,
                long + wide,
            );
            let color = if x < 0. {
                pale
            } else {
                self.wax.mix(pale, 0.35)
            };
            let round = CornerRadii::all(wide * 0.5);
            c.fill_rounded_rect(
                Rect::new(r.x + wide * 0.18, r.y + wide * 0.12, r.width, r.height),
                round,
                deep.with_alpha(0.5),
            );
            c.fill_rounded_rect(r, round, color);
        }
        // The rim, and the melted wax inside it.
        oval(c, top, half, Self::FLAT, pale);
        let warmth = state.tint(warm(t, 0.).mix(paper(t), 0.45), t);
        let inside = self.wax.mix(deep, 0.35).mix(warmth, 0.75 * self.lit);
        let o = Point::new(top.x, top.y + w * 0.012);
        oval(c, o, half * 0.76, Self::FLAT * 0.95, inside);
    }
    /// What is left of the flame: a thin line of smoke that is gone before it is high.
    fn paint_smoke(&self, c: &mut Canvas<'_>, from: Point, t: &Theme) {
        const N: i32 = 36;
        let w = self.width;
        let ink = t.palette.muted;
        let at = |k: i32| {
            let y = k as f32 / N as f32;
            let bend = (y * 7.6 + self.sway * 0.9).sin() - (self.sway * 0.9).sin();
            Point::new(from.x + bend * w * 0.17 * y, from.y - y * w * 1.9)
        };
        // Thin layers, each higher than the one before, so that it fades without a joint.
        for layer in 1..=9 {
            let points: Vec<_> = (0..=N * layer / 9).map(at).collect();
            let shape = ribbon(&points, w * 0.075, true);
            c.fill_polygon(&shape, ink.with_alpha(0.075));
        }
    }
    fn paint_flame(&self, c: &mut Canvas<'_>, foot: Point, state: &GlanceState, t: &Theme) {
        let w = self.width;
        let swing = (self.sway * 1.9).sin() * 0.6 + (self.sway * 3.1).sin() * 0.4;
        let high = w * 0.86 * self.lit * (0.96 + 0.04 * self.breath * (self.sway * 4.3).sin());
        let leaf = |wide: f32, high: f32, up: f32| -> Vec<Point> {
            const N: i32 = 18;
            let side = |k: i32, sign: f32| {
                let y = k as f32 / N as f32;
                // Round below, pointed above.
                let x = (y.sqrt() * (1. - y).powf(0.85)) * 1.95 * wide * 0.5;
                let lean = swing * y * y * w * 0.075;
                Point::new(foot.x + sign * x + lean, foot.y - up - y * high)
            };
            let right = (0..=N).map(|k| side(k, 1.));
            right.chain((1..N).rev().map(|k| side(k, -1.))).collect()
        };
        let wide = w * 0.4 * (0.4 + 0.6 * self.lit);
        let dark = t.mode == ThemeMode::Dark;
        let tint = |color| state.tint(color, t);
        let outer = tint(warm(t, if dark { 0.3 } else { 0.38 }));
        let middle = tint(warm(t, 0.));
        c.fill_polygon(&leaf(wide * 1.18, high * 1.04, 0.), outer.with_alpha(0.45));
        c.fill_polygon(&leaf(wide, high, 0.), outer);
        c.fill_polygon(&leaf(wide * 0.76, high * 0.8, w * 0.015), middle);
        let core = middle.mix(paper(t), 0.75);
        c.fill_polygon(&leaf(wide * 0.46, high * 0.5, w * 0.05), core);
    }
}

impl Widget for TimerCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.lively = !ctx.theme.motion.reduced;
        if self.card.bounds().is_empty() {
            // At first everything is as it is, and nothing lights up or goes out.
            for i in 0..self.glow.len() {
                let aim = self.aim(&self.timers[i]);
                self.glow[i].lit.snap_to(aim);
            }
        }
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        // Says what is over, once, and without a hurry.
        let over = self.timers.iter().filter(|t| t.is_finished());
        let over: Vec<_> = over
            .map(|t| format!("{} {}", t.name, self.words.done))
            .collect();
        let over = crate::untrusted::display_text(&over.join(", ")).into_owned();
        let edge = GlanceCard::margin(ctx.theme);
        // Below everything that can be pressed.
        let high = edge * 0.5;
        let row = Rect::new(r.x + edge, r.bottom() - high, r.width - edge * 2., high);
        let news = LayoutNode::new(self.news, &over, WidgetRole::Text, row).with_semantics(
            Semantics::new(AccessRole::Status)
                .named(&over)
                .live(LivePoliteness::Polite),
        );
        let mut children = self.controls.nodes();
        if !over.is_empty() {
            children.push(news);
        }
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        self.paint_choice(c, ctx, seen);
        self.paint_words(c, t, seen);
        self.paint_buttons(c, ctx, seen);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves()
            || self.burns()
            || (self.counts() && self.timers.iter().any(NamedTimer::is_finished))
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.moves() {
            None
        } else if self.burns() {
            Some(if self.lively { FRAME } else { 200. })
        } else {
            // Only "2 min ago" changes, once a minute.
            let next = |t: &NamedTimer| 60_000. - (t.over.as_millis() % 60_000) as f32;
            let over = self.timers.iter().filter(|t| t.is_finished());
            over.map(next).reduce(f32::min)
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.counts() {
                response.needs_repaint |= self.count(dt_ms.max(0.));
            }
        }
        for i in 0..self.glow.len() {
            let aim = self.timers.get(i).map_or(0., |t| self.aim(t));
            let glow = &mut self.glow[i];
            response = response.merge(tick(&mut glow.lit, aim, e, ctx.theme));
            response = response.merge(tick(&mut glow.grow, 0., e, ctx.theme));
        }
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_time_takes_a_shorter_form_before_it_would_be_cut() {
        let hours = |h: u64, m: u64| Duration::from_secs(h * 3600 + m * 60 + 40);
        let card = TimerCard::new([]);
        let font = (12., FontWeight::SemiBold);
        let wide = |words: &str| font::measure_text(words, font.0, font.1).width.ceil();
        for (left, full, short, least) in [
            (hours(1, 12), "1:12:40", "1 h 12", "1 h"),
            (hours(1, 2), "1:02:40", "1 h 02", "1 h"),
            (hours(23, 59), "23:59:40", "23 h 59", "23 h"),
        ] {
            let timer = NamedTimer::new("Roast", left);
            assert_eq!(card.fitting(&timer, font, wide(full)), full);
            assert_eq!(card.fitting(&timer, font, wide(full) - 1.), short);
            assert_eq!(card.fitting(&timer, font, wide(short) - 1.), least);
        }
        let soon = NamedTimer::new("Pasta", hours(0, 59));
        assert_eq!(card.fitting(&soon, font, 0.), "59:40", "minutes always fit");
    }
}
