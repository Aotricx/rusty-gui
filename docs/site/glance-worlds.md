# Little worlds

See how far the starter has risen above its band, or when the first chick hatched. Each picture follows the observation you choose.

```demo
route: glance-worlds
title: Little worlds
size: m
caption: Pick a mark on the large chart to look back. Tap the left or right half of a smaller card to step through the observations.
```

The small card shows the first reading. Medium adds the second reading and the elapsed time. Large charts the first reading across the session.

| Card | Readings |
| --- | --- |
| `StarterRise` | Height relative to feeding and jar temperature |
| `Hearth` | Flue temperature and flame height |
| `NestBox` | Chicks and unhatched eggs |
| `Fireflies` | Flashes per minute and air temperature |
| `Volcano` | Plume height and tremors in the past hour |
| `ButterflyHouse` | Butterflies emerged and remaining pupae |

## Start a session

Pass the current minute and pairs of elapsed minutes and readings. The clock reads hours and minutes since the start, even across midnight. A starter at 100% is at its feeding height. At 200% it has doubled.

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

Use `HearthSample`, `NestCheck`, `FlashCount`, `PlumeCheck` and `ButterflyCount` for the other subjects. The pictures illustrate the readings. Use the numbers for exact counts, especially in a crowded nest or enclosure.

Replace the session with `set_readings(now, readings)`. The card sorts observations, keeps the last entry for a repeated minute and discards times after `now`. Send those entries again when they become current. The cursor follows the newest sample unless the reader has gone back. Only current flames and firefly activity move, and reduced motion holds them still.

Tab to the history and use the arrow keys, Home or End. A screen reader can increase or decrease the selection. Read `take_change()` for the chosen index in time order. A single observation needs no control.

An empty session shows **No readings**. Use `GlanceState::Missing` with a loading message while waiting, `Stale` for old data or `Offline` with the error message when a sensor fails. Stale and offline views retain the reading and pause interaction.

Run `cargo run --example glance_worlds` or try one board with `-- --widget starter-rise --compact --width 320 --light --snapshot jar.png`. See the six feeds in `examples/gallery/glance/worlds.rs`.
