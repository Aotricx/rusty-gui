# Illustrated panels

Open **Scenes** in the gallery, or run `cargo run --example scenes -- --widget weather`.
Each example also accepts `--snapshot FILE`, `--compact`, `--width 320` and `--light`.

A panel shows one reading at a time. Tab to either arrow and press Space or Enter,
use the left and right keys, or tap an arrow. The sequence wraps. A single
reading has no arrows. An empty collection explains what is missing.
The panel announces the reading and its position. Long captions shorten on
screen while the accessible name keeps the full text.

Supply local readings from your app. Call `set_pages` when they change and
redraw the window. The panel keeps the same index if possible. Use `select`
to move it yourself, `current` to read the visible item and `take_changed`
for the index chosen by the person. Nothing advances or requests frames on its
own. Give it the height from `measure` and put the whole column on the page's
scroll surface. You can implement `ScenePage` for your own drawings.

## Weather

`WeatherPanel::new([Forecast::new("High Fell", 17, 12, Sky::Rain)])` shows
the place, local hour, temperature in Celsius and sky. The illustrated day runs
from 06:00 to 18:00. Use local observations for accurate sunrise and sunset.
