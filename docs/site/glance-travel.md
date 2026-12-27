# Glance cards for travel

```demo
route: glance-travel
title: Travel cards
size: l
caption: Press a step of the route, hold a direction on the compass or point at the heights of the tour.
```

| You want to | Use |
| --- | --- |
| Give directions turn by turn | [`Navigation`](#navigation) |
| Show the speed and the trip | [`SpeedTrip`](#speedtrip) |
| Follow a flight | [`FlightCard`](#flightcard) |
| Follow a parcel, a meal or a ride | [`ArrivalCard`](#arrivalcard) |
| Find a direction | [`CompassCard`](#compasscard) |
| Look back at a run, a ride or a hike | [`TrackCard`](#trackcard) |
| Show the weather | [`WeatherCard`](#weathercard) |
| Say when to leave for a bus or a train | [`DepartureCard`](#departurecard) |
| Ride a train and get off at the right stop | [`TrainRide`](#trainride) |
| See what is still ahead on a hike | [`MountainHike`](#mountainhike) |

A glance card answers one question. It has three layouts of their own: small for one number
or shape, medium with what belongs around it, and large with the whole story and its controls.
Call `with_size` to choose one, or give the card a rectangle and let it choose. When you change
the size, the same shapes move to their new places.

Every value comes from your app, with your units and words. Say how far it can be trusted with
`set_state`: `GlanceState::Live`, `Stale("12 min ago")`, `Offline("Not connected")` or
`Missing("No position yet")`. The picture turns gray and the second line says why. Nothing asks
for a frame while nothing moves, and with reduced motion everything stands in its place at once.

## Navigation

Give directions turn by turn on a map drawn from your own streets.

```shot
name: widget-navigation
frame: window
alt: Directions to turn right in 120 meters, small, medium and large, on a map with the way in blue
```

```rust
use rusty_gui::prelude::*;

// Meters east and south of any fixed point.
let at = |x: f32, y: f32| Point::new(x, y);
let map = StreetMap::new([
    MapStreet::new("Elm Street", [at(0., -300.), at(0., 300.)]),
    MapStreet::new("Oak Avenue", [at(-300., -120.), at(400., -120.)]).with_width(16.),
])
.with_ground(MapGround::Park, [at(20., -90.), at(90., -90.), at(90., 0.), at(20., 0.)]);

let mut card = Navigation::new(map, [at(0., 200.), at(0., -120.), at(300., -120.)])
    .with_steps([
        // The number is the point of the route where it happens.
        RouteStep::new(1, RouteTurn::Right, "Turn right").with_street("Oak Avenue"),
        RouteStep::new(2, RouteTurn::Arrive, "Arrive").with_street("Harbor Hall"),
    ])
    .with_size(GlanceSize::Large);

// With every new position:
card.set_progress(140.);
card.set_speed(Some(("26".into(), "km/h".into())));
card.set_summary("2 min", "480 m · 10:42");
assert_eq!(card.route_length(), 620.);
```

The arrow glides from one position to the next in the time you set with `with_fix_interval`,
a second by default. The map goes out by itself until the next turn is in the picture.
At the end change the summary to one about the whole trip, such as "Trip 7 min", because it
stands where the time left stood. `with_distance_format` writes distances your way, for example in miles.

In the large size press a step to see its place on the map, and press it again to go back to the
position. Up and Down walk through the steps, and Escape goes back. `take_preview` tells your app
about it. The compass turns the map with the heading. Screen readers hear the next step when it
changes and get the distance, the time and the speed as the description.

The card knows no roads and looks for no way: pass the streets, the route and the steps of your
own service. Do not use it as the only guide on the road.

## SpeedTrip

Show how fast it goes, the limit of the road, the last minutes and the trip so far.

```shot
name: widget-speed
frame: window
alt: A dial at 42 kilometers an hour below a limit of 50, small, medium and large, with the last minutes as a line
```

```rust
use rusty_gui::prelude::*;

let mut card = SpeedTrip::new(120.)
    .with_limit(50., "Limit 50")
    .with_trip("12.4 km", "32 min · average 23")
    .with_trace([0., 12., 28., 31., 26., 3., 0., 17., 34., 41., 37., 42.]);
card.set_speed(58.);
assert!(card.is_over());
```

The number is the top of the dial in your unit; `with_unit` names it and `with_format` writes it.
Call `set_speed` with each reading and `set_trace` with the last ones, evenly apart. Above the
limit the end of the arc turns red and the words get a warning sign. Pass `None` to `set_limit`
where no limit is known. The large size has a button for a new trip, by mouse, touch, Enter or
Space: `take_reset` says when it was pressed, and your app clears the numbers.

## FlightCard

Show how long it is until the next thing, how far the flight is, and what to know on the way.

```shot
name: widget-flight
frame: window
alt: A plane on an arc between two coasts, one hour and 24 minutes until landing, small, medium and large, with times, gate and seat
```

```rust
use rusty_gui::prelude::*;

let mut card = FlightCard::new(("Fern Bay", "14:05"), ("North Tor", "17:40"))
    .with_title("Flight 218")
    .with_headline("24 min", "until boarding")
    .with_facts([("Gate", "B12"), ("Seat", "14C"), ("Belt", "3")])
    .with_reminder("Tell me when boarding starts", false);
card.set_fact("Gate", "C4");
card.set_headline("1 h 24 min", "until landing");
card.set_progress(0.6);
assert_eq!(card.progress(), 0.6);
```

Times and places are your words, so each can be in the time of its own place.
`locale::current().minutes(845)` writes 14:05 as the region of the person does. `set_progress`
takes the part of the way that is done, from 0 at the gate to 1 after landing, and the plane
glides there. Put the most important fact first: medium shows two and large three. A changed fact
is read out by screen readers. The bell of the large size works by mouse, touch, Enter or Space;
`take_reminder` gives its new state, and your app sends the reminder. The globe is a drawing and
does not show where the places really are.

## ArrivalCard

Show when something is at your door, where it is now, and who brings it.

```shot
name: widget-arrival
frame: window
alt: A van on a street map on its way to a house, eight minutes away, small, medium and large, with the stages and the driver
```

```rust
use rusty_gui::prelude::*;

let streets = [
    MapStreet::new("Oak Avenue", [Point::new(0., 0.), Point::new(400., 0.)]),
    MapStreet::new("Elm Street", [Point::new(300., -200.), Point::new(300., 200.)]),
];
let way = [Point::new(0., 0.), Point::new(300., 0.), Point::new(300., -150.)];
let mut card = ArrivalCard::new(StreetMap::new(streets), way)
    .with_title("Parcel from Acme")
    .with_vehicle(ArrivalVehicle::Van)
    .with_headline("8 min", "arrives 10:42")
    .with_stages(["Packed", "On its way", "Delivered"], 1)
    .with_person("Robin", "White van")
    .with_actions([(IconName::Chat, "Message Robin")]);
card.set_progress(120.);
card.set_stage(2);
assert_eq!(card.stage(), 2);
```

Streets and the route are in meters, as for `Navigation`. Call `set_progress` with the distance
along the route, and the vehicle drives there. The map holds the vehicle and the door together and
moves closer as the way gets shorter. When the way is too long for the card, it runs out of the
picture until the door is near enough. Choose `Car`, `Van`, or `Other`, a dot for a bicycle or a
person on foot.

Give two to four stages in short words. Medium names the one it is in, large names all, and screen
readers hear a new one. The buttons of the large size work by mouse, touch and keyboard: Tab goes
from one to the next, Enter or Space presses it, and `take_action` gives its number.

## CompassCard

Show which way one looks, the way to a place, and how far off a direction one is.

```shot
name: widget-compass
frame: window
alt: A compass at 312 degrees with an arc of 54 degrees to a hut, small, medium and large
```

```rust
use rusty_gui::prelude::*;

let mut card = CompassCard::new(312.)
    .with_target(6., "Lake hut", "1.2 km")
    .with_position("840 m");
assert_eq!(card.turn(), Some(54.));
card.set_heading(350.);
card.set_held(Some(330.));
assert_eq!(card.turn(), Some(-20.));
```

Degrees go clockwise from north. Call `set_heading` as often as your sensor reports, and the dial
follows on the shorter way. `with_target` puts a place on the rim: work out its direction from your
position and pass it again as you move. An arc and an arrow show the side to turn to, and
"Straight ahead" replaces the degrees when less than three are left.

The lock of the large size holds the direction one looks in. Until it is pressed again, the card
shows how far one is off it. It works by mouse, touch, Enter or Space, and `take_change` tells your
app. When the sensor needs to be calibrated, set `GlanceState::Stale` with your own words.
`CompassWords` holds the letters of the dial and all other words in your language.

## TrackCard

Show where a run, a ride or a hike went and how high it climbed.

```shot
name: widget-track
frame: window
alt: A round of 8.4 kilometers over two hills, standing in space like a folded ribbon, small, medium and large, with its heights below
```

```rust
use rusty_gui::prelude::*;

let way = [(0., 0., 120.), (400., 0., 150.), (400., 300., 180.)];
let way = way.map(|(east, south, height)| TrackPoint::new(east, south, height));
let mut card = TrackCard::new(way)
    .with_title("Morning run")
    .with_headline("0.7 km", "Two hills round")
    .with_facts([("Climb", "60 m"), ("Highest", "180 m"), ("Time", "4:10")]);
assert_eq!(card.distance(), 700.);
card.look_at(Some(400.));
assert!(card.looked_at().is_some_and(|(_, height)| height > 149.));
```

Points are in meters, to the east and to the south of any place you choose, with the height above
the sea. Pass the whole track again to `set_track` while it goes on, and its end glides along. A
ring marks the start and a dot the end. `with_view` turns the track, for a way that hides behind
itself. A flat way looks flat: heights are drawn larger only when there are at least 40 meters
between the lowest and the highest place.

Point at the heights of the large size, drag along them, or press Tab and use the arrow keys, Home
and End. The place shows on both pictures with its way and height, and screen readers read them.
Escape lets go. `with_format` writes the place in your units. `looked_at` and `look_at` keep
another picture of the same track, such as your own map, at the same place. The track is read at
120 even steps, so a place can be a few meters beside the one you asked for. The card is about the
way; for times, pace and laps use [`WorkoutCard`](glance-body.md#workoutcard).

## WeatherCard

Show the sky and the temperature now, and how the day goes on.

```shot
name: widget-forecast
frame: window
alt: An afternoon sky over hills with the temperature in Fern Bay, small, medium and large, with the hours ahead and evening rain
```

```rust
use rusty_gui::prelude::*;

let mut card = WeatherCard::new([
    Forecast::new("Fern Bay", 16, 18.5, Sky::PartlyCloudy)
        .with_daylight(400, 1190)
        .with_range(8., 19.),
    Forecast::new("Fern Bay", 17, 17.5, Sky::Rain)
        .with_daylight(400, 1190)
        .with_rain_chance(80),
])
.with_unit(TemperatureUnit::Celsius);
card.look_at(Some(1));
assert_eq!(card.looked_at().map(Forecast::hour), Some(17));
```

The first `Forecast` is now, and the others follow hour by hour. One is enough for the small and
the medium size. Give each hour the sunrise and the sunset, and the sun and the moon stand where
they are at that hour. Blue bars show a chance of rain of 20 percent or more.

Point at the temperatures of the large size or drag along them, and the sky, the number and the
words change to that hour. With the keyboard, press Tab and use the arrow keys, Home and End.
Escape goes back to now. Screen readers hear the time, the temperature, the sky and the chance of
rain of each hour.

Temperatures come in Celsius and are written in the unit of the region unless you choose one.
`WeatherWords` holds the words in your language. For a forecast to browse in a larger panel, use
[`WeatherPanel`](scenes.md#weatherpanel). The hills are a drawing and not the place itself.

## DepartureCard

Say when to leave for the next bus, train or boat.

```shot
name: widget-departure
frame: window
alt: Twelve minutes until one has to leave for bus 7 to Harbor, small, medium and large, with the stops the bus still has to pass and the next departures
```

```rust
use rusty_gui::prelude::*;

let mut card = DepartureCard::new(
    600., // ten o'clock
    6.,   // minutes to the stop on foot
    [
        LineDeparture::new("7", "Harbor", 618)
            .with_platform("Stand B")
            .with_stops(["Mill Lane", "Park", "Oak Avenue"], Some(1.4)),
        LineDeparture::new("12", "North Tor", 627).with_last(true),
    ],
);
assert_eq!(card.leave_in(), Some(12));

// Later the first one can no longer be reached on foot.
card.set_now(613.);
assert_eq!(card.chosen().map(LineDeparture::line), Some("12"));
```

The dial begins at now and goes around in 30 minutes, or in 60 when more are left. The arc is the
time you still have, the dots are the way on foot, and the ring at their end is the departure.

A departure that is cancelled, or too close to reach on foot, makes room for the next one, and the
card says why. Call `set_departures` when a delay arrives, and add
`with_platform_change(true)` when it leaves from another platform. Screen readers hear a new
departure, a delay, another platform or a cancellation at once, but not every minute that passes.

Press **I am on my way** in the large size, and the card stays with that departure and counts the
minutes until it leaves. It lets go when that one has left or is cancelled. `take_change` tells
your app about the press, for example to send a reminder.

The card has no clock. Call `set_now` every few seconds with the time at the stop, in minutes after
midnight, and go on counting past 1440 for departures after midnight. `DepartureWords` holds the
words in your language.

## TrainRide

A ride on a train or a metro. The hills go by at the window, or the lamps of the tunnel, and
the line shows the stops that are left until yours.

```shot
name: widget-train
frame: window
alt: A white train with a blue stripe rides past hills and trees. The card says 22 minutes and 3 stops until Clearwater, with the line and its stops below
```

```rust
use rusty_gui::{RideKind, RideStage, RideStop, TrainRide};

let mut ride = TrainRide::new("Line 4", [
    RideStop::new("Harbor").with_minute(842),
    RideStop::new("Old Mill").with_minute(849).with_note("Change to line 2"),
    RideStop::new("Fern Bay").with_minute(861),
])
.with_kind(RideKind::Land)
.with_now(845)
.with_exit(2);

// Between the first stop and the second, from a position or from the timetable.
ride.set_at(0.6);
assert_eq!(ride.stops_left(), 2);
if ride.take_wake() {
    println!("the next stop but one is yours: ring");
}
ride.set_stage(RideStage::Held("Signal ahead is red".into()));
```

`set_at` counts in stops: 0 is the first one, and 1.5 is halfway between the second and the
third. Times are minutes of the day, also past midnight. `set_delay` moves the arrival.

In Large, drag the ring along the line to choose the stop where you get off, or use the
arrow keys. `take_exit` tells your app. With **Wake me one stop before**, `take_wake` is true
once when the train reaches that stop. The card makes no sound: play yours, or send a notice.

The picture moves only while the train does. `RideKind::Tunnel` is for a metro, and `RideWords`
holds the words in your language.

## MountainHike

A walk in the mountains with its real heights, and how long it still is.

```shot
name: widget-hike
frame: window
alt: A mountain ridge with a lake, a summit flag and a hut. The way walked is red, and the card says how long it is still and that Eagle peak comes next
```

```rust
use rusty_gui::{HikeKind, HikeStop, MountainHike};

// Kilometers from the start, and the height in meters.
let mut hike = MountainHike::new("Eagle ridge", [(0., 1120.), (3.2, 1640.), (6.8, 2310.), (9.5, 1480.)])
    .with_stops([
        HikeStop::new(HikeKind::Water, "Mirror lake", 3.2),
        HikeStop::new(HikeKind::Summit, "Eagle peak", 6.8),
    ])
    .with_snow(2100.);

// With every position:
hike.set_walked(3.2);
assert_eq!(hike.climb_left().round(), 670.);
assert!(hike.time_left().as_secs() > 2 * 3600);
hike.set_warning("Thunderstorm from 3 PM");
```

In Large, take the small ring on the ridge and drag it along the way to see how far and how high
a place is. A finger beside the ring moves the page as usual. The arrow keys do the same, and
**Back** or Escape returns to where you are.

The time comes from the distance and the climb by the usual rule for hikers. Once your app knows
how fast the person is, correct it with `with_pace`: 1.2 is a fifth faster than usual. The time is an
estimate, so leave room for rests and the weather.
