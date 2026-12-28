# Little worlds

See how far the starter has risen above its band, or which day you first spotted a chick. Each picture follows the observation you choose.

```demo
route: glance-worlds
title: Little worlds
size: m
caption: Pick a mark in the scene to look back. Tap the left or right half of a smaller card to step through the observations.
```

Small cards show the current observation. Medium adds context for a decision, such as whether a starter has passed its peak. On large cards the scene doubles as a history control.

| Card | What to look for |
| --- | --- |
| `StarterRise` | Compare the dough and the rise trace on the same scale. The band marks the feeding height. |
| `Hearth` | Check the flue thermometer and follow the burn along the embers. |
| `NestBox` | Tap a chick to revisit the day its count was first seen. An egg means it has yet to hatch. |
| `Fireflies` | Each cluster marks one observation. Taller clusters mean more flashes per minute. |
| `Volcano` | Read plume height above the vent. The trace at the foot shows recorded tremor counts per hour. |
| `ButterflyHouse` | Follow daily totals along the branch. A plus sign beside the flock or pupae counts the rest. |

## Start a session

Pass the current minute and pairs of elapsed minutes and readings. The nest and butterfly house start at Day 0. Each 1,440 minutes advances a day. Other cards show hours and minutes since the session began. A starter at 100% is at its feeding height. At 200% it has doubled.

```rust
use rusty_gui::prelude::*;

let feed = [
    (0, StarterSample {
        height: 100,
        temperature: 21,
    }),
    (60, StarterSample {
        height: 128,
        temperature: 22,
    }),
];
let mut jar =
    StarterRise::new(60, feed);
jar.select(0);
```

Use `HearthSample`, `NestCheck`, `FlashCount`, `PlumeCheck` and `ButterflyCount` for the other subjects. Counts are observations. A date on a nest marks a visit, so the actual hatch may have happened earlier. The butterfly branch shows up to five days around the selection. Tap a day for its last observation or use the arrows for each check.

For a fireplace, pass the appliance’s target temperatures in °C with `with_flue_range(low, high)`. Without a range the card gives no temperature advice. Set a reminder with `set_refuel_at(Some(minute))` or clear it with `set_refuel_at(None)`. Reminders appear only on a live reading at the current minute.

Replace the session with `set_readings(now, readings)`. The card sorts observations, keeps the last entry for a repeated minute and discards times after `now`. Send those entries again when they become current. The cursor follows the newest sample unless the reader has gone back. Only current flames and firefly activity move, and reduced motion holds them still.

Tab to the history and use the arrow keys, Home or End. A screen reader can increase or decrease the selection. Read `take_change()` for the chosen index in time order. A single observation needs no control.

An empty session shows **No readings**. Use `GlanceState::Missing` with a loading message while waiting, `Stale` for old data or `Offline` with the error message when a sensor fails. Stale and offline views retain the reading and pause interaction.

Run `cargo run --example glance_worlds` or try one board with `-- --widget starter-rise --compact --width 320 --light --snapshot jar.png`. See the six feeds in `examples/gallery/glance/worlds.rs`.
