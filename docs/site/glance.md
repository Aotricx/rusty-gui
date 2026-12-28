# Glance cards

One subject and one answer, seen in a second. Every card has three layouts drawn for their size: **small** for one number or shape, **medium** with what belongs around it, and **large** with the whole story and its controls.

```demo
route: glance
title: Glance cards
size: l
caption: Choose Travel, Body, Home, Time, Free time, Work, Daily life, Live views, Science, Music, Games, Field notes, Little worlds, Live reports or Board. Press a step of the route, drag the dome of the thermostat or play the drums.
```

| Subjects | Guide |
| --- | --- |
| Directions, speed, flights, parcels, the next bus or train, the ride on it, a hike, a compass, past tours and the weather | [Travel](glance-travel.md) |
| Temperature, light, energy, the car, air, washing machine, oven, espresso, robot vacuum, door lock, music and batteries | [Home](glance-home.md) |
| Heart rate, goals of the day, steps, sleep, workout, interval training, rowing, breathing, water, medicines and readings | [Body and health](glance-body.md) |
| Timers, the next alarm and meeting, the hours of other places, a price, a market with its orders, a budget, a day that matters and a match | [Time and money](glance-time.md) |
| Plants, the sky tonight, a 3D print, drum pads, a sailing boat, an aquarium and a chess clock | [Free time](glance-free.md) |
| A release that a person launches, and a rack of servers | [Work](glance-work.md) |
| Orbits, engines, wind power, seismic traces, microscopy, depth, gears, cranes, atoms and prisms | [Science and machines](glance-science.md) |
| Swimming, irrigation, firing clay, knitting, language study and parking | [Field notes](glance-field.md) |
| Track changing readings and deliveries | [Live reports](glance-updates.md) |
| Sourdough, a fireplace, a nest box, fireflies, a volcano and butterflies | [Little worlds](glance-worlds.md) |
| Aim a shot, trace a route, follow a car or cast a line | [Games, sport and nights out](glance-play.md) |
| Bedtime, blood pressure, a cycle, moods, muscles, the day of a baby or a pet, a spirit level, coffee by hand, a barbell, a run, a metronome and a tuner | [Daily life](glance-daily.md) |
| Forecasts, lifts, golf, bees, flight logs, exposure, radio, radar, elevators, lockers and games | [Live views](glance-watch.md) |
| Patch cables, records, loops, equalizers, tape, chords, theremin, kalimba, envelopes and the circle of fifths | [Making music](music.md) |
| Cards on a grid that a person arranges | [A board people arrange](glance-board.md) |

## Choose a size

Give the card a rectangle and it takes the layout that fits, or fix one with `with_size`. When the size changes, the same shapes move to their new places, so nobody loses sight of the number.

| Size | Drawn for | Shows |
| --- | --- | --- |
| `GlanceSize::Small` | 160 by 160 | One number or shape and a word |
| `GlanceSize::Medium` | 340 by 160 | The answer and what belongs around it |
| `GlanceSize::Large` | 340 by 360 | The whole story with its controls |

```rust
use rusty_gui::prelude::*;

let hall = Thermostat::new("Hall", 21.5).with_size(GlanceSize::Small);
assert_eq!(GlanceSize::for_rect(Rect::new(0., 0., 340., 160.)), GlanceSize::Medium);
# let _ = hall;
```

## Say how far a reading can be trusted

A card never makes up a value. Pass a `GlanceState` with your own words: `Live`, `Stale` with the age of the reading, `Offline`, or `Missing` when there was none yet. An old picture turns gray and says why, and a missing number is a dash and not a zero.

## Make your own

`GlanceCard` is the frame of all of them. `begin` tells which layout to draw, `part` moves a piece from one size to the next, and `paint_card`, `paint_picture` and `paint_words` draw the surface, the picture and the two lines of text. After `paint_card`, clip to `open_area` so that nothing shows beside the card while it grows, and paint a part as strong as `presence` says so that a new one fades in. It asks for frames only while something moves and stands still with reduced motion.
