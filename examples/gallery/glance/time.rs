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

/// What comes first today, a call after lunch and the afternoon.
pub fn day<const N: usize>(first: [(&str, u16, u16, &str); N]) -> Vec<Meeting> {
    let date = SimpleDate {
        year: 2027,
        month: 3,
        day: 8,
    };
    let later = [
        ("Budget", 795, 840, ""),
        ("Ada and Sam", 870, 900, ""),
        ("Walk with Kim", 960, 1005, "Mill Park"),
    ];
    let all = first.into_iter().chain(later);
    all.filter_map(|(title, from, to, place)| {
        let meeting = Meeting::new(title, title, date, from, to)?;
        Some(match place {
            "" => meeting.online(),
            place => meeting.with_location(place),
        })
    })
    .collect()
}
/// Ten to ten, with a walk to the first one and a call at the same time.
fn meeting(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let day = day([
        ("Design review", 625, 685, "Harbor House"),
        ("Standup", 645, 660, ""),
    ]);
    Box::new(
        NextMeeting::new(590, day)
            .with_travel("Design review", minutes(18, 0))
            .with_size(size)
            .with_state(state),
    )
}
/// A call that begins in four minutes.
fn call(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let day = day([("Weekly call", 660, 690, "")]);
    Box::new(NextMeeting::new(656, day).with_size(size).with_state(state))
}
/// Prices of a day that never was, every five minutes from nine to `until`.
pub fn prices(from: f64, slope: f64, until: u16) -> impl Iterator<Item = (u16, f64)> {
    (540..=until).step_by(5).map(move |minute| {
        let x = f64::from(minute - 540) / 60.;
        let waves = (x * 1.7).sin() * 0.55 + (x * 4.3 + 1.).sin() * 0.28 + (x * 9.1).sin() * 0.12;
        (minute, from + slope * x + waves - 0.236)
    })
}
fn ticker(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        TickerCard::new("Lantern Works", 84.2)
            .with_symbol("LNTN")
            .with_day(prices(84.2, 0.42, 875))
            .with_holding(12.)
            .with_delay("15 min late")
            .with_size(size)
            .with_state(state),
    )
}
/// After the last trade of a day that went down.
fn ticker_closed(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        TickerCard::new("Harbor Boats", 31.6)
            .with_symbol("HBOT")
            .with_day(prices(31.6, -0.17, 1050))
            .with_stage(MarketStage::Closed("Opens Mon 9:00".into()))
            .with_size(size)
            .with_state(state),
    )
}

fn budget(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let words = BudgetWords {
        money: |v| format!("{}${:.0}", if v < 0. { "−" } else { "" }, v.abs()),
        ..BudgetWords::default()
    };
    Box::new(
        BudgetCard::new(1180., 12)
            .with_planned(50.)
            .with_bills([
                ComingBill::new("Rent", 620., 4),
                ComingBill::new("Phone", 24., 8),
            ])
            .with_words(words)
            .with_size(size)
            .with_state(state),
    )
}
const fn on(month: u8, day: u8) -> SimpleDate {
    SimpleDate {
        year: 2027,
        month,
        day,
    }
}
fn countdown(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        CountdownCard::new(
            on(4, 8),
            [
                BigDay::new("Island summer", on(5, 21))
                    .with_kind(BigDayKind::Holiday)
                    .since(on(2, 1)),
                BigDay::new("Sam turns 30", on(6, 12)).with_kind(BigDayKind::Party),
                BigDay::new("New home", on(9, 1)).with_kind(BigDayKind::Home),
            ],
        )
        .with_size(size)
        .with_state(state),
    )
}
/// Six days before a race, and the day itself beside it.
fn countdown_near(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let (kind, date) = match state.is_live() {
        true => (BigDayKind::Goal, on(4, 14)),
        false => (BigDayKind::Party, on(4, 8)),
    };
    let day = BigDay::new("Coast run", date).with_kind(kind);
    Box::new(CountdownCard::new(on(4, 8), [day]).with_size(size))
}

fn game(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        ScoreCard::new(
            MatchScore::new("2nd half", "Harbor", 2, "Ridge", 1).with_time_left(minutes(23, 0)),
        )
        .with_progress(0.74)
        .with_moments([
            MatchMoment::new(1, 0.13, "12'", "Ito"),
            MatchMoment::new(0, 0.42, "38'", "Moreau"),
            MatchMoment::new(0, 0.68, "61'", "Okafor"),
        ])
        .with_size(size)
        .with_state(state),
    )
}
/// Before a match, and one that is over beside it.
fn game_before(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let (phase, score) = match state.is_live() {
        true => (
            MatchPhase::Before(minutes(84, 0)),
            MatchScore::new("Cup final", "Harbor", 0, "Ridge", 0),
        ),
        false => (
            MatchPhase::Finished,
            MatchScore::new("Full time", "Harbor", 3, "Ridge", 1),
        ),
    };
    Box::new(ScoreCard::new(score).with_phase(phase).with_size(size))
}

/// Copper on a lively afternoon.
pub fn copper() -> OrderBook {
    let closes: [f64; 24] = [
        94.2, 94.9, 94.4, 95.6, 96.3, 95.8, 95.1, 95.9, 97.2, 97.9, 97.3, 98.4, 99.1, 98.2, 97.6,
        98.8, 99.6, 100.7, 100.1, 99.4, 100.3, 101.5, 101.1, 101.8,
    ];
    let mut open = 93.6;
    let candles = closes.iter().enumerate().map(|(i, close)| {
        let wick = |n: usize| 0.2 + 0.55 * ((i * 7 + n * 5) % 10) as f64 / 10.;
        let (high, low) = (close.max(open) + wick(1), close.min(open) - wick(2));
        PriceCandle::new(std::mem::replace(&mut open, *close), high, low, *close)
    });
    let level = |i: usize, sign: f64| {
        // A few large orders stand at round prices.
        let wall = if i % 7 == 5 { 190. } else { 0. };
        let size = 34. + 9. * i as f64 + ((i * 37) % 53) as f64 + wall;
        (101.8 + sign * (0.05 + 0.24 * i as f64), size)
    };
    OrderBook::new("Copper", candles)
        .with_book(
            (0..24).map(|i| level(i, -1.)),
            (0..15).map(|i| level(i + 2, 1.)),
        )
        .with_before(97.4)
}
fn order_book(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(copper().with_size(size).with_state(state))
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
    ("meeting", meeting),
    ("meeting-call", call),
    ("ticker", ticker),
    ("ticker-closed", ticker_closed),
    ("order-book", order_book),
    ("budget", budget),
    ("countdown", countdown),
    ("countdown-near", countdown_near),
    ("match", game),
    ("match-before", game_before),
];

/// Moments that a picture of the board does not show, for a look at them.
#[allow(dead_code)]
pub const MOMENTS: &[(&str, Make)] = &[
    ("order-buy", |size, state| {
        let mut card = copper().with_size(size).with_state(state);
        card.set_looked_at(420.);
        Box::new(card)
    }),
    ("order-closed", |size, state| {
        let card = copper().with_closed("Opens Monday at 9:00");
        Box::new(card.with_size(size).with_state(state))
    }),
];
