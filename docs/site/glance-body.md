# Body and health at a glance

Cards that answer one question about the body, each in a small, a medium and a
large layout. Choose one with `with_size`, or give the card a rectangle and it
picks the layout that fits. When the size changes, the same shapes move to
their new places.

```demo
route: glance-body
title: Body and health cards
size: l
caption: Take a glass of water, breathe along or pause the workout.
```

| You want to | Use |
| --- | --- |
| Follow a heart rate live and through the day | [`HeartRate`](#heartrate) |
| See how close the goals of the day are | [`ActivityRings`](#activityrings) |
| Look back at a night and its phases | [`SleepNight`](#sleepnight) |
| Follow a workout and take a break | [`WorkoutCard`](#workoutcard) |
| Train with hard parts and rests | [`IntervalTraining`](#intervaltraining) |
| Row, with the pace and the force of each stroke | [`RowingCard`](#rowingcard) |
| Breathe calmly for a minute | [`BreathingGuide`](#breathingguide) |
| See and add the water of the day | [`WaterDay`](#waterday) |
| See the next medicine and mark it as taken | [`DosesToday`](#dosestoday) |
| See a temperature or the oxygen in the blood beside its usual range | [`VitalReading`](#vitalreading) |
| Follow the steps of the day to their goal | [`StepsToday`](#stepstoday) |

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

## SleepNight

See how long the night was, when you slept deeply and when you were awake.

```shot
name: widget-sleep
frame: window
alt: A night of 7 hours and 13 minutes, small, medium and large, as a line through the depths of sleep in the colors of dusk
```

```rust
use rusty_gui::{SleepNight, SleepStage::*};

// From 23:12 on, each phase with its length in minutes.
let night = SleepNight::new(23 * 60 + 12, [
    (Light, 24),
    (Deep, 48),
    (Light, 21),
    (Dream, 14),
    (Awake, 4),
    (Light, 38),
]);

assert_eq!(night.asleep(), 145);
assert_eq!(night.minutes(Light), 83);
```

The line runs through four depths, from awake at the top to deep sleep at the
bottom. Phases may go past midnight. Neighbors of the same kind become one, and
a phase of a few minutes stays wide enough to be seen. The large number is the
time asleep, without the minutes awake. Medium adds when the night began and
ended, and Large the time in each phase next to its depth.

In Large, point at the line to see when a phase began and ended. With the
keyboard, Tab goes to the picture, the arrow keys go from phase to phase, Home
and End go to the first and the last, and Escape lets go. A screen reader hears
the same. `selected` tells your app which phase it is. The clock follows the
person's format. `SleepWords` holds the names of the phases for another
language, or if you prefer "REM" to "Dream".

## WorkoutCard

Follow a run, a ride or any other workout on its way to a goal.

```shot
name: widget-workout
frame: window
alt: An evening run after 24 minutes and 36 seconds, small, medium and large, inside a track that is filled two thirds of the way to 8 km
```

```rust
use rusty_gui::{WorkoutCard, WorkoutMeasure, WorkoutSplit};

let mut run = WorkoutCard::new("Evening run", 1476)
    .with_measures([
        WorkoutMeasure::new("Distance", "5.24", "km"),
        WorkoutMeasure::new("Pace", "4:41", "/km"),
    ])
    .with_goal("of 8 km", 5.24 / 8.)
    // The speed makes the bar, the pace is what it says.
    .with_splits([WorkoutSplit::new("1", 12.2, "4:56")]);

// Every second, and whenever there is news from the watch:
run.set_elapsed(1477);
run.set_done(5.243 / 8.);
```

The track fills from the middle of its top, and a runner stands where you are.
A reached goal closes the track with a check mark. The first reading goes with
the time in every size, and Large lists up to three more, with a bar for each
part that is over. The highest one says "Fastest" and its value.

The card has no clock of its own, so the time never runs on when your watch
stopped. Medium and Large have a button for a break. **End** appears beside it
only during a break, so that nobody finishes by mistake. `take_action` returns
`Pause`, `Resume` or `End`: the card shows a break at once, and ends when your
app removes it. While the state is `Offline` or `Missing` the buttons rest.

With the keyboard, Tab goes from the buttons to the bars, the arrow keys go from
part to part, and Home and End go to the first and the last. Numbers and units
are written by your app, and `WorkoutWords` holds the rest for another language.

## IntervalTraining

Run towards the gate where the next part begins. The road and the sky have the color of
what you do now.

```shot
name: widget-intervals
frame: window
alt: A red road runs to a blue gate under a red evening sky. The sprint lasts another 12 seconds, it is the third of eight, and a rest of 20 seconds comes then
```

```rust
use rusty_gui::{Effort, IntervalEvent, IntervalPart, IntervalTraining};
use std::time::Duration;

let s = Duration::from_secs;
// Eight times 40 seconds hard and 20 seconds of rest:
let mut run = IntervalTraining::rounds("Sprints", 8, ("Sprint", s(40)), ("Rest", s(20)));

// Or part by part:
let ladder = IntervalTraining::new("Ladder", [
    IntervalPart::new("Warm up", s(180), Effort::Easy),
    IntervalPart::new("Fast", s(60), Effort::Hard),
    IntervalPart::new("Walk", s(30), Effort::Rest),
]);
assert_eq!(ladder.part(), Some(0));

run.set_running(true);
for event in run.take_events() {
    match event {
        IntervalEvent::Running(on) => println!("runs: {on}"),
        IntervalEvent::Part(index) => println!("beep, part {index} begins"),
        IntervalEvent::Finished => println!("done"),
    }
}
```

The card keeps the time by itself. Give it the true time with `set_elapsed` after the
computer slept. It makes no sound: ask `take_events` after each tick and play one.

A screen reader hears the name and the round when a part begins, and not every second.
Next goes to the next part. The bars at the bottom are the whole training, as high as each
part is hard. With reduced motion the road stands and the numbers go on.

## RowingCard

A rowing workout on a machine or on the water. The rower pulls as often as you do.

```shot
name: widget-rowing
frame: window
alt: A rower in a narrow boat on a lake at sunset, in the middle of a stroke. The card says 2140 of 5000 meters and 2:04 per 500 meters, with the curve of the last stroke
```

```rust
use rusty_gui::RowingCard;
use std::time::Duration;

let mut row = RowingCard::new()
    .with_goal(5000.)
    .with_distance(2140.)
    .with_pace(Duration::from_secs(124)) // for 500 meters
    .with_rate(26.);

// After every stroke:
row.set_distance(2150.);
row.set_power(Some(184.));
row.set_stroke([0., 58., 97., 87., 58., 22., 0.]);
if let Some(paused) = row.take_paused() {
    println!("{}", if paused { "rest" } else { "row" });
}
```

`set_stroke` takes how hard the last stroke was pulled, from the first moment to the last, in any
unit. Large draws it as a curve: a round one without dents is a good stroke. **Pause** rests and
the picture stands still. `RowingWords` holds the words in your language.

## BreathingGuide

Breathe along with rings of water that spread and gather.

```shot
name: widget-breathing
frame: window
alt: A breathing guide at the second of six breaths, small, medium and large, with two seconds left to breathe in
```

```rust
use rusty_gui::{BreathEvent, BreathPattern, BreathingGuide};

// Seconds in, held, out and at rest. A part of 0 is left out.
let mut guide = BreathingGuide::new([
    BreathPattern::new("Calm", [4., 1., 6., 1.]),
    BreathPattern::new("Even", [5., 0., 5., 0.]),
], 6);

guide.start();
assert!(guide.is_running());

if guide.take_event() == Some(BreathEvent::Finished) {
    // Note it down, or play a soft sound.
}
```

Press the water to begin and to stop. It spreads while you breathe in and
gathers while you breathe out, and the number counts the seconds that are left.
The dial around it has a piece for each part of the breath, as long as the part
itself. Large lets a person choose between up to three patterns, and a new one
begins with its first breath.

With the keyboard, Tab goes to the water and then to the patterns. Enter or
Space begins and stops, and the arrow keys choose a pattern. With reduced motion
the water stands still, while the word, the number and the point on the dial go
on once a second.

`take_event` tells your app when somebody started, stopped or finished.
`BreathWords` holds the words for another language. The patterns are yours, and
the card makes no promise about health.

## WaterDay

See how much you drank today, and add another glass.

```shot
name: widget-water
frame: window
alt: 1.35 of 2 liters of water, small, medium and large, as a vessel that is filled two thirds, with a drop for each drink
```

```rust
use rusty_gui::{WaterAction, WaterDay};

// Each drink with its minute of the day.
let mut water = WaterDay::new(2000.)
    .with_drinks([(490, 250.), (630, 400.)])
    .with_amounts([200., 300., 500.])
    .with_format(|v| (format!("{v:.0}"), "ml".into()));

assert_eq!(water.total(), 650.);

if let Some(WaterAction::Add(amount)) = water.take_action() {
    // Write it down with its time, and give the card the new list.
    water.set_drinks([(490, 250.), (630, 400.), (720, amount)]);
}
```

The card is the vessel and fills on the way to the goal. The waves run for a
moment after a drink, and then the water rests. Medium has a button for the
first of your amounts. Large has a drop for each drink at its hour, larger for
more, buttons for up to three amounts, and one that takes the last drink back.

A pressed amount counts at once. `take_action` returns `Add` or `Undo` with the
amount; save it and pass the new list to `set_drinks`, which takes the place of
what was pressed. The amounts can be in any unit: `with_format` writes them as a
number and its unit, such as "1.35" and "L".

With the keyboard, Tab goes from button to button, and Enter or Space presses.
With reduced motion the water goes to its new level at once, without waves.
`WaterWords` holds the words for another language.

## DosesToday

See what to take next, and mark it as taken.

```shot
name: widget-medicines
frame: window
alt: Medicines of today, small, medium and large, as a capsule in four pieces, two of them taken, and Vitamin C due at 1 PM
```

```rust
use rusty_gui::{MedicineDose, DosesToday};

// The minute of the day, the name and the amount, in your own words.
let mut today = DosesToday::new([
    MedicineDose::new(8 * 60, "Vitamin D", "1 tablet").with_taken(true),
    MedicineDose::new(21 * 60, "Magnesium", "2 tablets"),
])
.with_now(9 * 60);

assert_eq!(today.next(), Some(1));

if let Some((index, taken)) = today.take_changed() {
    println!("{}: {taken}", today.doses()[index].name); // Save it.
}
```

The capsule has a piece for each dose. A piece is filled and gets its check only
after the dose was marked. The next one has an outline, and "Due" stands in front
of its name once its time has come. The card has no clock: call `set_now` with the
minute of the day.

Medium and Large have the button "Mark taken". For the next five seconds the same
button says "Undo", or for twenty with the keyboard on the card. A second press
within half a second does nothing, so a double tap marks one dose and neither
takes it back nor marks the next one. Large also lists up to four doses around the next one, and each can be
marked and taken back at any time.

With the keyboard, Tab goes from the button to each dose, and Enter or Space
presses. While the state is `Offline`, the card shows what was known and nothing
can be marked. The card counts and gives no advice.
`DoseWords` holds the words for another language.

## VitalReading

See a reading of the body beside the range that is usual for the person.

```shot
name: widget-temperature
frame: window
alt: A temperature of 36.7 °C in its usual range, small, medium and large, with a line through the readings of a week and two days above the range
```

```rust
use rusty_gui::{VitalPlace, VitalPoint, VitalReading};

let oxygen = VitalReading::new("Blood oxygen", 98., "%")
    .with_usual(95., 100.)
    .with_points([
        VitalPoint::new("Mon", "Monday", 97.),
        VitalPoint::new("Tue", "Tuesday", None), // No reading that day.
        VitalPoint::new("Wed", "Wednesday", 98.),
    ])
    .with_format(|v| format!("{v:.0}"));

assert_eq!(oxygen.place(), Some(VitalPlace::Within));
```

The band is the usual range, which comes from your app, and the line runs through
the earlier readings. A reading outside of the range is a ring instead of a
point, and an arrow stands beside the newest one. A missing reading leaves a gap
in the line. Large adds the lowest, the average and the highest reading.

In Large, point at the picture or touch it to read a single reading. With the
keyboard, the arrow keys go from one to the next, Home and End go to the first
and the last, and Escape leaves it.

The card says where a reading lies and not what it means. `with_color` picks
another color of the theme, and `VitalWords` holds the words for another language.

## StepsToday

Climb to the goal of the day, one hour after another.

```shot
name: widget-steps
frame: window
alt: 8,080 of 10,000 steps, small, medium and large, as stairs that climb from hour to hour to a dashed line for the goal
```

```rust
use rusty_gui::StepsToday;

// The first hour, and the steps of each hour until now.
let mut day = StepsToday::new(8000)
    .with_hours(7, [320, 1450, 90])
    .with_facts([("Distance", "1.3", "km")]);

assert_eq!(day.total(), 1860);

// Later in the same hour. The last stair grows.
day.set_hours(7, [320, 1450, 240]);
```

Every hour is a stair. It stands on all steps before it, and its own steps are
the strong piece on top. An hour that is still to come is a dot on the ground,
and the dashed line is the goal, which gets a check once it is reached. Large
adds the hours of the day and up to three facts of yours.

In Large, point at a stair or touch it to read its hour. With the keyboard, the
arrow keys go from hour to hour, Home and End go to the first and the last, and
Escape leaves them.

Numbers are grouped as is usual in the language, or as you say with
`with_format`. With reduced motion the stairs have their new height at once.
`StepsWords` holds the words for another language.
