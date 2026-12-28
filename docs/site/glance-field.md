# Field notes

The size of a card changes the question it answers. A swimmer checks progress across a single length on a watch and compares a whole session on a larger screen.

```demo
route: glance-field
title: Field notes
size: l
caption: Choose a swimming lane, inspect a garden bed or turn over the Italian word.
```

Run `cargo run --example glance_field`. Add `-- --widget kiln-curve --compact --width 320 --light --snapshot kiln.png` to see the three sizes on a phone. Find all six feeds in `examples/gallery/glance/field.rs`.

| Card | Small | Medium | Large |
| --- | --- | --- | --- |
| `SwimSession` | A filled buoy per completed length | Position in this length and pace | Distance by set, with the best split starred |
| `IrrigationPlan` | Time left in the running zone | Selected bed and schedule | Bed outlines, moisture and watering order |
| `KilnCurve` | Chamber heat and error | The curve near the chosen moment | Whole schedule, remaining time and worst drift so far |
| `KnitGuide` | Current row and count until the yarn changes | Neighbouring rows | Whole chart with repeat brackets |
| `DailyWord` | Word and streak | Pronunciation and sentence | Turn over the word and review the week |
| `ParkingSession` | Time left around the car | Expiry, optional price and extension request | Route back to the bay |

## Supply the readings

Give each card a name and a sequence. `with_size` fixes the layout. Otherwise the rectangle chooses it. Replace the feed with `set_readings`. Empty and missing feeds show a dash. Stale and offline cards keep the last reading and the app's explanation. Only live cards take input.

```rust
use rusty_gui::{GlanceSize, KilnCurve, KilnSample};

let mut kiln = KilnCurve::new("Glaze", [
    KilnSample { minute: 0, target: 20, actual: Some(20), phase: "Start".into() },
    KilnSample { minute: 60, target: 180, actual: Some(172), phase: "Heat".into() },
    KilnSample { minute: 120, target: 350, actual: None, phase: "Hold".into() },
]).with_size(GlanceSize::Large);
kiln.select(1);
assert_eq!(kiln.selected(), Some(1));
```

Use `select(index)` to set a zero-based position. Swipe horizontally or use Tab and the arrow keys to compare sets, zones or readings. Assistive controls can increment and decrement. `take_change()` returns the last choice. Tap a lane or zone on the large cards. The small garden follows the running zone automatically. Browsing never operates a valve.

- Give each `SwimSet` a target in lengths, a completed count, position in the current length as a percentage and a consistent `style` key per stroke. Splits and stroke counts are per length. The comparison accounts for pool length.
- Give each `WateringZone` its soil wetness in percent, running state and elapsed minutes. Supply its polygon and label point as fractions of the garden width and height, from the top left.
- Supply `KilnSample` values in increasing minutes. Elapsed and remaining time both appear in hours and minutes. Use `None` for future measurements. Select the latest measurement for a live firing. Selecting an earlier point replays the firing up to that time. The solid measured trace stops there, while the dashed target continues.
- Supply `KnitRow` values from bottom to top. Each stitch from left to right uses base yarn (`false`) or contrast yarn (`true`). Set `worked` to the count already knitted and `repeat` to the motif width when applicable. Next row wraps to the first row.
- Supply this week's `StudyWord` values, today's first, with day labels, pronunciation, example, translation and streak. Tap the word or press Enter or Space to turn it over. Selecting or loading a word hides its meaning again.
- Supply a `ParkingSpot` with paid duration and remaining minutes, formatted price if known, distance and clockwise bearing from north. A `ParkingPlan` uses the same normalized coordinates as the garden. The route starts at the walker and ends at the bay. Handle `take_find()` for directions and `take_extend()` to offer an extension. The app confirms payment and supplies the updated time.
