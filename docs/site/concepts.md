# Core concepts

A `rusty-gui` application is a tree of widgets that a host lays out, paints and feeds with events. There is no hidden global state. Everything a widget needs arrives as an argument.

## Widgets

Every control, container and application root implements `Widget`:

```rust
pub trait Widget {
    fn id(&self) -> WidgetId;
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size;
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode;
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>);
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse;
    // Two more methods have defaults: the IME caret rectangle and accessibility actions.
}
```

A parent owns its children as fields. In `layout` it measures them, gives each a `Rect` and collects their nodes. In `paint` it draws itself and then its children, back to front. In `handle_event` it forwards the event and merges the responses. Built-in containers such as `Row`, `Column`, `Grid`, `Stack`, `Scrollable` and `PaneGrid` do this for you.

Widgets keep their own interaction state. After an event you ask them what happened:

```rust
if self.save.was_clicked() {
    self.status = format!("Saved {}", self.name.value());
}
if self.tabs.take_changed() {
    self.scroll = 0.0;
}
```

## The context

`UiContext` carries what is true for the whole frame:

| Field | Meaning |
| --- | --- |
| `theme` | The active `Theme`: palette, corner radii, spacing, type scale, control heights and motion. |
| `focused` | The widget that holds keyboard focus, if any. |
| `scale_factor` | Physical pixels per logical pixel, such as `2.0` on a high-density screen. |
| `compact` | `true` for touch and narrow layouts, where targets are at least 44 px. |
| `focus_visible` | `true` when focus arrived from the keyboard. |

A widget draws a focus ring only when `UiContext::is_focus_visible` returns `true` for its identifier. A mouse click never leaves an outline behind, while Tab always shows where you are. Text fields are the exception: they highlight their own border whenever they are focused.

To give part of the tree another theme, build a new context for it. The remaining fields are copied:

```rust
let ctx = UiContext { theme: &self.theme, ..*host };
self.body.paint(canvas, &ctx);
```

## Events and responses

Hosts translate native input into `Event` values: pointer, key, text, scroll, IME composition, drop, focus and tick. A widget answers with an `EventResponse`:

| Field | Meaning |
| --- | --- |
| `handled` | The widget consumed the event. |
| `needs_repaint` | Something visible changed. |
| `request_focus`, `release_focus` | Take or give up keyboard focus. |
| `request_tick` | Keep sending `Event::Tick` frames, for a running transition. |
| `cursor` | The pointer shape to show. |

Frames are driven by demand. An idle window paints nothing and wakes for nothing. A widget asks for ticks while a transition runs and stops asking when it settles.

## Layout nodes and probes

`layout` returns a `LayoutNode`: an identifier, a label, a `WidgetRole`, a rectangle and children. A node can also declare its padding, the foreground and background colors of its text, and whether it may overlap its siblings.

That description is what makes the interface testable. `probe::audit_tree`, also available as `HeadlessHost::audit`, walks the tree and reports a `ProbeFinding` for each problem it finds:

- a node outside its parent or the window
- content that overflows its padded box
- siblings that overlap without declaring it
- a control smaller than 24 px, or 44 px in compact mode
- text below 4.5:1 or a control below 3:1 against its background
- a control with no accessible name, or one named after its own type

The project requires zero findings in dark and light, desktop and compact, before a widget is merged.

## Themes and tokens

Widgets never name a color, a radius or a gap. They read tokens:

```rust
let t = ctx.theme;
canvas.fill_rounded_rect(card, CornerRadii::all(t.radii.lg), t.palette.surface);
canvas.stroke_rounded_rect(card, CornerRadii::all(t.radii.lg), 1.0, t.palette.border);
let inner = card.inset(Insets::all(t.spacing.s4));
```

A theme is generated from one accent color, an appearance, a corner style and a density:

```rust
let theme = Theme::generate(
    "Ember",
    "#ea580c",
    ThemeMode::Dark,
    CornerStyle::Soft,
    Density::Comfortable,
);
assert!(theme.check_contrast().is_empty());
```

Nested corners stay concentric when the inner radius is derived from the outer one. A 12 px corner with an 8 px inset gives a 4 px inner corner:

```rust
let inner = CornerRadii::all(theme.radii.lg).inner(theme.spacing.s2);
```

[Themes and tokens](/themes/) shows every value, and the [design system](../UI-DESIGN.md) explains when to use each one.

## Hosts

The same widget runs under different hosts.

| Host | Use |
| --- | --- |
| `run_window` | A native window on macOS, Linux or Windows, configured by a `WindowConfig`. |
| `HeadlessHost` | Tests and snapshots. It dispatches events, audits the layout and renders to pixels or a PNG file. |
| `rusty_gui::export_portable!` | Exports the application for WebAssembly, iOS and Android. See [one application on every platform](../PORTABLE.md). |
| `rusty_gui::platform::site` | Writes a semantic HTML page with a matching style sheet. See [HTML sites](../SITES.md). |

## Overlays

Menus, popovers, tooltips, sheets and dialogs register with a `LayerStack`. Escape and a press outside dismiss only the top layer, so a menu inside a dialog closes before the dialog does. Modal layers dim the content behind them with the theme's scrim and keep focus inside.

## Async work

In the message-driven style, `Application::update` returns a `Task` for work that finishes later, and `subscription` describes streams of events such as timers. Tests replace the clock with a fake one and step it by hand, so timing is deterministic. The [builder's guide](../AI-GUIDE.md#deterministic-async-tests-testscheduler) shows the pattern.
