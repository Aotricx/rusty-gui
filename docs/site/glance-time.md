# Glance cards for time and money

```demo
route: glance-time
title: Time and money cards
size: l
caption: Choose a candle and add a minute to it.
```

| You want to | Use |
| --- | --- |
| Run several timers at once | [`TimerCard`](#timercard) |
| See when the next alarm rings, skip it once or snooze | [`AlarmCard`](#alarmcard) |
| Know who can be called now, in several places | [`WorldHours`](#worldhours) |
| See when the next meeting starts and when to leave | [`NextMeeting`](#nextmeeting) |
| See what something costs, how its day went and what a holding is worth | [`TickerCard`](#tickercard) |
| See who buys and sells, and what a large order would cost | [`OrderBook`](#orderbook) |
| Know what may still be spent until payday | [`BudgetCard`](#budgetcard) |
| Look forward to a day that matters | [`CountdownCard`](#countdowncard) |
| Follow a match, before it, live and after it | [`ScoreCard`](#scorecard) |

Every card has a small, a medium and a large layout. `with_size` fixes one. Without
it the rectangle decides. All values come from your app, and the card reports what a
person wants.

Tab goes through the controls of a card. `with_state` marks a reading that is old,
missing or not connected. A card that is not connected takes no orders.

## TimerCard

Several timers as candles. Each is as high as the time it has left, and its flame goes
out when it waits.

```shot
name: widget-timers
frame: window
alt: Four candles on a table with the time each has left below it. Two burn, one has melted down and is done, one waits without a flame
```

```rust
use rusty_gui::{NamedTimer, TimerCard, TimerChange};
use std::time::Duration;

let mut card = TimerCard::new([
    NamedTimer::new("Pasta", Duration::from_secs(600)).with_left(Duration::from_secs(272)),
    NamedTimer::new("Dough", Duration::from_secs(2700)),
    NamedTimer::new("Tea", Duration::from_secs(240)).finished(Duration::from_secs(120)),
]);
// The card shows the one that ends first until a person chooses another.
assert_eq!(card.current(), Some(0));

match card.take_change() {
    Some(TimerChange::Minute(i)) => println!("{} has a minute more", card.timers()[i].name()),
    Some(TimerChange::Running(i, on)) => println!("timer {i} runs: {on}"),
    Some(TimerChange::Cleared(i)) => println!("remove timer {i} from your list too"),
    None => {}
}
```

The card counts on by itself. Give it the true times with `set_timers` when your app
starts, and after the computer slept. It makes no sound. When a timer is over, its
candle is melted down, a screen reader says so once, and the next timer takes its place
on the card. Your app decides about a sound or a notification.

Lines on the wax stand for even steps of time, one to six of them on a new candle.
`TimerWords` holds every word and how a length of time is written. A long
time is written shorter where it is narrow, as 1 h 12 for 1:12:40, and is never cut.

Small shows the timer that ends first, in front of two others. Medium and Large show up
to five side by side, those that end first when there are more. A screen reader hears
all of them.

Press a candle to choose it, then add a minute, let it wait or clear it. With the
keyboard, Tab reaches the row, the arrow keys go from one candle to the next, and Tab
goes on to the buttons.

## AlarmCard

The next alarm on a clock beside the bed. The blue part of its dial is the sleep that is
left.

```shot
name: widget-alarm
frame: window
alt: An alarm clock on a table at night. A blue part of its dial reaches from now to the alarm at 7, and the card says that it is in 7 hours and 12 minutes
```

```rust
use rusty_gui::{AlarmCard, AlarmChange, AlarmStage, NextAlarm};
use std::time::Duration;

let monday = NextAlarm::new(7 * 60, Duration::from_secs(25_920))
    .named("Work days")
    .with_bedtime(23 * 60)
    .then("Tue 7:00 AM");
let mut card = AlarmCard::new(monday);

// Your alarm rings, and the card shows it.
card.set_stage(AlarmStage::Ringing);

match card.take_change() {
    Some(AlarmChange::Skip(once)) => println!("leave it out once: {once}"),
    Some(AlarmChange::Snooze) => println!("ring again later, then call set_alarm"),
    Some(AlarmChange::Stop) => println!("be quiet"),
    None => {}
}
```

Pass `None` when there is no alarm. The card counts on by itself, but it never rings:
your app does, and says so with `set_stage`. After a snooze, give it the new alarm with
`set_alarm`.

With `with_bedtime` the sleep begins at bedtime. During the night only what is left of
it counts. Times are minutes after midnight and are written in the format of the
person's language.

A skipped alarm wears a cap over its bells, and the button takes that back. While it
rings, the main button snoozes and a second one in Medium and Large stops it. Tab goes
through the buttons, Enter and Space press them.

## WorldHours

Several places on one small planet. Up is noon and down is midnight, and each house
stands where its clock is. Light in the windows means that somebody can be called.

```shot
name: widget-world-hours
frame: window
alt: A small round planet between a day sky above and a night sky below. Four houses stand on it at their local time, two of them with light in the windows, and a list says the time in each place
```

```rust
use rusty_gui::{LocalClock, WorldHours, civil::{TimeZone, unix_now}};

let now = unix_now();
let place = |name, hours: i32| LocalClock::new(name, &TimeZone::fixed(hours * 3600), now);
let mut card = WorldHours::new(now, [
    // The first place is the person's own.
    place("Home", 1).with_call_window(8 * 60, 22 * 60),
    place("Mum", -5),
    place("Ada", 9),
]);

// The same places three hours later.
card.set_shift(3 * 3600);
println!("{} can talk then", card.reachable());
```

Drag the planet, or the line below it, to go through half a day in both directions. The
button goes back to now. With the keyboard, Left and Right move the time by half an
hour, and Home and End go to the ends.

A `LocalClock` knows its time zone with the change to summer time, and the hours for
calls: 9:00 to 20:00 without `with_call_window`. A place on another date than the first
one says so. Medium and Large list four places, and the planet carries all of them.

The clock goes on by itself. Call `set_now` after the computer slept.
[`WorldClock`](scenes.md#worldclock) is the panel with a clock face for each place.

## NextMeeting

The day comes along a road, and each meeting is a sign over it. The nearer a sign is, the
sooner the meeting starts.

```shot
name: widget-meeting
frame: window
alt: A road through green fields with two signs side by side over its lanes. The line in the middle turns orange where it is time to leave, and the card says 35 minutes, leave in 17 minutes
```

```rust
use rusty_gui::{Meeting, MeetingAction, NextMeeting, SimpleDate};
use std::time::Duration;

let today = SimpleDate { year: 2027, month: 3, day: 8 };
let review = Meeting::new("review", "Design review", today, 625, 685)
    .expect("a time of the day")
    .with_location("Harbor House");
let call = Meeting::new("call", "Weekly call", today, 795, 840)
    .expect("a time of the day")
    .online();

// It is ten to ten, and the way takes 18 minutes.
let mut card = NextMeeting::new(590, [review, call])
    .with_travel("review", Duration::from_secs(18 * 60));
assert_eq!(card.current(), Some("review"));

match card.take_action() {
    Some(MeetingAction::Join(id)) => println!("open the call of {id}"),
    Some(MeetingAction::Route(id)) => println!("show the way to {id}"),
    None => {}
}
```

It takes the same [`Meeting`](widgets.md) as the agenda. Give it those of one day, and
the time in minutes after midnight. Meetings a person declined are left out.

While a meeting runs the card shows it with its end, and ten minutes before the next one
that one takes its place. Meetings at the same time stand side by side on their own
lanes, and the road is painted for as long as each one takes.

Without `with_travel` nothing is said about leaving. The button joins a meeting that is
`online`, or shows the way to one with a travel time, and becomes strong ten minutes
before it is time. Large lists three more meetings and counts the rest.

The minutes run down by themselves. Call `set_now` after the computer slept, and
`set_travel` when the traffic changed.

## TickerCard

Yesterday's price is the level of the sea. Where the day went up there is land, and where
it went down the land lies under water.

```shot
name: widget-ticker
frame: window
alt: A green ridge that rises out of a blue sea under a low sun, with a mark at its end for the newest price. The card says 86.30, plus 2.5 percent, 15 minutes late
```

```rust
use rusty_gui::{MarketStage, TickerCard};

let mut card = TickerCard::new("Lantern Works", 84.20)
    .with_symbol("LNTN")
    // When trading begins and ends, in minutes after midnight.
    .with_hours(540, 1050)
    .with_day([(540, 84.20), (600, 84.90), (660, 85.70)])
    .with_holding(12.0)
    .with_delay("15 min late");

card.push(665, 86.10);
assert_eq!(card.price(), Some(86.10));

// The last price of the day stands from here on.
card.set_stage(MarketStage::Closed("Opens Mon 9:00".into()));
```

Drag over the picture to read the price of an earlier minute. The newest one comes back
when the finger leaves. With the keyboard, Left and Right go from price to price, Home to
the first and End to the newest.

`with_delay` puts your words on the picture in every size, and so does a closed market.
Without prices the card shows a dash. The sun goes down with the trading day, so a morning
and an evening look different.

The large layout tells the lowest and the highest price of the day. With `with_holding`
it also tells what the holding is worth and what that won or lost today. `TickerWords`
holds the words and the formats for prices and percent. The card gives no advice.

## OrderBook

The candles of a market, with the orders that wait beside them on the same scale of prices:
sellers above the price, buyers below it.

```shot
name: widget-order-book
frame: window
alt: Candles of a price for copper that rises, with red bars of sellers above the last price and green bars of buyers below it
```

```rust
use rusty_gui::{OrderBook, PriceCandle};

let mut book = OrderBook::new("Copper", [
    PriceCandle::new(101.2, 102.4, 100.9, 102.1),
    PriceCandle::new(102.1, 102.6, 101.7, 101.8),
])
.with_book([(101.7, 40.), (101.5, 90.)], [(101.9, 25.), (102.2, 60.)]);

// What would 50 cost now?
let quote = book.quote(50.);
assert_eq!((quote.size, quote.worst), (50., 102.2));

// When the market reports:
book.set_price(101.9);
book.push_candle(PriceCandle::new(101.9, 101.9, 101.9, 101.9));
```

In Large, drag **Size of an order** to the right to buy or to the left to sell. The part of the
book that the order would take lights up, and the card says the price on average and the worst
one. With the keyboard, the arrow keys change the size. `looked_at` reads it.

The card shows and never trades: there is no button to buy. `set_closed` takes the slider away
and says when the market opens again. For one price and the shape of its day there is
[`TickerCard`](#tickercard).

## BudgetCard

A stack of coins for every day until payday. A slip of paper marks the days a bill comes.

```shot
name: widget-budget
frame: window
alt: Twelve stacks of gold coins side by side, each almost as high as a dashed line, two with a slip of paper above. The card says 536 dollars free to spend, 45 dollars a day, 12 days to payday
```

```rust
use rusty_gui::{BudgetCard, BudgetWords, ComingBill};

let mut card = BudgetCard::new(1180.0, 12)
    .with_planned(50.0)
    .with_bills([
        ComingBill::new("Rent", 620.0, 4),
        ComingBill::new("Phone", 24.0, 8),
    ])
    .with_words(BudgetWords {
        money: |amount| format!("{amount:.0} kr"),
        ..BudgetWords::default()
    });

// The bills are not free money.
assert_eq!(card.free(), 536.0);
println!("{:.0} for each day", card.a_day());

// After a purchase, or on the next day.
card.set_balance(1140.0, 11);
```

The large layout has a line to try out a price: the stacks sink, and the card says what
is left for each day. Nothing is spent by that. It goes back when the finger leaves. With
the keyboard, Left and Right change the price, and Home puts it back to nothing.
`set_price` does the same from your app, and `tried` reads it.

The dashed line is what you planned for a day with `with_planned`. When the bills are
higher than the money there is, the stacks are gone and the card says so.

The card divides the numbers you give it. It does not connect to a bank.

## CountdownCard

The day you wait for is an island. It is a spot at the horizon at first and grows with
every day.

```shot
name: widget-countdown
frame: window
alt: A small island with two palm trees far out on a calm sea, with the sun behind it. The card says 43 days, Island summer, and lists two more days below
```

```rust
use rusty_gui::{BigDay, BigDayKind, CountdownCard, SimpleDate};

let on = |month, day| SimpleDate { year: 2027, month, day };
let mut card = CountdownCard::new(on(4, 8), [
    BigDay::new("Island summer", on(5, 21))
        .with_kind(BigDayKind::Holiday)
        .since(on(2, 1)),
    BigDay::new("Sam turns 30", on(6, 12)).with_kind(BigDayKind::Party),
]);
assert_eq!(card.days_left(), Some(43));

// Call this when a new day begins.
card.set_today(on(5, 21));
assert_eq!(card.days_left(), Some(0));
```

`BigDayKind` chooses what stands on the island: palm trees, balloons, a house, a flag on
a hill, or a lighthouse for anything else. With `since` the large layout also says how
much of the way is behind you.

The next day is on the card, and those that are over are left out. In the large layout
a person chooses another one from the list, with a finger or with Tab and Enter.

It counts whole days. For minutes and seconds there is [`TimerCard`](#timercard).

## ScoreCard

A match on a board with leaves that turn over, in the light of both sides.

```shot
name: widget-match
frame: window
alt: Two dark leaves with the numbers 2 and 1 between blue and red light, the names Harbor and Ridge above them. Below are the second half with 23 minutes left, a line with three marks and the three goals
```

```rust
use rusty_gui::{MatchMoment, MatchPhase, MatchScore, ScoreCard};
use std::time::Duration;

let mut card = ScoreCard::new(MatchScore::new("Cup final", "Harbor", 0, "Ridge", 0))
    .with_phase(MatchPhase::Before(Duration::from_secs(84 * 60)));

// It begins.
card.set_phase(MatchPhase::Live);
card.set_score(MatchScore::new("1st half", "Harbor", 1, "Ridge", 0));
card.set_progress(0.25);
card.add_moment(MatchMoment::new(0, 0.25, "23'", "Moreau"));

card.set_phase(MatchPhase::Finished);
```

| Phase | What the card shows |
| --- | --- |
| `Before` | The time until it begins, with its units below the leaves. There is no score yet |
| `Live` | The score under floodlights, and a small red lamp |
| `Break` | The score, with the floodlights and the lamp out |
| `Finished` | The final score, with the light on the side that won |

Only the time before a match runs by itself. The score, the stage and the time that is
left in it come from your app with `set_score`, and a leaf turns over when its number
changed. A screen reader says a new score once.

`with_colors` gives the sides their own colors. The card makes them lighter or darker
where they would be hard to see. Marks on the line stand for what happened, the first
side above it and the second below, and the large layout lists the last three.

[`Scoreboard`](scenes.md#scoreboard) takes the same `MatchScore`, with the points of each period.
