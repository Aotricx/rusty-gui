use super::Make;
use rusty_gui::{civil::TimeZone, prelude::*};
use std::time::Duration;

const fn minutes(m: u64, s: u64) -> Duration {
    Duration::from_secs(m * 60 + s)
}

fn timers(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        TimerCard::new([
            NamedTimer::new("Pasta", minutes(10, 0)).with_left(minutes(4, 32)),
            NamedTimer::new("Dough", minutes(45, 0)).with_left(minutes(31, 8)),
            NamedTimer::new("Tea", minutes(4, 0)).finished(minutes(2, 0)),
            NamedTimer::new("Roast", minutes(90, 0))
                .with_left(minutes(72, 40))
                .paused(),
        ])
        .with_size(size)
        .with_state(state),
    )
}
/// All of them are over, but for one that waits.
fn tea(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        TimerCard::new([
            NamedTimer::new("Tea", minutes(4, 0)).finished(minutes(2, 0)),
            NamedTimer::new("Laundry", minutes(50, 0)).finished(minutes(12, 0)),
        ])
        .with_size(size)
        .with_state(state),
    )
}

fn work_days() -> NextAlarm {
    NextAlarm::new(420, minutes(432, 0))
        .named("Work days")
        .with_bedtime(1380)
        .then("Tue 7:00 AM")
}
fn alarm(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        AlarmCard::new(work_days())
            .with_size(size)
            .with_state(state),
    )
}
fn skipped(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: no alarm at all.
    let alarm = state.is_live().then(work_days);
    let card = AlarmCard::new(alarm).with_stage(AlarmStage::Skipped);
    Box::new(card.with_size(size))
}
fn ringing(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let alarm = NextAlarm::new(420, Duration::ZERO)
        .named("Work days")
        .then("Tue 7:00 AM");
    let card = AlarmCard::new(alarm).with_stage(AlarmStage::Ringing);
    Box::new(card.with_size(size).with_state(state))
}

/// A family and a team around the world, at 7:30 in the evening at home.
pub fn places() -> WorldHours {
    let at = 1_772_994_600;
    let place = |name: &str, hours: i32| LocalClock::new(name, &TimeZone::fixed(hours * 3600), at);
    WorldHours::new(
        at,
        [
            place("Home", 1).with_call_window(480, 1320),
            place("Mum", -5),
            place("Ada", 9).with_call_window(480, 1260),
            place("Studio", 5),
        ],
    )
}
fn world(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(places().with_size(size).with_state(state))
}
/// The same places nine hours later, as a hand left them.
fn world_later(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let mut card = places().with_size(size).with_state(state);
    card.set_shift(9 * 3600);
    Box::new(card)
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("timers", timers),
    ("timers-done", tea),
    ("alarm", alarm),
    ("alarm-skipped", skipped),
    ("alarm-ringing", ringing),
    ("world-hours", world),
    ("world-hours-later", world_later),
];
