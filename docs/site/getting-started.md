# Getting started

You need Rust 1.85 or later. There is nothing else to install: no system packages, no C toolchain and no JavaScript tooling. On Linux, a live window loads X11 when it opens, so compiling and running tests works on a machine without it.

## Open a window

Make a project and add the library:

```sh
cargo new hello
cd hello
cargo add rusty-gui --git https://github.com/Aotricx/rusty-gui
```

Put this into `src/main.rs`:

```rust,no_run
use rusty_gui::prelude::*;

fn main() -> Result<(), String> {
    // The controls. `shared` keeps a hold on one that the page below takes in.
    let name = shared(TextBox::new().with_placeholder("Ada Lovelace"));
    let greet = shared(Button::new("Say hello"));
    let status = shared(Text::new("Type your name and press Enter."));

    // Where they stand.
    let page = Column::new()
        .push(FormRow::new("Your name", name.clone()))
        .push(greet.clone())
        .push(status.clone());

    // What happens. This runs after every event.
    let screen = WindowRoot::new(page).on_event(move |_, _| {
        if greet.borrow_mut().was_clicked() | name.borrow_mut().was_submitted() {
            let words = format!("Hello, {}!", name.borrow().value());
            status.borrow_mut().set_text(words);
        }
    });

    let config = WindowConfig::desktop("Hello", 600, 320, Theme::default_dark());
    run_window(config, screen)
}
```

And start it:

```sh
cargo run
```

The first build takes about half a minute. A build with `--release` takes a few minutes the first time and draws faster. Use it for what you give to others.

Three things are the same in every application:

- **Controls** keep what the person did until you ask: `was_clicked()`, `value()`, `is_checked()`, `selected_index()`. The [builder's guide](../AI-GUIDE.md) lists all of them by need.
- **Containers** such as `Column`, `Row` and `Grid` take controls in and place them. Wrap a control in `shared(..)` and give the container a clone, and you can still ask and change it.
- **`WindowRoot`** is the root of the window. It paints the background, keeps a margin, moves the keyboard from control to control, turns to larger targets in a window as narrow as a phone, and shows dialogs.

## Start from an application

The folder [`template`](../../template/README.md) is a complete project: a list with a form, a question before something is deleted, a dark switch, settings that are remembered, tests, and a build for browsers. Copy it and change it:

```sh
curl -L https://github.com/Aotricx/rusty-gui/archive/refs/heads/main.tar.gz | tar xz
mv rusty-gui-main/template my-app
cd my-app
cargo run
```

```source
file: template/src/lib.rs
from: pub fn app(
to: }
```

| | |
| --- | --- |
| `cargo run` | Opens the window |
| `cargo test` | Uses the application without a window |
| `cargo run --bin web -- --serve` | Builds it for browsers and shows it on `http://127.0.0.1:8080` |

The guide to [everyday tasks](everyday.md) has the next steps: a page that scrolls, a list that changes and is kept, shortcuts, your own colors and a table with a filter.

`WindowRoot::show("remove", dialog)` opens a dialog above the page, and `take_answer("remove")` returns once what the person chose. `platform::saved` keeps text until the next start, in the folder the system has for that or in the storage of the browser.

## Run the gallery

```sh
git clone https://github.com/Aotricx/rusty-gui.git
cd rusty-gui
cargo run --release --example gallery
```

The gallery opens in a native window and shows every widget, by section. Switch presets on the Themes tab, press Tab to move between controls, and resize the window to see the layout adapt. The same program runs [in your browser](/gallery/).

Flags open a section directly and change the setup:

```sh
cargo run --release --example gallery -- --section calendar
cargo run --release --example gallery -- --section composers --light --compact
```

`--light` starts in the light appearance, `--compact` uses the narrow layout with 44 px touch targets, `--circle` uses pill-shaped controls and `--lively` enables the optional lively motion.

## Read the starter example

`examples/hello.rs` is the program from above with a switch between dark and light:

```source
file: examples/hello.rs
from: pub(crate) fn hello(dark: bool) -> WindowRoot<Column> {
to: }
```

```sh
cargo run --example hello
```

```video
name: hello
alt: The hello example: typing a name, pressing Say hello and switching between dark and light
caption: `examples/hello.rs`, recorded from the running example with scripted input.
```

## Render a snapshot without a display

Every example that opens a window also accepts `--snapshot` and writes a PNG at twice the logical size instead. This works on a server with no screen, because the CPU renderer and the PNG encoder are part of the library.

```sh
cargo run --example hello -- --snapshot .private/evidence/hello-dark.png
cargo run --example hello -- --snapshot .private/evidence/hello-light.png --light
```

```shot
name: hello
alt: The hello example as a snapshot: a name field, a switch for the dark theme and a Say hello button
caption: The snapshot written by the commands above.
```

Before it saves the image, the example runs `HeadlessHost::audit`, which checks the layout for clipped content, overlapping siblings, targets that are too small and text that lacks contrast. A snapshot that saves has passed those checks.

## Test your application

The same host drives tests. It clicks what a screen reader calls by that name, types and presses keys, and audits the layout in every configuration:

```rust
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[test]
fn save_button_is_sound_in_every_configuration() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let save = Button::new("Save").with_variant(ButtonVariant::Primary);
            let mut host = HeadlessHost::new(save, theme.clone(), 320, 120, 2.0, compact);
            assert!(host.audit().is_empty());

            host.click_on("Save").unwrap();
            assert!(host.widget.was_clicked());

            let frame = host.render();
            assert_eq!((frame.width, frame.height), (640, 240));
        }
    }
}
```

`press_keys("enter")` and `type_text("Ada")` do what they say, and `render_to_png("app.png")` shows what the person sees.

## Run the checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` includes the rule that keeps the dependency tables empty. The project's [contributor rules](../../AGENTS.md) describe the full workflow: a failing test and probe first, then the widget, then a visual check of the rendered snapshots.

## Where to go next

```cards
Everyday tasks | /docs/everyday/ | Rows, lists that change, saved data, shortcuts, your colors and a table with a filter. | Check
Core concepts | /docs/concepts/ | The widget trait, the context every call receives, events and hosts. | Sliders
Builder's guide | /docs/builders-guide/ | Which widget to use for each need, token cheatsheet and recipes. | Sparkles
Design system | /docs/design/ | Color, surfaces, geometry, focus and motion rules. | Palette
Web, iOS and Android | /docs/web/ | Export the same application to browsers and phones. | Laptop
```
