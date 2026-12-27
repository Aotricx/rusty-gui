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
`TimerWords` holds every word and how a length of time is written.

Small shows the timer that ends first, in front of two others. Medium and Large show up
to five side by side, those that end first when there are more. A screen reader hears
all of them.

Press a candle to choose it, then add a minute, let it wait or clear it. With the
keyboard, Tab reaches the row, the arrow keys go from one candle to the next, and Tab
goes on to the buttons.
