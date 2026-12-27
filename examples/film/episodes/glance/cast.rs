//! The cards: the eight that tell the day, driven as an app and a hand would, and the others.
use super::{Any, plan::*};
use crate::{gallery, kit::actor::Actor, kit::motion::*};
use rusty_gui::{Forecast, SimpleDate, prelude::*};
use std::time::Duration;

/// Free room around a card, for its shadow.
pub const AROUND: f32 = 48.;
/// How long a card takes to grow, in seconds.
pub const SLOW: f32 = 0.46;

pub struct Cast {
    actors: Vec<Any>,
    ends: [(f32, f32); 8],
    alarm: Shared<AlarmCard>,
    way: Shared<Navigation>,
    lock: Shared<DoorLock>,
    warmth: Shared<Thermostat>,
    heart: Shared<HeartRate>,
    music: Shared<NowPlaying>,
    summer: Shared<CountdownCard>,
    left: u32,
}
const fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}
/// The day that is `n` days before the island.
fn before(n: u32) -> SimpleDate {
    let (month, day) = if n < 21 { (5, 21 - n) } else { (4, 51 - n) };
    SimpleDate {
        year: 2027,
        month,
        day: day as u8,
    }
}
/// A day that begins at seven: fog, some sun, and rain in the evening.
fn weather() -> WeatherCard {
    WeatherCard::new((0..24).map(|i| {
        let at = (7 + i) % 24;
        let (sky, rain) = match at {
            7 | 8 => (Sky::PartlyCloudy, 5),
            9..=15 => (Sky::Clear, 0),
            16 | 17 | 23 => (Sky::Cloudy, 30),
            18 | 22 => (Sky::Rain, 65),
            19..=21 => (Sky::Rain, 90),
            _ => (Sky::Clear, 5),
        };
        let far = (f64::from(at) - 15.).abs();
        let warm = far.min(24. - far) / 12. * std::f64::consts::PI;
        let degrees = 19. - 11. * (1. - warm.cos()) * 0.5;
        Forecast::new("Fern Bay", at, degrees, sky)
            .with_daylight(6 * 60 + 20, 20 * 60 + 10)
            .with_feels_like(degrees - 2.)
            .with_rain_chance(rain)
            .with_range(8., 19.)
    }))
}
impl Cast {
    pub fn new(plan: &Board, theme: &Theme) -> Self {
        let rings = NextAlarm::new(420, Duration::ZERO)
            .named("Work days")
            .then("Tomorrow 7:00 AM");
        let alarm = shared(AlarmCard::new(rings).with_stage(AlarmStage::Ringing));
        let way = shared(gallery::travel::navigation());
        let lock = shared(
            DoorLock::new("Front door", LockState::Unlocked)
                .with_since(7 * 60 + 52)
                .with_log([
                    LockEntry::new(7 * 60 + 52, "You unlocked"),
                    LockEntry::new(1362, "Ada locked"),
                ]),
        );
        let periods = [
            ClimatePeriod::new(390, 21., "Morning"),
            ClimatePeriod::new(540, WARM.0, "Away"),
            ClimatePeriod::new(1110, WARM.1, "Evening"),
            ClimatePeriod::new(1350, 17., "Night"),
        ];
        let warmth = shared(
            Thermostat::new("Living room", WARM.0)
                .with_now(18.)
                .with_humidity(46)
                .with_fan(false)
                .with_plan(periods, 1050),
        );
        let mut heart = gallery::body::heart(GlanceSize::Small).with_beats([HEART * 1000.; 12]);
        heart.set_size(None);
        heart.set_bpm(120);
        let heart = shared(heart);
        let track = PlayingTrack::new("Low Tide", "Paper Harbour")
            .with_album("Slow Weather")
            .with_length(secs(235))
            .with_peaks(gallery::home::song());
        let music = shared(
            NowPlaying::new(track)
                .with_playing(false)
                .with_position(secs(84))
                .with_liked(true),
        );
        let day = BigDay::new("Island summer", before(0))
            .with_kind(BigDayKind::Holiday)
            .since(SimpleDate {
                year: 2027,
                month: 2,
                day: 1,
            });
        let summer = shared(CountdownCard::new(before(DAY_COUNT), [day]));

        let eight: [Box<dyn Widget>; 8] = [
            Box::new(alarm.clone()),
            Box::new(weather()),
            Box::new(way.clone()),
            Box::new(lock.clone()),
            Box::new(warmth.clone()),
            Box::new(heart.clone()),
            Box::new(music.clone()),
            Box::new(summer.clone()),
        ];
        let actor = |widget, (w, h)| Actor::with_room(widget, theme, w, h, AROUND);
        let small = body(GlanceSize::Small);
        let mut actors: Vec<Any> = eight.map(|w| actor(w, small)).into();
        let samples = gallery::samples();
        for (name, home) in plan.others {
            if let Some((_, make)) = samples.iter().find(|s| s.0 == *name) {
                actors.push(actor(make(home.2, GlanceState::Live), body(home.2)));
            }
        }
        Self {
            actors,
            ends: plan.day.map(|home| body(home.2)),
            alarm,
            way,
            lock,
            warmth,
            heart,
            music,
            summer,
            left: DAY_COUNT,
        }
    }
    pub fn actor(&mut self, i: usize) -> &mut Any {
        &mut self.actors[i]
    }
    /// The rectangle one of the eight has now.
    pub fn size(&self, i: usize) -> (f32, f32) {
        let host = &self.actors[i].host;
        (
            host.width as f32 - 2. * AROUND,
            host.height as f32 - 2. * AROUND,
        )
    }
    /// Gives every card its rectangle: it grows in its own way, and goes home smoothly.
    fn resize(&mut self, t: f32) {
        for i in 0..8 {
            let (m, l) = grows(i);
            let small = body(GlanceSize::Small);
            let large = body(GlanceSize::Large);
            // Steps of a sixtieth do not add up exactly.
            let (w, h) = if t < m - 1e-3 {
                small
            } else if t < l - 1e-3 {
                body(GlanceSize::Medium)
            } else {
                let k = glide(span(t, goes(i), goes(i) + 0.8));
                let to = self.ends[i];
                (mix(large.0, to.0, k), mix(large.1, to.1, k))
            };
            let host = &mut self.actors[i].host;
            host.width = (w + 2. * AROUND).round() as u32;
            host.height = (h + 2. * AROUND).round() as u32;
        }
    }
    pub fn act(&mut self, t: f32, dt: f32) {
        let now = |at: f32| t >= at - 1e-4 && t - dt < at - 1e-4;
        self.resize(t);
        for touch in &TOUCHES {
            let (x, y) = place(touch, t);
            let pos = Point::new(AROUND + x, AROUND + y);
            let actor = &mut self.actors[touch.card];
            if now(touch.press) {
                actor.host.layout();
                actor.press(pos);
            } else if now(touch.free) {
                actor.release(pos);
                actor.point(Point::new(-50., -50.));
            } else if t > touch.press && t < touch.free {
                actor.point(pos);
            }
        }
        // What an app does when it is asked.
        if self.alarm.borrow_mut().take_change().is_some() {
            let next = NextAlarm::new(420, secs(24 * 3600))
                .named("Work days")
                .with_bedtime(1380);
            let mut alarm = self.alarm.borrow_mut();
            alarm.set_alarm(next);
            alarm.set_stage(AlarmStage::Set);
        }
        if self.lock.borrow_mut().take_change().is_some() {
            self.lock.borrow_mut().set_lock(LockState::Locking);
        }
        if now(LOCKED) {
            let mut lock = self.lock.borrow_mut();
            lock.set_lock(LockState::Locked);
            lock.set_since(Some(520));
            lock.set_log([
                LockEntry::new(520, "You locked"),
                LockEntry::new(7 * 60 + 52, "You unlocked"),
            ]);
        }
        if self.warmth.borrow_mut().take_change().is_some() {
            let mut warmth = self.warmth.borrow_mut();
            warmth.set_activity(ClimateActivity::Heating);
        }
        if t > DIAL.1 {
            let warm = 18. + 0.4 * f64::from(t - DIAL.1);
            self.warmth.borrow_mut().set_now(Some(warm.min(21.)));
        }
        if self.music.borrow_mut().take_change().is_some() || now(PLAY + 0.12) {
            self.music.borrow_mut().set_playing(true);
        }
        // On the road, a little faster than in life.
        if t > AT[WAY] - 1. {
            let mut way = self.way.borrow_mut();
            let gone = 560. + 60. * (t - AT[WAY]).min(9.);
            way.set_progress(gone);
            let left = (way.route_length() - gone).max(0.);
            let minutes = (left / 180.).ceil().max(1.);
            let left = (left / 10.).round() * 10.;
            way.set_summary(
                format!("{minutes:.0} min"),
                format!("{left:.0} m  ·  8:20 AM"),
            );
        }
        if t > AT[RUN] - 1. && (t / HEART).floor() > ((t - dt) / HEART).floor() {
            self.heart.borrow_mut().beat(HEART * 1000.);
        }
        let left = days(t);
        if left != self.left {
            self.left = left;
            self.summer.borrow_mut().set_today(before(left));
        }
        for (i, actor) in self.actors.iter_mut().enumerate() {
            // Nobody moves before he is seen.
            let from = AT.get(i).map_or(BOARD - 1., |at| at - 1.);
            // A card needs 0.24 s for a new size. Here its time goes slower then, to be seen.
            let grows = i < 8 && {
                let (m, l) = grows(i);
                let on = |at: f32| (at - 1e-3..at + SLOW).contains(&t);
                on(m) || on(l)
            };
            if t >= from {
                actor.tick(if grows { dt * 0.24 / SLOW } else { dt });
            }
        }
    }
}
/// Where a finger is on its large card at `t`.
pub fn place(touch: &Touch, t: f32) -> (f32, f32) {
    let k = glide(span(t, touch.drag.0, touch.drag.1));
    if touch.card == WARMTH {
        // Along the arc of the dial, from one temperature to the other.
        let value = mix(WARM.0 as f32, WARM.1 as f32, k);
        let part = (value - 10.) / 20.;
        let turn = (part * 2. - 1.) * 0.28 * std::f32::consts::TAU;
        return (170. + 102. * turn.sin(), 128. - 102. * turn.cos());
    }
    (
        mix(touch.from.0, touch.to.0, k),
        mix(touch.from.1, touch.to.1, k),
    )
}
/// The light a card gives to the room.
pub fn glow(i: usize) -> Color {
    let hex = [
        "#ff9a3d", "#6fb4ff", "#3d8bff", "#22b8a6", "#ff7a2e", "#ff3f6b", "#d65be0", "#ffb347",
    ][i];
    Color::from_hex(hex).unwrap_or(Color::WHITE)
}
/// The color of the hour beside what is said, dark enough or light enough to be read.
pub fn ink(said: usize, light: bool) -> Color {
    let card = [0, 1, 2, 3, 3, 4, 5, 6, 7][said];
    let mut color = glow(card).to_oklch();
    color.l = if light { 0.52 } else { 0.8 };
    Color::from_oklch(color)
}
