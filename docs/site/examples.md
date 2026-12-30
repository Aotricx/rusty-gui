# Examples

Every example is a complete program in [`examples/`](../../examples). Run one with `cargo run --release --example <name>`. Nearly all of them also accept `--snapshot <file.png>` and `--light` to write a picture without opening a window.

The recordings below come from the running examples, driven by scripted input.

## Films

```video
name: friends
kind: film
alt: A thirty-one second film: an orb introduces itself and nineteen other new widgets, which work and change theme with the music
caption: The new widgets. Every one is live and drawn by the crate, and the orb, the waveform and the gauge hear the sound of the film. [How the films are made](../../scripts/film/README.md).

name: launch
kind: film
alt: A twenty-second film: animated controls, a dashboard, themes changing and a composable workspace
caption: The launch film.

name: studio
kind: film
alt: A ten-second film of a sound studio interface built with rusty-gui
caption: The sound studio cut.
```

## Start here

[Two complete windows](first-windows.md) walks through a profile form with a confirmation dialog and a live dashboard with 10,000 readings.

```video
name: hello
alt: The hello example: typing a name, pressing Say hello and switching appearance
caption: `hello` is a commented starter with a text field, a button, a badge and an appearance toggle.

name: dashboard
alt: A system monitor dashboard with a sparkline being scrubbed, meters and a ring gauge
caption: `dashboard` is a system monitor: a sparkline you can scrub, meters, ring gauges, an activity rail and instant appearance switching.
```

## Motion, themes and controls

```video
name: animations
alt: Springs, timelines, fades, slides and collapsing panels playing in the motion studio
caption: `animations` shows springs, timelines, fades, slides, collapses and crossfades, all without overshoot.

name: gallery-themes
alt: The gallery's Themes section switching between presets and appearances
caption: `gallery --section themes` switches the eleven presets, both appearances and a custom accent.

name: gallery-controls
alt: The gallery's Controls section: a switch gliding, tabs sliding and text being typed
caption: `gallery --section controls` has switches, tabs, segmented controls, text fields and document tabs.

name: gallery-overlays
alt: The gallery's Overlays section opening a dialog, a side sheet and a menu
caption: `gallery --section overlays` opens a dialog, a sheet, a menu and a permission prompt.
```

## Characters and AI widgets

```video
name: companion
alt: One character listens, thinks, works, asks, is happy, loses the thread, apologizes and falls asleep
caption: `companions` shows six species of characters, a bubble, a crew, reactions and a celebration. [Guide to characters](characters.md).

name: companion-crew
alt: Three characters stand side by side. A folder flies from one to the next and both watch it
caption: A crew hands work to each other in the gallery's Characters section.

name: handoff-graph
alt: A parcel travels between agents in a graph, goes back below and arrives again
caption: `ai_workbench` has eleven widgets for working with models, each with a script that feeds it. [Guide to AI widgets](ai-widgets.md).

name: image-generation
alt: Tiles fill while a picture is drawn, a lighthouse appears coarse and becomes sharp
caption: `ai_workbench --widget image-generation` draws a picture in thirty steps.
```

## A home screen to arrange

`home_screen` is a small app of [glance cards](glance.md) that a person makes their own. Move a card, pull its corner to another size, take it off, bring another one in and undo each step, with a mouse, a finger or the keys. It looks the same at the next start. [How the board works](glance-board.md).

```demo
route: glance-board
title: Home screen
size: l
caption: Press Arrange. Then pull a card, or its corner.
```

## A good day

`good_day` is an app for body, training, home and music, made only from the [cards for daily life](glance-daily.md). What happens in one card reaches the others: a set of squats warms the legs of the body, and a new bedtime is on the first page at once.

```demo
route: day
title: A good day
size: l
caption: Press a small card to open its place.
```

## Messages and tasks

