# Live views

Turn the knob on a radio, move the flag on a green or tap a floor in a lift. The pictures respond to the same readings an app sends for a real receiver, course or building.

```demo
route: glance-watch
title: Live views
size: l
caption: Drag along the hours to see the lights change. Press Play to follow a storm. Try the marked frames on the honeycomb.
```

## Outdoors

| Card | Supply | Try it |
| --- | --- | --- |
| `AuroraCard` | One `AuroraForecast` per hour and optional `with_clouds([14, 34, 62])` percentages in the same order | Move along the hours. Compare visibility, cloud cover, Kp and solar wind. |
| `WeatherRadar` | A sequence of `RadarScan` values. Each `RainCell` has a centre and radius in km. | North is up. Each ring adds 10 km. Supply six ten-minute forecasts for the next hour. Bars show the strongest reported rate among cells covering the observer. |
| `SkiArea` | A `SkiLift` per line with snow depth in cm and wait in minutes. Use `None` for closed. | Drag the cabin. Read `take_position()` for the lift index and percentage of the ascent. Select a different line to compare queues. |
| `GolfHole` | An `Approach` per hole with front, flag and back distances in yards. Use `with_clubs([("PW", 115), ("9 iron", 130)])` for the player's normal carries. | Drag the flag. The nearest carry determines the suggested club. The middle distance is halfway between the edges. Read the hole index and yards from `take_target()`. |
| `BeeHive` | One `HiveCheck` per colony. Pass notes in frame order per colony, for example `with_frames([["Honey", "Brood"]])`. | Press a numbered cell or step through the frames. Read `frame()` for the zero-based index. |

## Instruments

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

* On `RadioDial`, drag the needle across the 88–108 MHz band or turn the knob. The speaker grille shows static between stations. Release to snap to the nearest station. Pass presets in tuning order. Read `take_change()` to send a chosen index to the receiver.
* On `ExposureMeter`, rotate the aperture ring to step through the supplied `Exposure` values. A quarter turn moves one setting. The iris and the mark below it follow the setting. Pass pixel counts from black to white with `with_histogram`.
* On `FlightHorizon`, drag sideways to bank or vertically to pitch. Read `attitude()` for the replay angles. Reset restores the recorded `Attitude`. This is a log viewer. It sends no flight commands.

## Buildings and games

* Give `ElevatorCard` one `LiftCar` per car and use `with_floors(1..=16)` to supply the landings. A floor press produces a car index and floor in `take_floor()`. Send back the controller's actual floor, next stop and door opening percentage with `set_readings`.
* A `LockerPickup` identifies a door in a three-column, four-row bank. A1 is the top left, with both indices zero. Press the highlighted door on `ParcelLocker` and enter the digits. The small card reports the door through `take_change()` so the app can open a larger view. On the larger cards, `take_code()` returns the pickup index and digits once. Send them to the controller and call `set_open` with its answer. Keep codes out of logs. Escape or leaving the card clears an unfinished entry.
* Give `PinballBoard` a `PinballScore` per player. Tap the playfield or pick a player. The reels count to the supplied total. Lamps track the ball and lit bumpers.
* Press or flick the felt on `DiceTable` to throw the next `DiceThrow` in the supplied sequence. It wraps after the last pair. The app owns the game rules and the result.

The [example](../../examples/glance_watch.rs) uses simulated arrivals and pickups. In this mode any nonempty entry reveals the illustration and the digits are discarded. Leave both simulation options off for a connected app.

## Controls and updates

Tab moves between controls. Use arrows on settings, Enter or Space on buttons, and the named actions in a screen reader. On a small forecast, tap the picture for the next time. In the larger forecasts, Play advances twice per second. A manual time change pauses the loop. Reduced motion leaves manual controls available and settles moving parts immediately.

Pass a new feed to `set_readings` with entries in the same order to keep the index. Use `select` for an app-driven choice. `GlanceState::Stale` and `Offline` freeze the controls and show the supplied status. Missing or empty feeds show a dash.

If migrating from the strip preview, use each concrete card type in place of `WatchCard<R>`. The preview's `WatchReading` trait and `with_words` for the shared strip have been removed.

Run `cargo run --example glance_watch`. Add `-- --widget weather-radar --compact` for just the radar at phone width.
