use super::Make;
use rusty_gui::prelude::*;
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

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[("timers", timers), ("timers-done", tea)];
