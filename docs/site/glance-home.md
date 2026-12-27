# Glance cards for the home

| You want to | Use |
| --- | --- |
| Set the temperature of a room | [`Thermostat`](#thermostat) |
| Switch, dim and tint a lamp | [`RoomLight`](#roomlight) |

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