`message_driven` is a small app of ready controls whose state only `update` changes. It looks something up on another thread and shows the answer when it is there. [How it works](../AI-GUIDE.md#recipe-3-messages-tasks-and-ready-controls).

## Voice, figures, fields and boards

Six examples show the widgets of one guide each, and the gallery has them all. `--widget <name>` opens a single one.

- `voice` has an orb with a switch for every state and look, a tune that plays through the player of the system, a recorder and captions. [Guide to voice and sound](voice.md).
- `figures` has a rolling number, bars with names, a dial that follows a slider, a year of days and a card with a light round it. [Guide to living figures](figures.md).
- `fields` has tags, a code, stars, two spans and a circle of commands. [Guide to fields for more than text](fields.md).
- `parts` has a map, a basket, a payment card, a house with lamps and more, and with `--widget booking-app` a small app made from them. [Guide to parts of an app](parts.md).
- `craft` has a film timeline, a mixing desk, a piano roll, a drawing board, a potter's wheel and more, and with `--widget film-studio` an app made from them. [Guide to creative tools](creative.md).
- `guides` has messages, a tour, steps, a board and two pictures to compare. [Guide to messages, tours and boards](guides.md).

## Hebrew and Arabic

`right_to_left` has Hebrew, Arabic, Persian and Urdu next to English in paragraphs, fields, Markdown, a document, a chat, code and a terminal. `--widget <name>` opens a single one. [How your own widgets handle them](../AI-GUIDE.md#hebrew-arabic-and-other-scripts-from-the-right).

## Workspace, documents and terminal

```video
name: composable-workspace
alt: A workspace with resizable panes, a long virtualized list and a popover
caption: `composable_workspace` combines a list of a hundred thousand rows, resizable panes, a combo box and a popover.

name: desktop-features
alt: A menu bar, a context menu and a list being reordered by dragging
caption: `desktop_features` has a menu bar, context menus, a reorderable list and a drop zone.

name: markdown
alt: A Markdown document with task lists and highlighted code blocks
caption: `markdown` renders CommonMark and GitHub-flavored Markdown with task lists, nine highlighted languages and a copy button.

name: terminal
alt: A terminal emulator printing colored output
caption: `terminal` is a VT100 emulator with 256 and true colors, scrollback, selection and a real shell on a POSIX pseudo-terminal. Drag across a wrapped line to copy it as one line. Either half of a wide character selects the whole character.
```

`workplace` is a whole app for a team, made only of the widgets of this library: home, chat, mail, notes, files, documents, a calendar, an assistant, search, settings and extensions. Add `-- --compact` to see it as on a phone. People, network and files are invented and live in memory. [What you can try](../WORKPLACE.md).

`media_player` plays a film or a sound, and `pdf_view` shows a document. Both take a file, and bring a sample without one. The [guide to files, media and documents](files-and-media.md) has them in the browser as well.

## Graphics, text and input

```video
name: image
alt: Images shown with different fit modes beside a QR code
caption: `image` decodes PNG, BMP and PPM, shows the five fit modes and encodes a QR code.

name: canvas
alt: A vector canvas drawing curves, fills and a chart with hit testing
caption: `canvas` is a retained vector canvas with cubic curves, fills, strokes and hit-tested series.

name: rich-text
alt: Rich text with several styles being selected by dragging
caption: `rich_text` lays out mixed styles with drag selection, inline code and links you can reach from the keyboard.

name: native-input
alt: Text being composed with an input method editor
caption: `native_input` shows dead keys, CJK composition, key releases and native cursors.

name: scene
alt: Layered shapes with clips, transforms and shadows
caption: `scene` records layers, nested clips, composed transforms and elevation shadows, and repaints only what changed.

name: reactive
alt: A reading tracker whose progress bar advances when a button is pressed
caption: `reactive` is a message-driven `Application` with async tasks and smooth transitions.
```

## Run them all

```sh
cargo run --release --example gallery
cargo run --release --example animations
cargo run --release --example dashboard
cargo run --release --example companions
cargo run --release --example ai_workbench
cargo run --release --example voice
cargo run --release --example figures
cargo run --release --example fields
cargo run --release --example guides
cargo run --release --example home_screen
cargo run --release --example right_to_left
cargo run --release --example composable_workspace
cargo run --release --example terminal
cargo run --release --example markdown
cargo run --release --example media_player
cargo run --release --example pdf_view
```

The [gallery](/gallery/) runs in the browser as well. To add an example of your own, give it `--snapshot` and `--light`, audit the layout before saving, and add a test. The [contributor rules](../../AGENTS.md) have the details.
