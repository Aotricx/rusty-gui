# Living figures

Four widgets that make numbers and progress worth looking at: a number that rolls to its new value, a year of days, a dial with zones, and a light that runs round whatever is being worked on.

For charts, meters and rings see [Widgets](/widgets/).

```demo
route: figures
title: Living figures
size: l
caption: The gallery section, running here. Press New order, drag the slider and walk through the days.
```

| You want to | Use |
| --- | --- |
| Show a number that changes | [`AnimatedNumber`](#animatednumber) |
| Show how busy every day of a year was | [`ActivityCalendar`](#activitycalendar) |
| Show whether a value is still good | [`Gauge`](#gauge) |
| Show that something works on a card or field | [`GlowFrame`](#glowframe) |

## AnimatedNumber

A number that rolls to its new value like the counter of a gas pump. Only the digits that change move, each the shorter way.

```shot
name: widget-animated-number
frame: window
alt: The number $48,209.50 in large digits above the buttons New order and Refund
```

```rust
use rusty_gui::{AnimatedNumber, NumberSize};

let mut revenue = AnimatedNumber::new(1_204.5)
    .with_decimals(2)
    .with_prefix("$")
    .with_size(NumberSize::Hero)
    .with_label("Revenue");
revenue.set_value(1_310.25);
assert_eq!(revenue.text(), "$1,310.25"); // at once, while the picture still rolls

let share = AnimatedNumber::new(0.4).with_suffix(" %").with_separators('.', ',').with_decimals(1);
assert_eq!(share.text(), "0,4 %");
```

- **Screen readers** hear the new value and never the digits on the way. `with_announcements(true)` reads each change out; leave it off for a number that changes every second.
- **Losses.** The minus stands before the currency: −$1,204.
- **Little room.** A number wider than its place gets smaller, so that no digit is cut off.
- **Reduced motion.** The new number is simply there.

## ActivityCalendar

Every day as a small square, the busier the stronger its color. It shows as many weeks as fit, the last ones first, and on a phone the last months.

```shot
name: widget-activity-calendar
frame: window
alt: A year of small squares in columns of weeks with the names of the months above, and the number of commits below
```

```rust
use rusty_gui::{ActivityCalendar, SimpleDate};

let today = SimpleDate { year: 2026, month: 5, day: 20 }; // or SimpleDate::today()
let counts = (0..365).map(|day| day % 7); // the oldest day first, the last one is today
let mut year = ActivityCalendar::new(today, counts)
    .with_label("Commits")
    .with_unit("commit", "commits");
assert_eq!(year.count_on(today), Some(0));

if let Some(day) = year.take_pressed() {
    println!("show the work of {day:?}");
}
```

- **Days in words.** The line below names the day under the pointer or the keyboard cursor and its number, so nobody has to tell two shades apart.
- **Region.** Weeks begin on the day the region of the person begins them, see `locale::follow_system()`.
- **Keyboard.** The arrow keys go by day and week, Home and End to the ends, and Enter presses a day.
- **Colors.** `with_color` replaces the accent.

## Gauge

A dial for a value with limits. Zones say in a word and a color whether it is still good, and a goal marks where it should go.

```shot
name: widget-gauge
frame: window
alt: A round dial at 78 °C with a green, a yellow and a red part. The word Warm stands below the number
```

```rust
use rusty_gui::{Gauge, GaugeZone, ZoneTone};

let mut heat = Gauge::new(20., 110., 45.)
    .with_label("Processor")
    .with_unit("°C")
    .with_zones([
        GaugeZone::new(70., "Normal", ZoneTone::Good),
        GaugeZone::new(90., "Warm", ZoneTone::Warning),
        GaugeZone::new(110., "Hot", ZoneTone::Danger),
    ]);
heat.set_value(78.); // the pointer glides there
assert_eq!(heat.zone().map(|z| z.name.as_str()), Some("Warm"));

let steps = Gauge::new(0., 10_000., 7_240.).with_label("Steps").with_goal(8_000.);
assert_eq!(steps.value(), 7_240.);
```

- **Zones.** Each one ends at its number and the next begins there. Its name stands below the value, so the color is never alone.
- **Without zones** the arc has the accent of the theme.

## GlowFrame

A light that runs round the edge of a card, a field or a panel while something works on it. It wraps any widget and takes neither room nor events from it.

```shot
name: widget-glow-frame
frame: window
alt: A card named Quarterly report with a soft light on its edge, above a Stop button
```

```rust
use rusty_gui::{Card, GlowFrame};

let mut card = GlowFrame::new(Card::new().with_title("Quarterly report"))
    .with_status("Summarizing");
card.set_active(true);  // the light fades in
card.child_mut();       // the card itself
card.set_active(false); // and out again
assert!(!card.is_active());
```

- **For whom.** `with_status` tells a screen reader what the light tells the eyes, and `set_status` what the work has come to.
- **Shape.** The light follows the corners of a card. For another shape give `with_radius`.
- **Colors.** `with_colors` takes the head and the tail of the light.
- **Rest.** A frame that is not active draws nothing and asks for no frames. With reduced motion the whole edge shines and stands still.

## What they cost

Paint times of a release build on an Apple laptop, for one frame at 2× scale. A display with 120 frames a second leaves 8.3 ms for each.

| Widget | For the graphics card | Software renderer |
| --- | --- | --- |
| Animated number, 8 digits | 0.004 ms | 0.12 ms |
| Glow frame, 420 × 90 px | 0.01 ms | 2.1 ms |

The other two only paint when something changes.

## See it in an example

```sh
cargo run --release --example figures
cargo run --release --example figures -- --widget gauge
cargo run --release --example gallery -- --section figures
```

[`examples/gallery/figures.rs`](../../examples/gallery/figures.rs) has the samples of this page.
