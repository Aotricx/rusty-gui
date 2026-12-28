# Widgets

[All widgets](/all-widgets/) lets you search by task, filter by size and try each widget on its own.

Every widget below is part of the crate. Each one is themed by tokens, works from the keyboard and the pointer, exposes a name to assistive technology and passes the layout probes in dark and light, desktop and compact.

The demos on this page are the gallery application, compiled to WebAssembly and running here. Click inside one to use it. The cards link to the API reference.

## Inputs and actions

Buttons, text entry, pickers, toggles and sliders. Text fields have selection, undo, clipboard, IME composition and a caret that blinks only while focused.

When a text field still shows a word being composed, Tab accepts it in that field before moving on. Escape cancels the composition and restores the previous selection.

A `PromptInput` keeps a draft while a reply arrives. When Stop changes back to Send or an attachment disappears, a press on the old control cannot submit that draft.

Use `SecureInput` for passwords and keys. Each dot stands for one character, including a joined emoji, and Backspace removes that whole character. **Show** reveals only the current value. Loading another with `set_value` hides it again.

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

For many pages in a small window, use `Tabs::new(items).with_sideways_scroll()`. The strip uses one row with room for each label, icon and badge. A faded edge means more tabs follow. Swipe sideways or use a trackpad or mouse wheel to look around without opening a page. Tap to choose. Left, Right, Home and End choose a page and bring it into view. Use `set_selected` to follow a link. A single name wider than the strip is shortened to fit.

Use [`WidgetList`](../../examples/widget_list.rs) for rows made of widgets. The factory receives a key. Keep drafts and other lasting state in the app, since a row far from the viewport is dropped. A row that changes height is measured again on layout. Call `invalidate(&key)` to build it again from the model. Give the list its own viewport on a phone.

Tab and Shift+Tab travel through controls across row boundaries. Use `focus_key(&key)` to reveal a specific row and `focused_key()` to track it. To give the row itself an action, supply an accessible name with `with_row_action` and consume `take_activation()`. A button inside the row handles its own press first.

For a history, add `with_reading_position(ReadingPosition::open(first_unread))`. Pass `None` to follow the latest entry. When the marker comes from another request, start with `ReadingPosition::waiting()` and call `resolve_unread(first_unread)` once it arrives. The opening key can arrive on a later page. The list scrolls there once and puts an Unread divider above it.

Use `set_keys` for the current order, then call `arrived` with the IDs of eligible new deliveries. Older pages and edits need only `set_keys` or `invalidate`. The history remembers reported IDs for its lifetime. When the reader scrolls up, the Jump to latest button shows the new count. Reaching the end clears it and resumes following. The End key goes to a focused editor first.

For a custom view, `RowPositions` stores measured heights by key. Save `anchor(y)` before changing the order or width, then `restore(&anchor)` after measuring. If the row disappeared, the closest surviving neighbor takes its place. Include spacing in each measurement.

Pressing the trigger of an open `MenuButton` or `Popover` again with a screen reader closes it. Press a menu item or a button inside the popover to run its command.

When `FileTree::set_children` refreshes a folder, selection follows the file by path. If it has gone, the folder becomes selected. A refresh during a click cancels the press.

Use `NavigationTree` for destinations such as mailboxes, including aliases and unread counts. Give each occurrence its own key. If you scroll away from the keyboard cursor, a count refresh through `set_nodes` keeps the view in place. Call `select` to reveal a destination explicitly.

Use `NavStrip` for a reorderable row or rail of destinations. You can update badges with `set_items` during a drag. Keep the keys in the same order until the person drops the item. A changed order cancels the drag. At either end of the strip, further wheel movement in that direction passes to the surrounding page.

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

At a caret, `set_link` updates the entire link, even across bold or italic words. Select text first to change only that portion.

Use `LiveNote` for an editable Markdown file. Click a block to edit it,
drag to select rendered words, or switch to `NoteMode::Raw` to see every
byte. In `NoteMode::Reader` checkboxes stay fixed and links still report
their destination. Give the note its own viewport and save `source()`
directly to preserve line endings and unknown markup. Undo and redo restore the insertion point even when neighboring letters are identical.

Use `PictureBlock` for an image that arrives later. Keep its `token()`
with the request. Only a reply to that attempt can change the picture.
Use `ImageState::Retryable` for a temporary failure. The Retry action
carries a fresh ticket. Open and Copy report requests to your app, which
manages addresses, storage and the clipboard. On a note page, attach each
picture at the first byte of its Markdown block and drain
`take_picture_action()`. Editing that image line retires the request.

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

`EventMonth` shows six weeks. Move by day or week with the arrows and by month with Page Up or Page Down. Tab through the selected day's appointments and press Enter to open one. Select an empty space to start a draft. On a phone, tap the date first, then choose an event or New event from the inset list below the dates. Handle `MonthAction::More` by opening the requested day or week. See `examples/schedule.rs`.

