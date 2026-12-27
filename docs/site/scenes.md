# Places, media and small pleasures

```demo
route: scenes
title: A day trip
size: l
load: eager
caption: Pick an hour on Plan and check the tide on Shore. Choose seats together on Train and play the silent window guide. A photo edit becomes the cover for the trip.
```

The trip to Gull Sound keeps your choices while you switch views. The fares, forecasts and tide times are fictional. No seats are booked. The guide pauses when you leave Train and ends after the last caption.

Run the same screen with `cargo run --example scenes`. For individual examples use `--widget weather` or another widget name from `examples/gallery/scenes.rs`. Both support `--snapshot FILE`, `--compact`, `--width N` and `--light`.

| You want to | Use |
| --- | --- |
| Check the hourly forecast | [`WeatherPanel`](#weatherpanel) |
| Compare local dates and clock faces across time zones | [`WorldClock`](#worldclock) |
| Check sunrise, sunset and the hours of daylight | [`DaylightPanel`](#daylightpanel) |
| Compare high and low tide times and heights | [`TideChart`](#tidechart) |
| Grow a habit garden from seven daily totals | [`HabitGarden`](#habitgarden) |
| Seek by chapter in a podcast or audiobook | [`EpisodePlayer`](#episodeplayer) |
| Choose a photo edit and compare it with the original | [`PhotoPicker`](#photopicker) |
| Choose seats in a coach, cinema, hall or plane | [`SeatPicker`](#seatpicker) |
| Follow live sports scores, the game clock and the lead | [`Scoreboard`](#scoreboard) |

For the panels that compare readings, data comes from your app. Call `set_pages` and redraw when they change.
The panel keeps the same index where possible. Use `select` for a particular
index, `current` for the visible item and `take_changed` for the index a
person chose. Empty collections explain what is missing. A single reading
needs no navigation. Nothing requests a frame while idle or hidden.

## WeatherPanel

Check the temperature and see where the sun or moon will be at each hour.

```shot
name: widget-weather
frame: window
alt: Sunset over Aster Vale with hourly temperatures and weather symbols
```

```rust
use rusty_gui::{Forecast, Sky, TemperatureUnit, WeatherPanel};

let panel = WeatherPanel::new([
    Forecast::new("High Fell", 16, 13.5, Sky::PartlyCloudy)
        .with_daylight(330, 1190)
        .with_range(6., 15.),
    Forecast::new("High Fell", 17, 12, Sky::Rain)
        .with_rain_chance(80)
        .with_feels_like(10.),
]).with_unit(TemperatureUnit::Celsius);
```

Tap an hour or use Tab and the left and right keys. Home and End jump to
the ends. Drag the strip sideways or use the wheel to browse further.
The screen reader gets the time, sky and temperature together, and its
increment and decrement actions move to the next and previous hour.

Supply temperatures in Celsius. The panel converts before rounding and follows
the current region unless you choose a scale. Use `locale::follow_system()`
at startup to follow the device. Daylight defaults to 06:00 through 18:00.
Pass sunrise and sunset in local minutes after midnight for each reading.
The landscape is illustrative and precipitation stays still in every motion mode.

## WorldClock

Compare local dates and clock faces across time zones.

```shot
name: widget-clock
frame: window
alt: Three local clocks showing dates, UTC offsets and calling hours
```

```rust
use rusty_gui::prelude::*;

let zone = rusty_gui::civil::TimeZone::fixed(19_800);
let clock = WorldClock::new([
    LocalClock::new("North Tor", &zone, 1_800_007_800),
]);
```

Tap a row or use Up and Down to choose a city. Each row shows its local day, time and calling status. The default calling window is 09:00–20:00. Use `with_call_window` for different hours, including across midnight.

Use a time zone with transition rules for places with daylight saving. Pass Unix seconds and call `set_instant(rusty_gui::civil::unix_now())` on visible minute changes. The dial marks day from 06:00 to 18:00.

## DaylightPanel

Check sunrise, sunset and the hours of daylight.

```shot
name: widget-daylight
frame: window
alt: An orange sun moving along an arc from sunrise to sunset
```

```rust
use rusty_gui::prelude::*;

let sun = DaylightPanel::new([SunDay::new("Today", 360, 1080, 570)]);
```

Tap the arrows or use Left and Right to compare days. A dotted line shows the rest of the path.

Supply local minutes after midnight for days with both events. Pass `None` for the current time on other dates. The arc illustrates progress through the daylight window. Its height is illustrative.

## TideChart

Compare high and low tide times and heights.

```shot
name: widget-tide
frame: window
alt: A rising tide at Gull Sound from a morning low to an afternoon high
```

```rust
use rusty_gui::prelude::*;

let tides = TideChart::new([TideLeg::new("Gull Sound", 430, 42, 815, 326)]);
```

Tap the arrows or use Left and Right to visit consecutive tides.

Supply observed or predicted turns in local minutes after midnight and centimetres above the same datum. The curve illustrates direction only. Use the original tables for navigation.

## HabitGarden

Grow a habit garden from seven daily totals.

```shot
name: widget-garden
frame: window
alt: Wildflowers for reading goals met and seedlings for shorter days
```

```rust
use rusty_gui::prelude::*;

let garden = HabitGarden::new([HabitWeek::new("Reading minutes", [24,9,0,16,7,21,28], 15)]);
```

Tap an arrow or press Left or Right to change habits. A sprout grows with progress and blooms when the goal is met.

Pass totals oldest first. Use `with_first_weekday(1)` for Monday or accept the region’s week start. Use `with_unit("min")` to name the goal unit and `through_today()` to keep the last day open. An incomplete day today preserves the streak. The streak counts consecutive successes ending on the last supplied day. Keep history in your app.

## EpisodePlayer

Seek by chapter in a podcast or audiobook.

```shot
name: widget-episode
frame: window
alt: Chapter two of The hidden orchard with its time range, waveform and elapsed and total time
```

```rust
use rusty_gui::prelude::*;

use std::time::Duration;

let audio = SoundTrack::new(vec![], Duration::from_secs(90));
let player = audio.with_chapters("Orchard", [
    Chapter::new(Duration::ZERO, "Gate"),
    Chapter::new(Duration::from_secs(42), "First harvest"),
]);
```

Tap the title or focus it and press Enter to choose a chapter by name and start time.
Scroll through the list, type the start of a title, or use Up, Down, Home and End.
Enter jumps to the highlighted chapter. Escape keeps your place.
Use the two arrows for adjacent chapters.

The title shows the chapter’s start and end. Ticks below the waveform mark chapter
starts. Hover near a tick for its name. Beside the wave, the elapsed time comes
first and the total length second. Drag to seek or use Left and Right for five
seconds at a time. Space plays or pauses when the waveform has focus.

Pass known recording length and chapter starts. Connect `take_event` to your player and feed its status to `follow`. The example is silent. Use `Chapter::with_cover` to provide your own picture.

## PhotoPicker

Choose a photo edit and compare it with the original.

```shot
name: widget-photo
frame: window
alt: A sailboat seen in two treatments with a row of edit thumbnails
```

```rust
use rusty_gui::prelude::*;

use rusty_gui::scene::ImageData;
use std::sync::Arc;

fn choose(raw: Arc<ImageData>, cool: Arc<ImageData>, warm: Arc<ImageData>) -> PhotoPicker {
    PhotoPicker::new(raw, [
        PhotoEdit::new("Cool", cool),
        PhotoEdit::new("Warm", warm),
    ])
}
```

Drag the divider or use Left and Right to reveal more of either picture. Tap a thumbnail or Tab to the edits and choose with the arrows, Home or End. The divider stays put as the edit changes.

Pass aligned, pre-rendered previews with the same aspect ratio. The picker does not modify the original. Use the index from `take_changed` to look up the edit in your app. Extra thumbnails wrap so the page can scroll as a whole.

## SeatPicker

Choose seats in a coach, cinema, hall or plane.

```shot
name: widget-seats
frame: window
alt: Four rows in a coach with two adjacent seats selected and crosses on taken seats
```

```rust
use rusty_gui::prelude::*;

let mut coach = SeatPicker::new("Coach 4", [
    ["6A", "6B", "6C", "6D"],
    ["7A", "7B", "7C", "7D"],
]).with_party_size(2).with_details([("7C", "$18"), ("7D", "$18")]);
coach.set_taken(["6A", "7B"]);
coach.select(["7C", "7D"]);
```

Rows of exactly four places are a coach: two and two with an aisle between them and windows at both sides. Call `without_aisle` when four seats stand side by side.

Any other plan comes from rows of any length. Give the rows from front to back and each row from left to right. An empty string is a gap, a column that is empty in every row is an aisle, and a row without seats is a cross-aisle.

```shot
name: widget-hall
frame: window
alt: A cinema below its screen with row letters, two aisles and two selected seats
```

```rust
use rusty_gui::prelude::*;

let hall = SeatPicker::new("Screen 2", [
    vec!["", "A2", "A3", "", "A4", "A5", ""],
    vec!["B1", "B2", "B3", "", "B4", "B5", "B6"],
])
.with_front("Screen");
```

`with_front` names what the first row faces. `with_windows` marks the outermost places as window seats, for a plane or train. When every label in a row starts the same way, such as `A1` or `12F`, that letter or number is shown beside the row.

A plan wider than the widget scrolls sideways inside it while the seats keep their size and the row letters stay. Swipe, drag with the mouse, scroll sideways or hold Shift with the wheel. Up and down still scroll the page.

Tap a seat or move with the arrow keys and press Space or Enter to toggle it. The plan follows the keyboard. Home and End find the first and last available seats. A single passenger can switch directly. For a full party, deselect one before adding another.

For two passengers, tap **Best 2 together** or Tab from the map and press Enter. This keeps a seat already chosen and fills its neighbor. Otherwise a coach gives the first free pair in row order and a hall the free pair nearest the middle. A pair never spans an aisle or gap. Use `with_details` for short prices or classes. These labels do not affect ranking.

Use a unique short label per seat. Refresh availability with `set_taken`. A lost seat also triggers `take_changed`. The app confirms reservations.

## Scoreboard

Follow live sports scores, the game clock and the lead.

```shot
name: widget-score
frame: window
alt: Kites and Finches in the third quarter with scores of 72 and 64
```

```rust
use rusty_gui::prelude::*;

let game = MatchScore::from_periods("Q3", "Kites", "Finches", [
    ("Q1", 21, 23), ("Q2", 28, 19), ("Q3", 23, 22),
]).with_time_left(std::time::Duration::from_secs(252));
let scores = Scoreboard::new([game]);
```

One game stands alone. For multiple games, tap an arrow or use Left and Right to move between matches. Screen readers hear both team names and scores.

Use `MatchScore::from_periods` to total individual periods including overtime and `with_badges` to include team artwork. Pass new scores and remaining time with `set_pages` when the feed changes. The clock stays still between updates. Supply the period or final status and nonnegative points for two sides. Long names shorten in the display.
