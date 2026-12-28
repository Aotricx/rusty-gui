# Field notes

These six cards let someone follow a sequence or turn over a reminder without opening a second page.

```demo
route: glance-field
title: Field notes
size: l
caption: Choose Next set to compare strokes, or turn over the Italian word to check your answer.
```

Run `cargo run --example glance_field` to try every size. Add `-- --widget kiln-curve --compact --width 320 --light --snapshot kiln.png` for a phone picture. The samples are in `examples/gallery/glance/field.rs`.

| Card | What to supply | What the person sees |
| --- | --- | --- |
| `SwimSession` | A `SwimSet` for each stroke and lane | Distance for this set, time and stroke count per length, and session distance |
| `IrrigationPlan` | A `WateringZone` for each bed in watering order | Start time and minutes watered out of the scheduled duration. Browsing never starts a valve. |
| `KilnCurve` | A `KilnSample` for each reading in increasing elapsed minutes | Actual °C on a solid line and target °C on a dashed line. Step through the firing to compare them. |
| `KnitGuide` | A `KnitRow` per row from the bottom up, with one boolean per stitch in left-to-right chart order | A two-colour repeat. The marker follows the row and the instructions give the runs of each yarn (B for base and C for contrast). |
| `DailyWord` | A `StudyWord` with a streak in days, a translation and a short example | The answer stays hidden until the reader turns the card over. |
| `ParkingSession` | A `ParkingSpot` with time left, expiry, bay, landmark, distance and compass bearing | Switch between the meter and the way back. North is up. Refresh distance and minutes from the app. |

```rust
use rusty_gui::{GlanceSize, IrrigationPlan, WateringZone};

let zone = WateringZone {
    zone: "Herbs".into(),
    start: "06:20".into(),
    minutes: 12,
    elapsed: 8,
};
let mut plan = IrrigationPlan::new("Garden", [zone]).with_size(GlanceSize::Small);
assert_eq!(plan.selected(), Some(0));
```

Tap the small card or the action on a wider card. Tab followed by Space or Enter does the same. A sequence wraps to the first reading. Use `take_change()` to collect the chosen zero-based index and `select(index)` to set one from the app. A single entry in a sequence needs no navigation. The word and parking cards turn over in place. Use `set_readings` to replace the feed. Updating the parking position keeps directions open. Selecting or loading a word hides its answer.

Without `with_size` the rectangle chooses the layout. Empty and missing feeds show a dash. Stale and offline feeds retain the last picture and show the app's explanation. Only live readings take input. No card polls a clock or device.
