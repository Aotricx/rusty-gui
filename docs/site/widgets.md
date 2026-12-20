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

The gallery also assembles widgets into complete screens: a composer, a file manager, a calendar, an email reader, agent runs and a change review. Each opens in the [live gallery](/gallery/).

```sections
```

## Build your own

A custom widget implements the same `Widget` trait as the built-in ones and can paint anything with `Canvas`. Follow the [contributor rules](../../AGENTS.md): write the behavior test and the probe audit first, draw only with tokens, then inspect the rendered snapshot in both appearances. The [builder's guide](../AI-GUIDE.md) has recipes to start from.
