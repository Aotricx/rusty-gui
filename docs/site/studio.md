# Making and choosing

Try each control with a keyboard or a finger. Run one sample locally with `cargo run --example studio -- --widget group-schedule`. For a phone picture add `--compact --light --snapshot shot.png`.

```demo
route: studio
title: Making and choosing
size: l
caption: Try the controls in the live gallery. Changes stay in the sample.
```

| You want to | Use |
| --- | --- |
| Find time for a group | [`Availability`](#availability) |
| Trim a clip at a marked time | [`RangeSlider`](#rangeslider) |

## Availability

Find openings shared by everyone, without showing private meeting titles.

```shot
name: widget-group-schedule
frame: window
alt: Five schedules with bands marking four common openings
```

```rust
use rusty_gui::{Availability, Meeting, SimpleDate};

if let Some(day) = SimpleDate::new(2026, 5, 4) {
    let busy = Meeting::new("a", "Busy", day, 540, 585);
    let group = Availability::new(day, &[]).with_duration(45)
        .with_people([("Mira", busy.into_iter().collect()), ("Nina", vec![])]);
    assert_eq!(group.openings()[0], 585..630);
}
```

Tap a time or use Up, Down and Enter. Hover or focus a time to see its band across the calendars. Read `take_selection()` to draft an invitation. Each calendar must use the same local day and time zone. `update` returns to combined mode.

Slots start on quarter hours when possible. A shorter gap keeps its first minute if rounding would lose it. Use `with_exact_starts(true)` to start at the first minute of each gap, `with_start_step` to change alignment in minutes and `with_suggestions_per_gap` to change the number of non-overlapping suggestions (four by default).

## RangeSlider

Keep a piece of a recording and see its duration while trimming.

```shot
name: widget-trim-range
frame: window
alt: A waveform with five cue points and the selected minute and eight seconds
```

```rust
use rusty_gui::RangeSlider;

let clip = RangeSlider::new(0., 120., 24., 92.)
    .with_histogram([0.2, 0.8, 0.7, 0.1])
    .with_named_markers([(24., "Arrival"), (92., "Close")])
    .with_kept_length(true);
assert_eq!(clip.range(), (24., 92.));
```

Hover a cue to read its name. Tap the strip to move the closer end to the nearest cue, or drag the rail between the handles to move both. Tab switches ends, Page Up and Page Down jump between cues and arrows fine-tune. The step and minimum gap still apply. Use the same units for peaks along the strip, cues and range. The app applies the cut.
