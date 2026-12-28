# Live reports

Pass a report to the constructor and call `update` when the source changes. The picture moves to the new reading and comes to rest. The cards never guess how much time or distance has passed between reports.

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

Give `SurfReport` evenly spaced tide levels in metres and the elapsed fraction of the forecast. The dot interpolates between samples. Wave height and period are separate from the tide. Supply the wind and preferred local window.

## GolfApproach

Set the hole number, par, front, middle and back yardages, wind and ball landings in `HoleReport`. Each landing is a pair of fractions from left to right and from tee to green. This is a schematic fairway.

## Greenhouse

Pass Celsius, relative humidity, soil moisture, lux and roof opening in `GreenhouseReport`. The leaves droop as moisture falls and the glazing follows the vents. The picture illustrates readings and makes no watering decisions.

## KitchenScale

Use `ScaleReading::new(gross_grams, recipe, step)` with ingredient names and gram targets. Set the step from zero. The scale displays net grams, a single target bar and the amount left or over. At the target the display confirms it. Press Tare by touch or keyboard to subtract the current gross weight from later reports. Read `grams()` for net mass and call `clear_tare()` to restore the gross reading. Tare is local and available only with live data.

## PrinterFarm

Pass a vector of `PrintJob`s in machine order. Use the machine name for each job. The card shows every print and flags the first fault by name. The first row has three time or status labels. Screen readers get the list of jobs.

## KiteWind

Use `WindReport` with the bearing the wind comes from, speed and gusts in knots and a preferred range. North is up. The fan opens downwind. The kite shows sustained speed and the inner arc tracks gusts. A gust above the upper bound takes priority over a lull.

## ChessGame

Create `GameReport::new(clock, score)` from a `ChessClock` with a FEN position, last move and time left for each side. Send another report whenever the move or times change. White’s clock is first. Positive scores favour White, in pawns. The card displays the supplied evaluation without analysing the position.
