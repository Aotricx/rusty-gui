# Glance cards for free time

```demo
route: glance-free
title: Free time cards
size: l
caption: Water the fern, play the pads with two fingers, or feed the fish.
```

| You want to | Use |
| --- | --- |
| See which plant is thirsty and water it | [`PlantCare`](#plantcare) |
| Know what is in the sky tonight | [`SkyTonight`](#skytonight) |
| Watch a 3D print grow | [`PrintJob`](#printjob) |
| Play drums and build a loop | [`DrumPads`](#drumpads) |
| Read the instruments of a sailing boat | [`SailingCard`](#sailingcard) |
| Look after an aquarium | [`Aquarium`](#aquarium) |
| Play chess with a clock | [`ChessClock`](#chessclock) |

Every card has a small, a medium and a large layout. `with_size` fixes one. Without
it the rectangle decides. All values come from your app, and the card reports what a
person wants.

Tab goes through the controls of a card. `with_state` marks a reading that is old,
missing or not connected. A card that is not connected takes no orders. With reduced
motion the pictures stand still at their newest values.

## PlantCare

House plants in glass pots, so that you see how wet the soil is. A thirsty one lets its
leaves hang.

```shot
name: widget-plants
frame: window
alt: Four plants in glass pots on a window sill. The fern is thirsty at 19 percent and lets its leaves hang, and a blue button waters it
```

```rust
use rusty_gui::{HousePlant, PlantCare, PlantKind};

let mut plants = PlantCare::new([
    HousePlant::new("Monstera", PlantKind::Leafy, 52.).with_next("in 4 days"),
    HousePlant::new("Fern", PlantKind::Fern, 16.).with_light("Shade"),
    HousePlant::new("Cactus", PlantKind::Cactus, 22.).with_range(8., 40.),
]);
// The thirstiest one is on the card until a person chooses another.
assert_eq!(plants.shown(), Some(1));

if let Some(index) = plants.take_watered() {
    println!("open the valve of plant {index}, or write down that it got water");
}
// When the sensor reports:
plants.set_moisture(1, Some(61.));
```

`with_range` tells how dry and how wet a plant likes its soil. A mark on the pot shows
where it gets thirsty. Pass `None` as the moisture of a plant without a sensor: it has no water line and is
never called thirsty.

Large and Medium show up to four plants and two plants, the thirstiest first. Press one to
choose it, then the drop to water it. Drops fall and the soil gets dark.
Your app decides what it means and answers with `set_moisture`.

## SkyTonight

The night above your place: planets, the moon in its phase, and the arc of a space
station. On a narrow card the title makes room for the time.

```shot
name: widget-sky
frame: window
alt: A night sky over hills with Jupiter, Saturn and the moon. A dashed arc shows the way of a space station that passes at 9:42 PM
```

```rust
use rusty_gui::{SkyKind, SkyObject, SkyTonight};

let at = |hour: u16, minute: u16| hour * 60 + minute;
let mut sky = SkyTonight::new(at(17, 30), at(6, 40), [
    SkyObject::new(SkyKind::Moon(0.38), "Moon", at(13, 10), at(23, 50)).with_height(48.),
    SkyObject::new(SkyKind::Planet, "Jupiter", at(18, 50), at(5, 0)).with_height(62.),
    SkyObject::new(SkyKind::Station, "Space station", at(21, 42), at(21, 47))
        .with_note("West to north"),
])
.with_now(at(21, 0))
.with_clouds(0.1);
assert_eq!(sky.next(), Some(("Space station", at(21, 42))));

// Call this each minute.
sky.set_now(at(21, 44));
```

Times are minutes of the day. The two first are when it gets dark and when it dawns, and
each object has the time it rises and sets. The card draws where things are from these
times and the greatest height you give. It does not calculate orbits: take the times from
your own source.

In Large, drag along the night to see it at another time. The dots above the line are the
next events. With the keyboard, Left and Right go ten minutes, Home and End to dusk and
dawn. Now goes back to the present. `looked_at` reads the chosen time.

## PrintJob

A thing that grows layer by layer, with the head of the printer above the newest one.

```shot
name: widget-print
frame: window
alt: A 3D printer builds an orange vase. More than half of it is there and the rest is an outline. The card says 64 percent and 48 minutes left
```

```rust
use rusty_gui::{PrintJob, PrintShape, PrintStage};

let mut job = PrintJob::new("Vase", 220)
    .with_shape(PrintShape::Vase)
    .with_color(1)
    .with_stage(PrintStage::Printing)
    .with_layer(142)
    .with_left(48);

// When the printer reports:
job.set_layer(143);
job.set_heat("215°", "60°");
if let Some(on) = job.take_change() {
    println!("{}", if on { "go on" } else { "wait" });
}
job.set_stage(PrintStage::Fault("Filament is empty".into()));
```

`PrintShape::Outline` takes how wide your own model is from the bottom to the top, so
that the card shows what is really printed. `with_color` is the color of the filament, a
number of `theme_presets::data_color`.

The head moves by itself between two reports, and rests with a pause, a fault and reduced
motion. The button makes the printer wait or go on.

## DrumPads

Up to eight pads of colored glass, and a loop of 16 steps below them.

```shot
name: widget-drums
frame: window
alt: Eight colored pads named Kick to Bell. Two of them shine because they were just struck, and a light goes along the 16 steps of the loop below
```

```rust
use rusty_gui::{DrumPad, DrumPads};

let mut pads = DrumPads::new("Studio", [
    DrumPad::new("Kick", 1).with_steps([0, 6, 8]),
    DrumPad::new("Snare", 4).with_steps([4, 12]),
    DrumPad::new("Hat", 2).with_steps((0..16).step_by(2)),
])
.with_tempo(96.);

pads.hit(1); // From another instrument.
for pad in pads.take_hits() {
    println!("play sample {pad}");
}
if pads.take_changed() {
    println!("save the loop: {:?}", pads.steps(0));
}
```

The card makes no sound. Ask `take_hits` after each event and tick, and play a sample for
every number, for example with [`SoundTrack`](voice.md#soundtrack). It holds what a person struck and
what the loop plays, in order.

A pad answers when the finger touches it, not when it leaves, and each finger plays its
own. Slide over the pads to play one after the other. Tab reaches the pads as one group,
the arrow keys go from one to the next without a sound, and Space or Enter strikes.

Press play and then Record: what you strike joins the loop at the nearest step. Clear
empties the loop while it is silent.

## SailingCard

Wind, heading, speed and depth of a boat in one picture from above.

```shot
name: widget-boat
frame: window
alt: A sailing boat from above on blue water with the wind from the front right. The card says 6.2 knots, close-hauled, and has the wind, the heading, the depth and the way to go below
```

```rust
use rusty_gui::{SailStage, SailingCard};

let mut boat = SailingCard::new("Blue Heron", 6.2)
    .with_wind(48., 14.)
    .with_heading(215.)
    .with_depth(8.4, 3.)
    .with_goal("3.2 nm");

boat.set_depth(2.6);
assert!(boat.is_shallow());
if boat.take_marked() {
    println!("keep the position");
}
boat.set_stage(SailStage::Anchored);
```

The angle of the wind counts from the bow: 48 is from the front right and -48 from the
front left. The sails stand as they would for it, and the card names the point of sail.
The bow is always up and the letters of the compass turn around the boat.

`with_depth` takes the depth and the least one the boat needs. Below that the sea shows
its ground, the card says so and a screen reader says it once. At anchor the depth takes
the place of the speed.

This is a picture of your readings. It does not replace the instruments of a boat.

## Aquarium

A tank with your fish, its plants and its lamp, and how well the water is.

```shot
name: widget-aquarium
frame: window
alt: An aquarium with small and large fish between green plants, a stone arch and a red coral. The card says 78 degrees Fahrenheit and that all is well
```

```rust
use rusty_gui::{Aquarium, FishKind, WaterValue};

let mut tank = Aquarium::new("Living room", [(FishKind::Tetra, 7), (FishKind::Angel, 2)])
    .with_temperature(25.4, [23., 27.])
    .with_values([WaterValue::new("pH", 7.1, [6.5, 7.5])]);
assert!(tank.is_well());

if tank.take_feed() {
    println!("open the feeder");
}
if let Some(on) = tank.take_lamp() {
    println!("switch the lamp {}", if on { "on" } else { "off" });
}
tank.set_temperature(29.);
assert!(!tank.is_well());
```

Each value has the range that is good for your fish. One outside of it is named first, with its
direction: "Temperature is too high". A screen reader says it once.

**Feed the fish** lets food fall and the fish come up for it. With the lamp off they rest, and the
card asks for no frames until it is on again.

## ChessClock

Two clocks and the board between them. The last move is marked.

```shot
name: widget-chess
frame: window
alt: A chess board in the middle of a game with the last move marked. Ada has 6 minutes and 51 seconds and has to move, Lin has 6 minutes and 5 seconds
```

```rust
use rusty_gui::{ChessClock, ChessEvent, ChessSide};
use std::time::Duration;

let mut game = ChessClock::new(["Ada", "Lin"], Duration::from_secs(600))
    .with_increment(Duration::from_secs(5));

// The first name plays White. After each move, say what the board looks like.
game.set_position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b", Some("e2e4"));
assert_eq!(game.turn(), ChessSide::Black);
game.set_running(true);

while let Some(event) = game.take_event() {
    match event {
        ChessEvent::Pressed(side) => println!("{side:?} ended a move"),
        ChessEvent::TimeUp(side) => println!("{side:?} is out of time"),
        ChessEvent::Paused | ChessEvent::Resumed => {}
    }
}
```

Press the clock of the player who has to move, or Enter on it, and the other one runs. The clock
counts by itself, also with reduced motion. When you play over a network, correct it with
`set_left`.

Positions are FEN, the usual text for a chess position. A text that is no position changes
nothing. The card does not know the rules of chess: check the moves in your app.
`with_black_in_front` turns the board.
