# Getting started

You need Rust 1.85 or later. There is nothing else to install: no system packages, no C toolchain and no JavaScript tooling. On Linux, a live window loads X11 when it opens, so compiling and running tests works on a machine without it.

## Run the gallery

```sh
git clone https://github.com/Aotricx/rusty-gui.git
cd rusty-gui
cargo run --release --example gallery
```

The gallery opens in a native window with thirteen sections. Switch presets on the Themes tab, press Tab to move between controls, and resize the window to see the layout adapt. The same program runs [in your browser](/gallery/).

Flags open a section directly and change the setup:

```sh
cargo run --release --example gallery -- --section calendar
cargo run --release --example gallery -- --section composers --light --compact
```

`--light` starts in the light appearance, `--compact` uses the narrow layout with 44 px touch targets, `--circle` uses pill-shaped controls and `--lively` enables the optional lively motion.

## Add it to a project

The crate is used from the repository:

```toml
[dependencies]
rusty-gui = { git = "https://github.com/Aotricx/rusty-gui" }
```

Then import the common names:

```rust
use rusty_gui::prelude::*;
```

## Read the starter application

`examples/hello.rs` is a small, commented application: a card with a text field, two buttons and a status line. Its root widget owns its children as plain fields.

```source
file: examples/hello.rs
from: pub(crate) struct HelloApp {
to: }
```

`main` either renders a snapshot or opens a window. Both paths take the same widget.

```source
file: examples/hello.rs
from: fn main() {
to: }
```

```sh
cargo run --release --example hello
```

```video
name: hello
alt: The hello example: typing a name, pressing Say hello and switching between dark and light
caption: `examples/hello.rs`, recorded from the running example with scripted input.
```

A widget implements five methods:

| Method | What it does |
| --- | --- |
| `id` | Returns a stable `WidgetId`, used for focus and capture. |
| `measure` | Reports the size it would like within the given `Constraints`. |
| `layout` | Stores its rectangle, places its children and returns a `LayoutNode` describing the result. |
| `paint` | Draws to a `Canvas` using the tokens in `ctx.theme`. |
| `handle_event` | Reacts to an `Event` and returns an `EventResponse`. |

[Core concepts](concepts.md) explains each of them.

## Render a snapshot without a display

Every example that opens a window also accepts `--snapshot` and writes a PNG at twice the logical size instead. This works on a server with no screen, because the CPU renderer and the PNG encoder are part of the library.

```sh
cargo run --example hello -- --snapshot .private/evidence/hello-dark.png
cargo run --example hello -- --snapshot .private/evidence/hello-light.png --light
```

```shot
name: hello
alt: The hello example as a snapshot: a card titled Hello, rusty-gui with a name field, a Say hello button and a theme toggle
caption: The snapshot written by the commands above.
```

Before it saves the image, the example runs `HeadlessHost::audit`, which checks the layout for clipped content, overlapping siblings, targets that are too small and text that lacks contrast. A snapshot that saves has passed those checks.

## Test a widget

The same host drives tests. This one audits a button in both appearances and both layouts, clicks it and renders a frame:

```rust
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

#[test]
fn save_button_is_sound_in_every_configuration() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let save = Button::new("Save").with_variant(ButtonVariant::Primary);
            let mut host = HeadlessHost::new(save, theme.clone(), 320, 120, 2.0, compact);
            assert!(host.audit().is_empty());

            let pos = host.layout().bounds.center();
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            host.dispatch(&Event::PointerDown { pos, button, modifiers });
            host.dispatch(&Event::PointerUp { pos, button, modifiers });
            assert!(host.widget.was_clicked());

            let frame = host.render();
            assert_eq!((frame.width, frame.height), (640, 240));
        }
    }
}
```

## Run the checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` includes the rule that keeps the dependency tables empty. The project's [contributor rules](../../AGENTS.md) describe the full workflow: a failing test and probe first, then the widget, then a visual check of the rendered snapshots.

## Where to go next

```cards
Core concepts | /docs/concepts/ | The widget trait, the context every call receives, events and hosts. | Sliders
Builder's guide | /docs/builders-guide/ | Which widget to use for each need, token cheatsheet and recipes. | Sparkles
Design system | /docs/design/ | Color, surfaces, geometry, focus and motion rules. | Palette
Web, iOS and Android | /docs/web/ | Export the same application to browsers and phones. | Laptop
```
