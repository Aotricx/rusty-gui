# Live reports

Pass a report to the constructor and call `update` when the source changes. The picture moves to the new reading and comes to rest. Live surf also animates between readings. The cards never guess how much time or distance has passed between reports.

```demo
route: glance-updates
title: Live reports
size: m
caption: Compare the three sizes. The muted copy keeps the last reading and shows its age.
```

Use `with_size(GlanceSize::Small)` to pin a layout. Call `set_state(GlanceState::Stale("12 min ago".into()))` for an old report, `Missing` to hide the reading or `Live` when reports resume. The caller supplies the age.

Run `cargo run --example glance_updates -- --widget parcel` to see one subject. The sample reports are in `examples/gallery/glance/updates.rs`.

## ParcelRoute

Give `ParcelScan` the stops in order, a fractional position (2.5 means halfway from the third to the fourth stop), a local time and a `ParcelStage`. The schematic map pins the package above the route. Stops remaining include the destination. The large map labels the next stop and destination. Delayed shows the revised time and Delivered puts the parcel at the destination.

## TideSurf

Give `SurfReport` evenly spaced levels in meters, the local `start_hour`, the duration in `hours` and the elapsed fraction in `now`. The `best` field now takes a range of hour offsets. For a 6 AM start, `2.0..4.0` shades 8–10 AM. The curve flattens at turning points. The high and low markers refer to the supplied samples. Live waves follow the reported height and period. A flat sea, an old report or reduced motion stops the waves.

## GolfApproach

Set the hole number, par, front, middle and back yardages, wind label, bearing in `wind_from` (degrees clockwise from north) and ball landings in `HoleReport`. Each landing is a pair of fractions from left to right and from tee to green. This is a schematic fairway.

## Greenhouse

Pass Celsius, relative humidity, soil moisture, lux and roof opening in `GreenhouseReport`. Leaves droop and turn yellow as the soil dries. The roof panels lift as the vents open. The large view pairs the light reading with the sun behind the glass and shows separate meters for humidity and soil moisture. The picture illustrates readings and makes no watering decisions.

## KitchenScale

Use `ScaleReading::new(gross_grams, recipe, step)` with ingredient names and gram targets. Set the step from zero. The scale displays net grams, a single target bar and the amount left or over. At the target the display confirms it. Press Tare by touch or keyboard to subtract the current gross weight from later reports. Read `grams()` for net mass and call `clear_tare()` to restore the gross reading. Tare is local and available only with live data.

## PrinterFarm

Pass a vector of `PrintJob`s in machine order. Use the machine name for each job. The card shows every print and flags the first fault by name. On the large card one or two machines share a row, six form two rows of three and twelve form three rows of four. Each has its name, time left or status and progress directly underneath. When there is too little room for labels the card keeps the pictures and a summary. Screen readers get the complete list of jobs.

## KiteWind

Use `WindReport` with the bearing the wind comes from, speed and gusts in knots and a preferred range. North is up. The fan opens downwind. The speed scale marks sustained wind with a dot and gusts with a triangle. Its highlighted segment shows the preferred range. A gust above the upper bound takes priority over a lull.

## ChessGame

Create `GameReport::new(clock, score)` from a `ChessClock` with a FEN position, last move and time left for each side. Send another report whenever the move or times change. Set `with_running(true)` on the clock to mark the active side. The white and black pawns identify the clocks. The trail connects the start and end of the last move. Positive scores favor White, in pawns. The card displays the supplied evaluation without analyzing the position.
