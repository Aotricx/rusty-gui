# Body and health at a glance

Cards that answer one question about the body, each in a small, a medium and a
large layout. Choose one with `with_size`, or give the card a rectangle and it
picks the layout that fits. When the size changes, the same shapes move to
their new places.

| You want to | Use |
| --- | --- |
| Follow a heart rate live and through the day | [`HeartRate`](#heartrate) |
| See how close the goals of the day are | [`ActivityRings`](#activityrings) |

Every reading comes from your app. `set_state` says how far it can be trusted:
`GlanceState::Live`, `Stale`, `Offline` or `Missing`, the last three with your
words, such as "4 min ago". A card that is not live turns gray and rests, and a
missing value is a dash and never a zero. With reduced motion everything stands
at its newest value. The cards show what you give them and judge nothing: names,
limits and goals are yours, and they are no medical advice.

## HeartRate

Follow a heart that beats, the line its beats draw, and the range of the day.

```shot
name: widget-heart-rate
frame: window
alt: A heart at 72 beats a minute, small, medium and large, with the line of its beats, the hours of the day and five zones
```

```rust
use rusty_gui::{GlanceSize, HeartRate, HeartZone};

let mut heart = HeartRate::new(72)
    .with_size(GlanceSize::Large)
    .with_zones([
        HeartZone::new("Rest", 0, 742),
        HeartZone::new("Easy", 70, 318),
        HeartZone::new("Hard", 120, 34),
    ])
    .with_resting(54)
    .with_highest(156, 17 * 60 + 40)
    .with_day((0..18).map(|hour| Some((52 + hour, 70 + hour * 4))), 17);

// For each beat your sensor reports: milliseconds since the one before.
heart.beat(832.);
heart.set_bpm(72);
```

Report beats as they come, late or several at once. The picture runs a little
more than a second behind them at an even pace. When no beat arrives in time,
the line turns into dots; it never goes on flat. Without any beats the heart
keeps the time of the number and there is no line. The mark of a beat is a sign
and not a measurement of the heart.

A zone is a name, the rate it begins at and the minutes spent in it today. The
color follows the zone of the current rate. Small shows the number and its zone,
Medium adds the live line and the day's low and high, and Large adds the range
of each hour, the resting rate and the time in each zone.

In Large, point at an hour or press it to read its range. With the keyboard, Tab
goes to the hours, the arrow keys move between them, Home and End go to the
first and the current one, and Escape lets go. A screen reader hears the hour
with its lowest and highest rate. `selected_hour` tells your app which one it is.

Hours follow the clock of the current region. Set `HeartWords` for another
language or other units of time.

## ActivityRings

See how close the goals of the day are, and look back at the days before.

```shot
name: widget-activity
frame: window
alt: Three goals of the day as open rings, small, medium and large, with the days of the week to choose from
```

```rust
use rusty_gui::{ActivityDay, ActivityGoal, ActivityRings};

let mut rings = ActivityRings::new([
    ActivityGoal::new("Move", 412., 520.).with_unit("kcal"),
    ActivityGoal::new("Exercise", 31., 30.).with_unit("min"),
])
.with_days(
    [
        ActivityDay::new("Mon", "Monday", [Some(540.), Some(34.)]),
        ActivityDay::new("Tue", "Tuesday", [None, None]),
        ActivityDay::new("Wed", "Wednesday", [None, None]),
    ],
    2,
);

// The ring glides to the new value.
rings.set_value(0, 430.);
```

One to four goals, the first one outside. Each ring is open at the upper left,
where its name stands. A goal that was reached ends in a check mark. Small shows
how far the first goal is in percent, Medium lists every value, and Large adds
up to seven days. The number after the days says which of them is today: it shows
the goals' own values, and the days after it have not come yet. A day without
readings is drawn as thin lines and not as empty rings.

In Large, press a day to see its rings. With the keyboard, Tab goes to the days,
the arrow keys choose one, and Home and End go to the first and the last. A
screen reader hears each day with all its values. `take_changed` tells your app
which day a person chose. Use `with_format` for grouped digits and
`ActivityWords` for another language.