`TimeGrid::new(days)` displays one day or a week with pinned dates, all-day bands and a scrollable timeline. Call `set_segments`, then `set_now` with the local time. Use `reveal` to start at a particular minute. On a phone, give the grid its own page. The date opens the full agenda through `GridHit::Agenda`, and the side buttons change day. Try `--week` in the schedule example.

Drag on empty time to select a range. On touch, hold before dragging. Mark editable occurrences with `with_editable(true)` to drag them or resize from the lower edge. Space starts a range, Tab visits visible events, M moves and R resizes. During resize, Down can extend an appointment to midnight at the start of the next day. Adjust with arrows, Enter confirms and Escape cancels. Read `take_intent()` before `take_action()` to receive slot clicks as creations. Validate the proposed civil times and permissions in the host before saving. A refresh cancels any drag in progress.

`TimeField::new(formats)` keeps free text separate from committed local minutes. Enter accepts any valid minute. The clock button or Up and Down opens suggestions nearest the draft. Escape closes them first, then restores the previous time. Use `with_step` to change the 15-minute spacing and `with_layers` inside a dialog. Pair the field with a `DatePicker` and let the host resolve daylight saving transitions. Run the schedule example with `--time`.

`BusyRows::new(start..end)` gives each guest a lane within a shared local time window. Pass a complete answer with `BusyRow::with_busy`, including an empty list for confirmed free time. A missing answer stays unknown. If an interval is invalid, **Partial** and a dashed line mark unknown gaps around the confirmed busy times. Up and Down move between guests, Left and Right between their busy intervals. Hover or tap for times and use `take_person` to open details. Give the widget its measured height in a scrolling editor. A constrained pane uses page buttons. See `--guests` in the schedule example.

```widgets
Calendars & Scheduling
```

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

## Conversations and agent work

A transcript that follows new text, the box to write in, sources, files an agent made, tests and voice. The guide to [agents](agents.md) shows how they work together.

```widgets
Conversations & Agent Work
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

## Places, media and small pleasures

Weather, clocks around the world, daylight, tides, a garden that grows with a habit, an episode player, photos to compare, seats and scores. The guide to [places and scenes](scenes.md) has an example for each.

```demo
route: scenes
title: Places and scenes
size: l
```

```widgets
Places & Scenes
```

## Glance cards

One subject, seen in a second, each in a small, a medium and a large layout. The guide to [glance cards](glance.md) shows how to choose a size and what a card says about an old reading.

The [cards for daily life](glance-daily.md) make a whole app of their own.

```demo
route: glance
title: Glance cards
size: l
```

```widgets
Glance Cards
```

## Charts

Each chart answers one question, with its numbers in reach by pointer, keyboard and screen reader. The guide to [charts and numbers](charts.md) has the examples.

```demo
route: charts
title: Charts and numbers
size: l
```

```widgets
Charts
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

## Parts of an app

A map with pins, a pane pulled up over it, shelves of pictures, free times, a basket, a payment card, the words of a song, a house with lamps and a ticket that is torn off. The guide to [parts of an app](parts.md) has an example for each and a whole booking app made from them.

```demo
route: parts
title: Parts of an app
size: l
```

```widgets
Parts of an App
```

## Creative tools

A timeline for film, a mixing desk, notes on a grid, a photo to crop and grade, paper with layers, steps with lines between them, curves, stickers, and clay on a turning wheel. The guide to [creative tools](creative.md) has an example for each and a film studio made from them.

```demo
route: craft
title: Creative tools
size: l
```

```widgets
Creative Tools
```

## Fields for more than text

Tags, codes, numbers, stars, spans of numbers and days, and commands in a circle. The guide to [fields for more than text](fields.md) has the keys of each one.

```demo
route: fields
title: Fields for more than text
size: l
```

```widgets
Fields for More Than Text
```

## Messages, tours and boards

Use `MessageBubble` for grouped messages with selectable text, reply previews, cards and receipts. Run `cargo run --example messages` for the conversation controls.

Use `ReactionPicker` for the built-in animated marks or `ReactionStrip` for your own symbols, counts and participant names. For a searchable catalog, put `SymbolGrid` in the page's `Scrollable`. Call `set_recent` with symbol IDs in display order and `show_recent` to open that group. Updating the order keeps the keyboard on the same symbol if it is still present.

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

Use `PdfView` to read, search and mark a PDF or retry an interrupted page. In `FilePreview`, fit an image to the window or inspect it pixel for pixel. You can also play a film or a sound and move files in and out with progress and cancel. All of it works in a browser with the same code. The guide to [files, media and documents](files-and-media.md) has the examples and what each browser does differently.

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
