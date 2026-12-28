# Little worlds

See how far the starter has risen above its band, or when the first chick hatched. Each picture follows the observation you choose.

```demo
route: glance-worlds
title: Little worlds
size: l
caption: Pick a mark on the large chart to look back. Tap the left or right half of a smaller card to step through the observations.
```

| Card | Small | Medium adds | Large shows |
| --- | --- | --- | --- |
| `StarterRise` | Height relative to feeding | Jar temperature | Rise and fall over the feed |
| `Hearth` | Flue temperature | Flame height | Heat through the burn |
| `NestBox` | Chicks in the nest | Unhatched eggs | Chick count at each visit |
| `Fireflies` | Flashes per minute | Air temperature | Activity over the survey |
| `Volcano` | Plume above the vent | Tremors in the past hour | Plume height at each check |
| `ButterflyHouse` | Butterflies emerged | Remaining pupae | Emergence through the session |

## Start a session

Pass the current minute and pairs of elapsed minutes and readings. The clock reads hours and minutes since the start, even across midnight. A starter at 100% is at its feeding height. At 200% it has doubled.

```rust
use rusty_gui::{GlanceSize, GlanceState, StarterRise, StarterSample};

let mut jar = StarterRise::new(60, [
    (0, StarterSample { height: 100, temperature: 21 }),
    (60, StarterSample { height: 128, temperature: 22 }),
]).with_size(GlanceSize::Large);
assert_eq!(jar.selected(), Some(1));
jar.select(0);
assert_eq!(jar.take_change(), None);
jar.set_state(GlanceState::Stale("Last check yesterday".into()));
```

Use `HearthSample`, `NestCheck`, `FlashCount`, `PlumeCheck` and `ButterflyCount` for the other subjects. The pictures illustrate the readings. Use the numbers for exact counts, especially in a crowded nest or enclosure.

Replace the session with `set_readings(now, readings)`. The card sorts observations, keeps the last entry for a repeated minute and discards times after `now`. Send those entries again when they become current. The cursor follows the newest sample unless the reader has gone back. Only current flames and firefly activity move, and reduced motion holds them still.

Tab to the history and use the arrow keys, Home or End. A screen reader can increase or decrease the selection. Read `take_change()` for the chosen index in time order. A single observation needs no control.

An empty session shows **No readings**. Use `GlanceState::Missing("Loading".into())` while waiting, `Stale` for old data or `Offline` with the error message when a sensor fails. Stale and offline views retain the reading and pause interaction.

Run `cargo run --example glance_worlds` or try one board with `-- --widget starter-rise --compact --width 320 --light --snapshot jar.png`. See the six feeds in `examples/gallery/glance/worlds.rs`.
