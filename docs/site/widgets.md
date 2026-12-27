# Widgets

Every widget below is part of the crate. Each one is themed by tokens, works from the keyboard and the pointer, exposes a name to assistive technology and passes the layout probes in dark and light, desktop and compact.

The demos on this page are the gallery application, compiled to WebAssembly and running here. Click inside one to use it. The cards link to the API reference.

## Inputs and actions

Buttons, text entry, pickers, toggles and sliders. Text fields have selection, undo, clipboard, IME composition and a caret that blinks only while focused.

```demo
route: controls
title: Controls
size: l
```

```widgets
Inputs & Actions
```

## Navigation, layout and containers

Tabs and menus for moving around, containers for arranging children, and virtualized lists for long content. `VirtualList` lays out only the rows on screen, so a hundred thousand rows scroll smoothly.

```demo
route: browser
title: File browser
size: m
```

```widgets
Navigation, Layout & Containers
```

## Phones and tablets

How people get around on a phone: places at the lower edge, a page over a page, swipes, a pull for something new, and the keys a phone lacks. [Platform support](platforms.md#phones) has the rest of what an app for a phone needs.

```widgets
Phones & Tablets
```

## Content, surfaces and rich media

Text, Markdown, code, tables, cards, status labels, images and vector drawings.

```demo
route: surfaces
title: Surfaces
size: l
```

```widgets
Content, Surfaces & Rich Media
```

## Data and activity

Charts and meters for dashboards, and the pieces of an agent interface: steps, runs, plans and tool calls. Series use the theme's eight categorical colors and never rely on color alone.

```demo
route: data
title: Activity
size: l
```

```widgets
Data Visualization & Agent Activity
```

## Calendars and scheduling

Use `Calendar` to choose a date and `Agenda` for invitations. For a schedule, split each occurrence at local midnight into `DaySegment` values with the same key. The end minute is exclusive and can be 1440. `arrange_day` separates overlapping timed events into columns and leaves all-day events for the date header.

`EventMonth` shows six weeks. Move by day or week with the arrows and by month with Page Up or Page Down. Tab through the selected day's appointments and press Enter to open one. Select an empty space to start a draft. On a phone, tap the date first, then choose an event or New event. Handle `MonthAction::More` by opening the requested day or week. See `examples/schedule.rs`.

`TimeGrid::new(days)` displays one day or a week with pinned dates, all-day bands and a scrollable timeline. Call `set_segments`, then `set_now` with the local time. Use `reveal` to start at a particular minute. On a phone, give the grid its own page. The date opens the full agenda through `GridHit::Agenda`, and the side buttons change day. Try `--week` in the schedule example.

Drag on empty time to select a range. On touch, hold before dragging. Mark editable occurrences with `with_editable(true)` to drag them or resize from the lower edge. Space starts a range, Tab visits visible events, M moves and R resizes. Adjust with arrows, Enter confirms and Escape cancels. Read `take_intent()` before `take_action()` to receive slot clicks as creations. Validate the proposed civil times and permissions in the host before saving. A refresh cancels any drag in progress.

`TimeField::new(formats)` keeps free text separate from committed local minutes. Enter accepts any valid minute. The clock button or Up and Down opens suggestions nearest the draft. Escape closes them first, then restores the previous time. Use `with_step` to change the 15-minute spacing and `with_layers` inside a dialog. Pair the field with a `DatePicker` and let the host resolve daylight saving transitions. Run the schedule example with `--time`.

`BusyRows::new(start..end)` gives each guest a lane within a shared local time window. Pass a complete answer with `BusyRow::with_busy`, including an empty list for confirmed free time. A missing answer stays unknown. Up and Down move between guests, Left and Right between their busy intervals. Hover or tap for times and use `take_person` to open details. Give the widget its measured height in a scrolling editor. A constrained pane uses page buttons. See `--guests` in the schedule example.

## Characters and reactions

Small animated figures that act out what an agent does, and the marks people leave on what it says. The guide to [characters and reactions](characters.md) has an example, the states and the keys of each one.

```demo
route: characters
title: Characters and reactions
size: l
```

```widgets
Characters & Reactions
```

## Working with AI models

Compare answers, see where a model was unsure, follow what agents hand to each other and decide which tools they may use. The guide to [widgets for AI models](ai-widgets.md) goes through all eleven.

```demo
route: workbench
title: Widgets for AI models
size: l
```

```widgets
Working with AI Models
```

## Voice and sound

A living orb that shows what a voice agent is doing, waveforms for a microphone and for a recording, a button to record with, and captions that follow a voice. The guide to [voice and sound](voice.md) shows how to feed them.

```demo
route: voice
title: Voice and sound
size: l
```

```widgets
Voice & Sound
```

## Living figures

Numbers that roll, bars with names, a year of days, a dial with zones and a light round work in progress. The guide to [living figures](figures.md) has an example for each.

```demo
route: figures
title: Living figures
size: l
```

```widgets
Living Figures
```

## Fields for more than text

Tags, codes, stars, spans of numbers and days, and commands in a circle. The guide to [fields for more than text](fields.md) has the keys of each one.

```demo
route: fields
title: Fields for more than text
size: l
```

```widgets
Fields for More Than Text
```

## Messages, tours and boards

What leads a person through work. The guide to [messages, tours and boards](guides.md) has the examples.

```demo
route: guides
title: Messages, tours and boards
size: l
```

```widgets
Messages, Tours & Boards
```

## Files, media and documents

Play a film or a sound, read a PDF, and move files in and out with progress and cancel. All of it works in a browser with the same code. The guide to [files, media and documents](files-and-media.md) has the examples and what each browser does differently.

```demo
route: media
title: Files, media and documents
size: l
```

## Overlays and the desktop

Dialogs, sheets, popovers, tooltips and menus share one layer stack, so Escape and a press outside always dismiss the top layer first. Native file dialogs, menu bars and the system tray are available on the desktop.

```demo
route: overlays
title: Overlays
size: l
```

```widgets
Overlays & Native Desktop
```

## Every gallery section

The gallery also assembles widgets into complete screens: a composer, a file manager, a calendar, an email reader, agent runs, a change review, a crew of characters, a workbench for models, a page with a film and a document, and a studio for voice. Each opens in the [live gallery](/gallery/).

```sections
```

## Build your own

A custom widget implements the same `Widget` trait as the built-in ones and can paint anything with `Canvas`. Follow the [contributor rules](../../AGENTS.md): write the behavior test and the probe audit first, draw only with tokens, then inspect the rendered snapshot in both appearances. The [builder's guide](../AI-GUIDE.md) has recipes to start from.
