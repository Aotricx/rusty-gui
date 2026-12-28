# Glance cards for daily life

Twelve instruments for a day: how somebody sleeps and feels, their training, a small child or a pet, coffee, a shelf that should hang straight, and music. Each has a small, a medium and a large layout, works by finger, mouse, keyboard and screen reader, and in light and dark.

```demo
route: glance-daily
title: Cards for daily life
size: l
caption: Pull the moon or the sun on the dial, or the night between them. Tick off a set, pull the weight of the metronome, or tap a muscle.
```

| You want to | Use |
| --- | --- |
| Plan when to go to bed and to get up | [`BedtimeDial`](#bedtimedial) |
| Keep readings of the blood pressure | [`PressureLog`](#pressurelog) |
| See the days of a cycle and note things | [`CycleRing`](#cyclering) |
| Keep a diary of moods | [`MoodDay`](#moodday) |
| See which muscles worked | [`MuscleMap`](#musclemap) |
| Write down the day of a baby or a pet | [`CareDay`](#careday) |
| Hold something level | [`SpiritLevel`](#spiritlevel) |
| Brew coffee by hand | [`PourOver`](#pourover) |
| Load a barbell and count the sets | [`BarbellLoad`](#barbellload) |
| Look back at a run | [`RunSplits`](#runsplits) |
| Keep the beat | [`Metronome`](#metronome) |
| Tune an instrument | [`PitchTuner`](#pitchtuner) |

**The cards about health draw the data that your app gives them. They do not measure, do not diagnose and give no advice.** Ranges, phases and what is expected come from your app too, for example as a doctor wrote them down.

`with_size` fixes a layout, otherwise the rectangle decides. `with_state` marks what is old, missing or not connected, and then the card takes no orders. A card at rest asks for no frames. With reduced motion the pictures stand still, and the metronome and the coffee timer still count. Every card has its words in a struct of its own, such as `BedtimeWords`, for other languages and units.

## An app from these cards

All twelve share one day here. A set of squats that is ticked off warms the legs of the body. A night that is pulled longer is longer on the first page too, and a small card opens the place it belongs to.

```demo
route: day
title: A good day
size: l
caption: Open Training and tick off a set, then look at the legs. In Music, tap a string and watch it being tuned.
```

[`examples/gallery/day.rs`](../../examples/gallery/day.rs) has all of it. Start it with `cargo run --release --example good_day`.

## BedtimeDial

A dial of 24 hours with midnight at the top. The sky around it goes from night to noon. Bedtime and wake time stay in full even when the labels have to shorten.

```shot
name: widget-bedtime-dial
frame: window
alt: A ring in the colors of the sky with a band from a moon at 10:45 in the evening to a sun at 7 in the morning. In its middle stands 8 hours 15 minutes
```

```rust
use rusty_gui::BedtimeDial;

let mut plan = BedtimeDial::new("Weekdays", 22 * 60 + 45, 7 * 60)
    .with_goal(8 * 60)
    .with_now(18 * 60 + 40);
assert_eq!(plan.length(), 8 * 60 + 15);

if let Some([bed, up]) = plan.take_change() {
    println!("set the alarm to minute {up} of the day, {bed} is bedtime");
}
```

In the large layout a person pulls either end in steps of five minutes, or the band between them, which moves the whole night. Arrow keys do the same. Escape during a pull gives the old night back.

## PressureLog

Each reading is a column from its low to its high value, over the ranges that your app gives.

```shot
name: widget-pressure-log
frame: window
alt: Twelve columns from red at the top to blue at the bottom over two shaded ranges. The last one stands out with 118 above it and 76 below it
```

```rust
use rusty_gui::{PressureLog, PressureReading};

let mut log = PressureLog::new("Blood pressure", [
    PressureReading::new(124., 81., "Yesterday, 21:10"),
    PressureReading::new(118., 76., "Today, 7:40").with_pulse(62.),
])
.with_ranges(60.0..=80., 90.0..=120.);

if log.take_add() {
    // Open your form, then:
    let mut all = log.readings().to_vec();
    all.push(PressureReading::new(121., 79., "Now"));
    log.set_readings(all);
}
```

Drag over the columns or use the arrow keys to read an older one. The card counts how many readings lie in both ranges and takes their average. It does not say what that means.

## CycleRing

The days of a cycle as beads on a ring, with today in a ring of its own. Days that your app only expects are hollow.

```shot
name: widget-cycle-ring
frame: window
alt: A ring of 28 beads. The first five are red, six hollow ones are green, and the twelfth has a ring around it. In the middle stands Day 12
```

```rust
use rusty_gui::{CyclePhase, CycleRing};

let mut ring = CycleRing::new("Cycle", 28, 12)
    .with_phases([
        CyclePhase::new("Period", 1..=5, 7),
        CyclePhase::new("Fertile", 11..=16, 2).expected(),
    ])
    .with_notes(["Cramps", "Tired", "Headache"]);
ring.set_note(3, 1, true);

for (day, note, on) in ring.take_changes() {
    println!("day {day}: note {note} is {on}");
}
```

Go round the ring to look at a day. The notes below belong to the day that is shown, and a day to come takes none. The last number of a phase chooses its data color of the theme. The card predicts nothing: say `expected()` for what your app works out. It is no means of contraception.

## MoodDay

A face that follows the finger from awful to great, with reasons and the days before.

```shot
name: widget-mood-day
frame: window
alt: A smiling green face above six small faces from Monday to Saturday, a slider, and four reasons of which Family is chosen
```

```rust
use rusty_gui::MoodDay;

let mut day = MoodDay::new("Sunday")
    .with_days([("Fri", Some(0.5)), ("Sat", Some(0.95))])
    .with_reasons(["Sleep", "Work", "Family", "Sport"]);

if let Some(entry) = day.take_entry() {
    println!("{:.0} % because of {:?}", entry.mood * 100., entry.reasons);
}
```

There is no mood until a person chooses one, and nothing is saved before they press **Save**. A day without an entry stays empty.

## MuscleMap

A body from the front and from the back. Each muscle takes the color of its load.

```shot
name: widget-muscle-map
frame: window
alt: A body from the front and from the back with its muscles drawn in parts. The thighs are red, the back and the seat orange, and the rest is gray. A scale goes from Rested to Hard
```

```rust
use rusty_gui::{Muscle, MuscleMap};

let mut week = MuscleMap::new("This week")
    .with_load(Muscle::Quads, 0.7, "Yesterday")
    .with_load(Muscle::Lats, 0.5, "3 days ago");

// After a set of squats:
week.add_load(Muscle::Quads, 0.25);
assert!(week.load(Muscle::Quads) > 0.9);
```

Tap a muscle on the large card to read its load and your note. The arrow keys go through all fourteen. How load is counted and how fast it fades is up to your app.

## CareDay

The last 24 hours of a baby or a pet, with one lane for each thing that matters and one big button to write it down.

```shot
name: widget-care-day
frame: window
alt: Four lanes with bars for sleep and marks for bottles, diapers and a bath over a day. Below them are four buttons, and Sleep is running for 42 minutes
```

```rust
use rusty_gui::{CareDay, CareEntry, CareEvent, CareKind, CareSign};

let mut day = CareDay::new("Mia", [
    CareKind::new("Sleep", CareSign::Sleep, 6).lasting(),
    CareKind::new("Bottle", CareSign::Bottle, 0),
])
.with_now(14 * 60 + 25)
.with_entries([
    // Yesterday is below 0.
    CareEntry::between(0, -270, 95),
    CareEntry::at(1, 13 * 60 + 25),
]);

for event in day.take_events() {
    match event {
        CareEvent::Began(kind) => println!("{kind} began"),
        CareEvent::Ended(kind) => println!("{kind} ended"),
        CareEvent::Now(kind) => println!("{kind} happened"),
    }
}
```

Something `lasting()` begins with one tap and ends with the next one. Everything else is a moment. The buttons show elapsed time in hours and minutes, using a compact form like `2:05` where space is short. The buttons are large enough for a hand that has a child on the other arm. For a dog take `CareSign::Bowl` and `CareSign::Paw`. Call `set_now` once a minute.

## SpiritLevel

A bubble under round glass and one tube for each direction.

```shot
name: widget-spirit-level
frame: window
alt: A round yellow spirit level whose bubble lies left of its ring, with a tube beside it and one below. It reads 1.5 degrees, right side low
```

```rust
use rusty_gui::SpiritLevel;

let mut level = SpiritLevel::new("Shelf").with_tolerance(0.3);
// From the sensor, in degrees: the right side lower, and the near side lower.
level.set_tilt([1.4, -0.6]);
assert!(!level.is_level());
if level.take_level() {
    // It has just become level. A short tap for the hand.
}
```

The liquid turns green once both directions are within the tolerance, and the card says in words which side is low. **Set zero** takes a table that is not straight as the new zero. The library reads no sensor. In a browser use `deviceorientation`, on a phone its motion service.

## PourOver

A recipe as a staircase, and the weight on the scale as a line that climbs it.

```shot
name: widget-pour-over
frame: window
alt: Water runs into a dripper on a glass carafe. Beside it a brown line follows a blue staircase of 50, 150 and 250 grams up to 111 grams
```

```rust
use rusty_gui::{PourEvent, PourOver, PourStep};

let mut brew = PourOver::new("Morning cup", 165., [
    PourStep::new("Bloom", 0., 12., 50.),
    PourStep::new("Second pour", 45., 70., 150.),
    PourStep::new("Last pour", 90., 115., 250.),
]);
brew.set_running(true);
// From a scale, as often as it speaks. Without one the picture follows the recipe.
brew.set_poured(Some(18.));

for event in brew.take_events() {
    if let PourEvent::Pour(step) = event {
        println!("play a sound for pour {step}");
    }
}
```

The card counts the time and says what to do now, how long it lasts and what comes then. It makes no sound itself.

## BarbellLoad

Say the weight, and the card puts the plates on the bar.

```shot
name: widget-barbell-load
frame: window
alt: One end of a barbell with two red plates, a small one and a clamp, under 122.5 kg. Two of five sets are ticked off
```

```rust
use rusty_gui::{BarbellEvent, BarbellLoad};

let mut squat = BarbellLoad::new("Back squat", 82.5).with_sets([5, 5, 5, 5, 5]);
// 20 for the bar, and on each side:
assert_eq!(squat.side(), [25., 5., 1.25]);

for event in squat.take_events() {
    if let BarbellEvent::Set(set, true) = event {
        println!("set {set} is done, start the rest");
    }
}
// A gym with other plates, in pounds.
let bench = BarbellLoad::new("Bench", 135.).with_bar(45., [45., 25., 10., 5., 2.5]);
assert_eq!(bench.side(), [45.]);
```

Plus and minus go by the lightest plate on both sides. A weight that the plates cannot make becomes the nearest one they can. For pounds also set `BarbellWords::unit`.

## RunSplits

The ground of a run, cut into its kilometers. The faster one went, the stronger its color.

```shot
name: widget-run-splits
frame: window
alt: Eleven orange slabs that rise and fall like two hills. The tenth is lifted out and marked with 4:49
```

```rust
use rusty_gui::{RunSplit, RunSplits};

// Seconds for the kilometer, and how high the ground is at its end.
let run = RunSplits::new("Morning run", 32., [
    RunSplit::new(326., 38.),
    RunSplit::new(296., 61.),
    RunSplit::new(116., 31.).with_length(0.4),
]);
assert_eq!(run.shown(), 1); // the fastest one
```

Drag over the hills or use the arrow keys to lift another one out. For miles give the seconds for a mile, and your own `RunWords`.

## Metronome

A pendulum in a wooden case. Pull its weight up for a slow tempo and down for a fast one.

```shot
name: widget-metronome
frame: window
alt: A wooden metronome with a scale from 40 to 208 and a green weight at 96, buttons to tap and to start, and four bars to choose from
```

```rust
use rusty_gui::Metronome;

let mut beat = Metronome::new("Metronome", 96).with_bar(3);
beat.set_running(true);
// After each tick of the window:
for beat in beat.take_beats() {
    let click = if beat.first { "high" } else { "low" };
    println!("play the {click} click, {} s in", beat.late);
}
```

**Tap** takes the tempo of a person's hand. Beats never drift, since they are counted from the time that passed and not from frames. `late` says how many seconds ago a beat was, up to one frame. An app that needs beats exact to the sample mixes the clicks into its own sound and uses the card for the picture.

## PitchTuner

The note that sounds, a needle for how far it is off, and stripes that stand still when it is right.

```shot
name: widget-pitch-tuner
frame: window
alt: A scale with a needle left of a green field over the note A2, stripes below it, the words Too low and the six strings of a guitar
```

```rust
use rusty_gui::{PitchTuner, TunerString};

let mut tuner = PitchTuner::new("Guitar").with_strings(TunerString::guitar());
// From your microphone, in hertz. None while it is quiet.
tuner.set_pitch(Some(109.2));
assert_eq!((tuner.note(), tuner.cents()), ("A2".into(), Some(-13)));
if tuner.take_right() {
    println!("in tune");
}
```

The nearest string counts, until a person taps one to hold on to it. Without strings the tuner knows every note, and `with_concert_pitch` moves the A. There are strings for `ukulele()` and `violin()` too, and `TunerString::new` for your own.
