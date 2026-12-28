# Live views

Slide under the picture to tune a station, review a throw or follow a storm across town. Each picture comes from a reading your app provides. A single reading makes a display, and two or more add a control.

```demo
route: glance-watch
title: Live views
size: l
caption: Pull the strip to see a different forecast. Press Play on the radar to follow the rain. Use the arrows for a single step.
```

## Pick a view

| Card | Supply | What changes |
| --- | --- | --- |
| `AuroraCard` | `AuroraForecast` for each time | The planetary K index controls the curtains over the lake. Supply the local chance separately. |
| `SkiArea` | `SkiLift` for each line | The car follows its cable. A wait of `None` means closed, while zero means no queue. |
| `GolfHole` | `Approach` for each hole | The flag moves between the front and back of the green. Give all three distances in yards. |
| `BeeHive` | `HiveCheck` for each colony | The comb shows the fraction of occupied frames. The bees indicate entrance traffic. |
| `FlightHorizon` | `Attitude` in time order | Pitch lifts or lowers the horizon. Positive bank means right wing down. Use for log review. |
| `ExposureMeter` | `Exposure` for each camera setting | The iris responds to aperture. The pointer shows the measured difference within three stops either side of zero. |
| `RadioDial` | `Station` in tuning order | The dial follows the frequency and the bars show reception. Give a frequency in tenths of a MHz. |
| `WeatherRadar` | `RadarScan` in time order | Each `RainCell` has a centre and radius in km. North is up, east is right and each ring adds 10 km. |
| `ElevatorCard` | `LiftCar` for each car | Doors part as the opening increases. The arrow points toward the next landing. |
| `ParcelLocker` | `LockerPickup` for each parcel | An open door identifies the pickup in a bank of three columns and four rows. A1 is at the top left, with both indices zero. |
| `PinballBoard` | `PinballScore` for each player | The reels show the points and a star lights each active bumper. |
| `DiceTable` | `DiceThrow` for each throw | Two six-sided dice show the result. The total follows the pips. |

## Tune a receiver

```rust
use rusty_gui::prelude::*;

let stations = [
    Station { tenths_mhz: 967, name: "Blue Hour".into(), signal: 89 },
    Station { tenths_mhz: 998, name: "City News".into(), signal: 67 },
];
let mut dial = RadioDial::new("FM", stations).with_size(GlanceSize::Large);
dial.select(1);
assert_eq!(dial.selected(), Some(1));
assert_eq!(dial.take_change(), None);
```

After an event, read `take_change()` to send a chosen index to your receiver. `selected()` includes a drag preview. Escape or a cancelled touch restores the previous choice. The receiver, sensors and game rules belong to your app.

Replace a feed with `set_readings`. Keep entries in the same order to keep the choice, or call `select` with the new index. Use `set_state` with `GlanceState::Stale` or `Offline` to freeze a reading and show its age or connection status. `Missing` and empty feeds show a dash.

## Controls and playback

The small card puts the control under the reading. Medium cards put the picture next to the reading. Large cards add step buttons and another fact. Tab reaches the slider, arrows step, Home and End reach the first and last entries. Use `with_words` to translate the previous, next, play and pause buttons.

The aurora, flight log and radar can replay two readings per second in medium and large. Dragging or stepping pauses playback. With reduced motion, step through the readings by hand.

Run [the example](../../examples/glance_watch.rs) with `cargo run --example glance_watch`. Pass `-- --widget weather-radar --compact` for the radar alone at phone width.
