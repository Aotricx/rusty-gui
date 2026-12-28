# Science and machines

Turn a crank, focus a microscope or lower a submarine. Each small card has one reading and one gesture. A medium card adds context. A large card opens a second view of what is happening, such as the power curve under the wind farm.

```demo
route: glance-science
title: Science and machines
size: l
caption: Turn the planets to move through the year. Drag the flywheel to see when the valves open and close.
```

Run `cargo run --example glance_science` for a single scrolling page or add `-- --widget engine` for the three sizes of one instrument. To save a phone view, add `-- --compact --width 320 --snapshot lab.png`. Add `--light` for the light theme.

## At the bench

| Example | Start with | Try this |
| --- | --- | --- |
| orrery | `Orrery::new(72)` | Wind clockwise around the Sun. A turn advances 365 days. Compare the four longitudes as Mercury laps Earth. |
| engine | `FourStroke::new(435)` | Turn the flywheel at the foot of the cylinder. Watch which port opens at intake and exhaust. Two turns complete the four strokes. |
| wind | `WindTurbine::new(9)` | Turn the nearest rotor to vary wind speed. Follow the operating point up the power curve and past the high wind stop. |
| quake | `Seismograph::new([0., 2., -1., 0.])` | Pull the stylus across the paper. Compare the nearby samples with the peak of the whole trace. |
| focus | `Microscope::new(50)` | Turn the rim of the eyepiece to bring different layers of the slide into focus. Look for spores at 25 µm, cells at 50 and fibres at 75. |
| dive | `DiveTank::new(163)` | Take hold of the yellow submarine and lower it. Compare absolute pressure with the contribution of the water alone. |
| gears | `Clockwork::new(72)` | Turn the large brass gear. Follow the white marks. The 12-tooth wheels run backwards at twice the speed. The medium card extends the train with a second pair of wheels. |
| crane | `BridgeCrane::new(7)` | Drag the hanging load across the hall. Each bay is two metres from the next one. |
| atom | `ElectronShells::new(8)` | Swipe across the nucleus to move through the first three periods. Watch the first shell fill with two electrons and the next with eight. |
| prism | `GlassPrism::new(54)` | Aim the white beam by moving its bright source. Compare how far the glass bends red and violet light. |

## Connecting the controls

Use Tab to reach a picture. Right or Up increases the setting, Left or Down decreases it, Page Up and Page Down move ten steps, and Home and End go to the endpoints. Escape cancels a drag. Screen readers get a named adjustable value with its units and context. They can increment, decrement or set the value directly.

```rust
use rusty_gui::{GlanceSize, WindTurbine};

let mut farm = WindTurbine::new(8).with_size(GlanceSize::Large);
farm.set_value(12);
assert_eq!(farm.kilowatts(), 2000);
assert_eq!(farm.take_change(), None);
```

Read `value()` for the current whole-number setting during a drag. Use `take_change()` after input to collect the latest completed edit once. A cancelled gesture restores the starting position. `set_value()` sets the model silently. The seismograph uses a zero-based index in code and counts from one on screen. Samples are equally spaced displacements in micrometres. A non-finite sample means a gap. An empty trace has no control.

The rectangle selects the layout unless you call `with_size` or `set_size`. Use `set_size(None)` to return to automatic sizing. Use `set_state` for stale, missing or offline data. Only live readings can be changed. Movement follows the hand immediately and stops on release, including with reduced motion.

## Reading the models

These are teaching illustrations. Use measured data for real equipment. The orrery starts at an invented alignment and uses circular orbits with shortened distances. The engine shows ideal valve timing. The turbine follows a cubic curve between 3 and 12 m/s, holds 2 MW and cuts out at 25 m/s. The tank adds roughly one bar for every ten metres to one bar at the surface. The microscope uses an illustrated slide. The atom counts protons and electrons, omitting neutrons. The prism uses Snell’s law at both faces with refractive indices of 1.51 and 1.53. Its fan of colours is widened so the rays remain distinct on a phone.
