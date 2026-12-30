# Two complete windows

After [Getting started](getting-started.md), try building a window with a decision to make, then one that changes while you read it. Both programs run from the repository root.

```sh
cargo run --example preferences
cargo run --example greenhouse
```

Append `-- --light --compact` to either command to open a light window at phone width.

## Confirm a change

Open [preferences.rs](../../examples/preferences.rs). Choose another palette, switch Dark mode and press Apply with an empty name. Type a name and press Enter, then cancel. The draft stays in the form. Apply again and confirm to see the new colors.

Three details make this work.

- The form lives in `WindowRoot::scrolling`. It can grow when the window gets narrow. `FormRow` keeps each label visible after the placeholder goes away.
- The button and the field each report an action once. The single `|` consumes both flags even when the first one is true. On a validation error, `screen.focus` sends typing straight to the field.
- The picker's options come from `BUILTIN_PRESETS` in order. Its selected index goes into `ThemeSelection` only after the dialog returns `Confirmed`. `set_theme` updates the existing window. This example keeps changes for this session. To remember them, [save the preset ID](everyday.md#keep-a-list) and look up its index on the next start.

## Watch a live table

Open [greenhouse.rs](../../examples/greenhouse.rs). Press Start. The two plots show the latest 40 readings from a simulated sensor. The table shows 10,000 readings, newest first. Press Pause to inspect them. Try the arrow keys on a plot.

The table does its own scrolling. A plain `WindowRoot::new` and `Sizing::fill()` give it the remaining height. At phone width each row becomes a labeled card. There is just one vertical scroll area.

A tick gives elapsed milliseconds. Accumulate them so that the sample rate stays independent of the display rate. `screen.request_tick()` asks for the next frame. `screen.repaint()` shows changed data. Ask for ticks only while running and repaint only when a reading arrives.

Give each reading a stable ID. `Table::set_rows` keeps the selection by ID. `Sparkline::set_values` keeps the cursor by position in the plot. Only visible table rows get laid out, but the app still builds the row data. For an expensive query, prepare the next result [outside the event handler](concepts.md#async-work).

## Take a picture and test it

These shell commands save two PNGs without opening a window. In PowerShell put each command on one line and omit the backslash.

```sh
cargo run --example preferences -- \
  --snapshot profile.png --compact
cargo run --example greenhouse -- \
  --snapshot readings.png --light
cargo test --test first_windows
```

[The tests](../../tests/first_windows.rs) type a name, cancel and confirm a dialog, and advance a live display by a second without waiting. The same checks run at phone and desktop widths in both appearances.

## Take either window to the web

Start with the [template](../../template/README.md). Copy the example's imports and everything above `fn main` into `src/lib.rs`, replacing the template's task list. Keep its browser module. Rename `page` to `open` and set `pub type App` to its return type. Remove the headless import. Replace the task tests with tests for your window. Then follow [Mount an application](../PORTABLE.md#mount-an-application).
