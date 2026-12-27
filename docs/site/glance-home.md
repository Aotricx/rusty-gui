# Glance cards for the home

```demo
route: glance-home
title: Home cards
size: l
caption: Drag the dome of the thermostat, dim the lamp or lock the door.
```

| You want to | Use |
| --- | --- |
| Set the temperature of a room | [`Thermostat`](#thermostat) |
| Switch, dim and tint a lamp | [`RoomLight`](#roomlight) |
| See where the power of a house comes from | [`HomeEnergy`](#homeenergy) |
| Watch and steer how a car charges | [`CarCharge`](#carcharge) |
| See how good the air is | [`AirQuality`](#airquality) |
| See how long a washing machine or an oven takes | [`HomeAppliance`](#homeappliance) |
| Make an espresso and stop it at the right weight | [`EspressoShot`](#espressoshot) |
| See where a robot vacuum was and send it to a room | [`RobotVacuum`](#robotvacuum) |
| See whether a door is locked, lock and unlock it | [`DoorLock`](#doorlock) |
| See what plays, pause and skip | [`NowPlaying`](#nowplaying) |
| See which device needs charging | [`DeviceBatteries`](#devicebatteries) |

Every card has a small, a medium and a large layout. `with_size` fixes one. Without
it the rectangle decides. All values come from your app, and the card reports what a
person wants. Send that to the device, then call the setters with what it answers.

Tab goes through the controls of a card. `with_state` marks a reading that is old,
missing or not connected. A card that is not connected takes no orders.

## Thermostat

Turn the dome to set the target. The light is warm while the device heats and cool
while it cools, and gone when it rests.

```shot
name: widget-thermostat
frame: window
alt: A living room heating from 19.5 to 22.5 degrees, small, medium and large, with the plan of the day
```

```rust
use rusty_gui::{
    ClimateActivity, ClimateMode, ClimatePeriod, GlanceSize, Thermostat, ThermostatChange,
};

let mut room = Thermostat::new("Living room", 22.5)
    .with_now(19.5)
    .with_mode(ClimateMode::Heat)
    .with_activity(ClimateActivity::Heating)
    .with_humidity(46)
    .with_fan(false)
    .with_plan(
        [
            ClimatePeriod::new(17 * 60, 22.5, "Evening"),
            ClimatePeriod::new(22 * 60 + 30, 17., "Night"),
        ],
        18 * 60 + 25,
    )
    .with_size(GlanceSize::Large);

// After each event:
match room.take_change() {
    Some(ThermostatChange::Target(degrees)) => println!("set {degrees}"),
    Some(ThermostatChange::Mode(mode)) => println!("switch to {mode:?}"),
    Some(ThermostatChange::Fan(on)) => println!("fan {on}"),
    None => {}
}
```

Small shows the target and two round buttons. Medium adds the next change of the plan.
Large has the mode, the fan and the whole day, where a warmer period stands higher.

| Key | On the dome |
| --- | --- |
| Up, Right | One step warmer |
| Down, Left | One step cooler |
| Page Up, Page Down | Ten steps |
| Home, End | The lowest and the highest target |
| Escape | Takes back a drag |

The arrow keys also go through the modes. A finger on the band turns the dome. A
finger inside it scrolls the page.

Temperatures are on the scale your app uses. The range is 10 to 30 in halves. Call
`with_range(60., 86., 1.)` for Fahrenheit and `with_unit` for other text behind the
number. A drag reports one change when it ends. `ThermostatWords` holds all words.

## RoomLight

See the light a lamp gives before you walk into the room.

```shot
name: widget-light
frame: window
alt: A lamp over a table at 75 percent, small, medium and large, with brightness, warmth and three scenes
```

```rust
use rusty_gui::{LightChange, LightScene, RoomLight};

let mut lamp = RoomLight::new("Dining table", 75.)
    .with_kelvin(3000., [2200., 6500.])
    .with_scenes([
        LightScene::new("Dinner", 35.).with_kelvin(2400.),
        LightScene::new("Work", 100.).with_kelvin(5000.),
    ]);

for change in lamp.take_changes() {
    match change {
        LightChange::On(on) => println!("on {on}"),
        LightChange::Level(percent) => println!("{percent} %"),
        LightChange::Kelvin(kelvin) => println!("{kelvin} K"),
        LightChange::Scene(index) => println!("scene {index}"),
    }
}
```

Small has the switch, Medium the brightness too and Large the color and the scenes.
The arrow keys change the brightness by five percent and the color by 100 K. Home and
End go to the ends. Enter and Space press the switch and the scenes.

The lamp can follow the hand: a drag reports every step, and `take_changes` gives the
latest of them. Turning up a lamp that is off switches it on. A lamp that is switched
off keeps its brightness. Without `with_kelvin` there is no bar for the color.

## HomeEnergy

See at a glance where the power comes from and where it goes. Light runs along the
cables in that direction, and faster when there is more power.

```shot
name: widget-energy
frame: window
alt: A house in the morning sun, small, medium and large, with power going to the battery and the grid and the curve of the day
```

```rust
use rusty_gui::{EnergyReading, GlanceSize, HomeEnergy};

let night = EnergyReading::new(0.4)
    .with_solar(0.)
    .with_battery(30., -0.4)
    .with_grid(0.);
let noon = EnergyReading::new(1.3)
    .with_solar(4.2)
    .with_battery(82., 1.8)
    .with_grid(-1.1);

let mut home = HomeEnergy::new("Birch House", noon)
    .with_time(12 * 60)
    .with_daylight([6 * 60, 20 * 60])
    .with_day([(0, night), (12 * 60, noon), (22 * 60, night)])
    .with_size(GlanceSize::Large);

// When the meter reports:
home.set_reading(noon);
```

All powers are in kilowatts. The battery takes its level in percent and what goes into
it, below zero when it gives power. The grid is below zero while the house sells. Leave
out what a house does not have, and it is not in the picture.

Small says what the house uses and what feeds it most. Medium lists the sun, the
battery and the grid. Large adds the day: the hill is what the sun gave, the line is
what the house used. Readings after the time of `with_time` count as a forecast and
are pale. Drag through the day and the picture shows that hour. Let go to come back.

| Key | On the day |
| --- | --- |
| Left, Right | One reading back or on |
| Page Down, Page Up | Ten readings |
| Home, End | The first and the last reading |
| Escape | Back to now |

`with_format` writes the numbers your way, and `EnergyWords` holds the words. The light
stands still with reduced motion, and while no power flows the card asks for no frames.

## CarCharge

The body of the car is the gauge: it is filled as far as the battery. Light runs along
the cable while power flows, and below 15 percent the green turns to amber.

```shot
name: widget-car
frame: window
alt: A car at its charger, filled with green up to 62 percent, small, medium and large, and the small one charged to its limit
```

```rust
use rusty_gui::{CarChange, CarCharge, CarPlug};

let mut car = CarCharge::new("Family car", 62.)
    .with_plug(CarPlug::Charging)
    .with_power("11 kW")
    .with_range("248 km")
    .with_ready(6 * 60 + 40)
    .with_limit(80., [50., 100.]);

match car.take_change() {
    Some(CarChange::Charging(on)) => println!("charge: {on}"),
    Some(CarChange::Limit(percent)) => println!("up to {percent}%"),
    None => {}
}
```

Small says how full it is and when it is ready. Medium adds the button that starts and
stops. Large adds the power, the range and a bar with the limit, which goes in steps of
five percent. The button does nothing without a cable or once the limit is reached.

| Key | On the limit |
| --- | --- |
| Up, Right | Five percent more |
| Down, Left | Five percent less |
| Home, End | The lowest and the highest limit |
| Escape | Takes back a drag |

Enter and Space press the button. Power and range are texts of your app, so that miles,
kilometers and any number format work. `CarWords` holds all other words.

## AirQuality

A view over hills. In clear air the last mountain is sharp, and in bad air it is gone.

```shot
name: widget-air
frame: window
alt: The clear air of a bedroom as a view over hills to the last mountain, small, medium and large, with the scale and four parts of the air
```

```rust
use rusty_gui::{AirBand, AirPart, AirQuality};

let mut air = AirQuality::new("Bedroom", 42.)
    .with_scale([
        AirBand::new("Good", 50.),
        AirBand::new("Fair", 100.),
        AirBand::new("Poor", 200.),
    ])
    .with_parts([
        AirPart::new("Fine dust", "8 µg/m³", 0.2),
        AirPart::new("CO₂", "980 ppm", 0.44),
    ])
    .with_advice("Air the room soon")
    .with_purifier(false);

if let Some(on) = air.take_purifier_change() {
    println!("switch the purifier: {on}");
}
```

The scale is yours: its numbers, its steps and their names. A value belongs to the first
step whose number it does not exceed. The first step is green and the last one red, with
its name beside it. The level of a part goes from 0 for clean to 1 for the worst of your
scale, and its value is a text of your app.

Small says the number and the step. Medium adds the scale and the worst part. Large has
up to four parts and the advice. With `with_purifier` Tab reaches a button for the device
that cleans the air, and Enter or Space presses it. `AirWords` names it. The picture stands still in good air
and with reduced motion.

## HomeAppliance

Look into the machine and see that it works. The frame of its door is the time, strong
for what is left and pale for what is done.

```shot
name: widget-oven
frame: window
alt: An oven that bakes a loaf for another 18 minutes, small, medium and large with the steps of its program, and a small one that is done
```

```rust
use rusty_gui::{HomeAppliance, ApplianceChange, ApplianceKind, ApplianceRun};

let mut oven = HomeAppliance::new(ApplianceKind::Oven, "Oven")
    .with_run(ApplianceRun::Running)
    .with_program([("Heat up", 10.), ("Bake", 35.)])
    .with_left(18.)
    .with_ready(18 * 60 + 42)
    .with_fact("200°", "Top and bottom")
    .with_more_time(5.);

match oven.take_change() {
    Some(ApplianceChange::Running(on)) => println!("work: {on}"),
    Some(ApplianceChange::MoreTime(minutes)) => println!("{minutes} minutes more"),
    None => {}
}
```

`ApplianceKind::Washer` has a round door with clothes that tumble in the water, also for
a dryer. The steps of the program add up to the whole time, and `with_left` tells which
one it is in. Call `set_left` when the machine reports, and `set_run` when it is done.

Small says how long it takes. Medium adds the button that makes it wait. Large adds the
program, one fact of your own and, with `with_more_time`, a button that asks for more.
Your app decides and answers with `set_left`. Tab goes through the buttons, Enter and
Space press them.

`with_format` writes the minutes your way. The picture stands still with reduced motion
and while the machine waits.

## EspressoShot

Watch the shot run into a glass cup on a scale, with the pressure on the machine.

```shot
name: widget-espresso
frame: window
alt: Espresso runs from a machine into a glass cup on a scale. The card says 22.8 of 36 grams, 18 seconds and 9.1 bar, with three recipes below
```

```rust
use rusty_gui::{EspressoChange, EspressoShot, EspressoStage, ShotRecipe};

let mut shot = EspressoShot::new(
    "Kitchen",
    [ShotRecipe::new("Ristretto", 24.), ShotRecipe::new("Espresso", 36.)],
)
.with_recipe(1)
.with_water("93°")
.with_stage(EspressoStage::Ready);

match shot.take_change() {
    Some(EspressoChange::SwitchOn) => println!("switch the machine on"),
    Some(EspressoChange::Brew(on)) => println!("run the pump: {on}"),
    Some(EspressoChange::Recipe(index)) => println!("use recipe {index}"),
    None => {}
}

// Each time the scale and the pump report:
shot.set_stage(EspressoStage::Brewing);
shot.set_shot(18., 24.6);
shot.set_pressure(Some(9.1));
```

The card orders nothing by itself. The machine stays as it is until your app answers with
`set_stage`. `Heating` takes how far it is, from 0 to 1, and `Fault` your own words, such
as "No water". A person can choose another recipe until the shot runs.

A machine without a scale passes `None` for the grams, and the card shows the seconds.

## RobotVacuum

The plan of a home with the way the robot took, so that you see what is clean.

```shot
name: widget-vacuum
frame: window
alt: The plan of a home with five rooms. A light trail shows where the robot was, and it now cleans the living room
```

```rust
use rusty_gui::{CleanRoom, Point, Rect, RobotVacuum, VacuumChange, VacuumStage};

let mut robot = RobotVacuum::new("Robot", [
    CleanRoom::new("Kitchen", Rect::new(0., 0., 4., 3.)),
    CleanRoom::new("Hall", Rect::new(0., 3., 4., 2.)),
])
.with_doors([Point::new(2., 3.)])
.with_dock(Point::new(0.3, 4.7))
.with_battery(100.);

match robot.take_change() {
    // No room means all of them.
    Some(VacuumChange::Clean(rooms)) => println!("clean {rooms:?}"),
    Some(VacuumChange::Pause) => println!("wait"),
    Some(VacuumChange::GoOn) => println!("go on"),
    Some(VacuumChange::GoHome) => println!("back to the dock"),
    None => {}
}

// While it works, for each place it reports:
robot.set_stage(VacuumStage::Cleaning);
robot.go_to(Point::new(0.5, 0.5));
robot.go_to(Point::new(3.5, 0.5));
robot.set_done(2.4, 3);
```

Rooms, doors and places are in meters, from any corner you like. The robot glides from one
report to the next. Call `clear_way` before another round.

In Large, press the rooms it should clean while it stands at its dock, then the button.
Tab goes through the rooms, and Space or Enter chooses one. On a phone a small room can be
pressed a little beyond its walls.

## DoorLock

See from close up whether the bolt is in the frame. One press locks the door. To unlock
it a person holds the button for a moment, so that nothing in a pocket opens the door.

```shot
name: widget-locked
frame: window
alt: The green lock of a front door with its bolt in the frame, small, medium and large with the last two events and the button to hold
```

```rust
use rusty_gui::{DoorLock, LockChange, LockEntry, LockState};

let mut door = DoorLock::new("Front door", LockState::Locked)
    .with_since(22 * 60 + 42)
    .with_log([
        LockEntry::new(22 * 60 + 42, "Ada locked"),
        LockEntry::new(18 * 60 + 24, "Noor unlocked"),
    ]);

match door.take_change() {
    Some(LockChange::Lock) => println!("lock it"),
    Some(LockChange::Unlock) => println!("unlock it"),
    None => {}
}
// Later, when the lock has answered:
door.set_lock(LockState::Unlocked);
```

After an order the ring turns until your app calls `set_lock` with what the lock says.
If it does not answer, call `set_lock` with the old state or `set_state` with why. The
card never shows a door as locked because somebody asked for it.

`with_open` tells that the door stands open. It cannot be locked then. `with_hold` sets
how long the hold takes, 900 milliseconds without it. Enter and Space work the same way:
hold to unlock, press to lock. A screen reader presses twice.

Small and Medium have a round button that says how to unlock when it is let go too early.
Large adds the last two events and a button that fills up while it is held.

## NowPlaying

See what plays from across the room. The record comes out of its cover and turns, and
slides back in while it waits. The card takes its colors from the cover.

```shot
name: widget-music
frame: window
alt: A song with a sunset over the sea on its cover and the record half out of it, small, medium and large with the waveform, and a small one that waits
```

```rust
use rusty_gui::{NowPlaying, PlayChange, PlayingTrack};
use std::time::Duration;

let song = PlayingTrack::new("Low Tide", "Paper Harbour")
    .with_album("Slow Weather")
    .with_length(Duration::from_secs(235));
let mut card = NowPlaying::new(song)
    .with_playing(true)
    .with_position(Duration::from_secs(84))
    .with_liked(true);

match card.take_change() {
    Some(PlayChange::Playing(on)) => println!("play: {on}"),
    Some(PlayChange::Seek(to)) => println!("go to {to:?}"),
    Some(PlayChange::Next) => card.set_track(PlayingTrack::new("Two Sails", "Paper Harbour")),
    Some(PlayChange::Previous) => card.set_position(Duration::ZERO),
    Some(PlayChange::Liked(liked)) => println!("favorite: {liked}"),
    None => {}
}
```

The card plays nothing itself, so it also fits a speaker in another room. With a
[`Player`](files-and-media.md) of your own, pass its status to `follow`. Otherwise call
`set_playing` and `set_position` when your source reports. In between, the card counts
the seconds.

`PlayingTrack::with_cover` takes a picture. Without one the card draws a cover, always the same
for one album. `with_peaks` takes the loudness from `media::peaks` and turns the line in
Large into a waveform. Leave out `with_length` for a broadcast.

Small has the button to play and wait, with a ring that shows how far it is. Medium adds
the buttons to skip. Large adds the line to go anywhere, and the favorite when you call
`with_liked`. With the keyboard, Left and Right on the line move by five seconds, Home
and End go to the ends.

## DeviceBatteries

See all your devices side by side, each as full as its battery. The light is on the one
that needs charging first.

```shot
name: widget-batteries
frame: window
alt: A laptop, a tablet, a phone, a watch and earphones side by side, each filled up to its level, with red light on the watch that has 12 percent left
```

```rust
use rusty_gui::{DeviceBatteries, DeviceBattery, DeviceShape};

let mut card = DeviceBatteries::new([
    DeviceBattery::new(DeviceShape::Laptop, "Laptop", 64.)
        .with_charging(true)
        .with_note("Full at 7:10 PM"),
    DeviceBattery::new(DeviceShape::Phone, "Phone", 38.),
    DeviceBattery::new(DeviceShape::Watch, "Watch", 12.).with_note("About 1 hour"),
    DeviceBattery::new(DeviceShape::Earbuds, "Earbuds", 77.).with_away("2 h ago"),
]);
assert_eq!(card.lowest(), Some(2));

if let Some(device) = card.take_chosen() {
    println!("show more about device {device}");
}
```

Pass `None` as the level of a device that has not said how full it is. `with_away` is for
one that is not in reach: it turns pale and keeps its last level. Call `set_devices` when
something changes, and the levels glide. `with_low` sets from where a battery counts as
low, 20 without it.

Small shows the device that needs charging first. Medium has all of them with their
levels, and Large adds your notes. Both have room for five. Of more they show the four
that need charging first, and say how many there are besides. A screen reader hears all.

Press a device to put the light on it. With the keyboard, Tab reaches the row, and the
arrow keys go from one device to the next.
