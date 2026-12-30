# Core concepts

A `rusty-gui` application is a tree of widgets that a host lays out, paints and feeds with events. There is no hidden global state. Everything a widget needs arrives as an argument.

## Widgets

Every control, container and application root implements `Widget`:

```rust
use rusty_gui::prelude::{Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, Size};
use rusty_gui::prelude::{UiContext, WidgetId};

pub trait Widget {
    fn id(&self) -> WidgetId;
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size;
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode;
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>);
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse;
    // More methods have defaults, such as the IME caret rectangle and accessibility actions.
}
```

Most applications write no widget of their own. Containers such as `Row`, `Column`, `Grid`, `Stack`, `Scrollable` and `PaneGrid` place what you give them, hand events on and move the focus. `WindowRoot` is the root around them.

Widgets keep their own interaction state. After an event you ask them what happened. A container takes its children in, so keep a hold on those you want to ask with `shared`:

```rust
use rusty_gui::prelude::*;

fn page() -> WindowRoot<Column> {
    let name = shared(TextBox::new());
    let save = shared(Button::new("Save"));
    let status = shared(Text::new("Not saved yet"));
    let page = Column::new()
        .push(FormRow::new("Name", name.clone()))
        .push(save.clone())
        .push(status.clone());
    WindowRoot::new(page).on_event(move |screen, _event| {
        if save.borrow_mut().was_clicked() {
            screen.show("save", Dialog::new("Save under this name?"));
        }
        if screen.take_answer("save") == Some(DialogResult::Confirmed) {
            let words = format!("Saved {}", name.borrow().value());
            status.borrow_mut().set_text(words);
        }
    })
}
```

`borrow` reads a control and `borrow_mut` changes it. Let go of one before you borrow the same control again, which the lines above do by themselves. `was_clicked`, `take_changed` and other methods that begin with `was` or `take` answer once.

## A widget of your own

Write one when you want to draw something that no built-in widget draws. A widget that holds others measures them in `layout`, gives each a `Rect` and collects their nodes. In `paint` it draws itself and then its children, back to front. In `handle_event` it forwards the event and merges the responses, and it remembers which child asked for the focus, so that the keyboard reaches it. The containers do all of this already, so prefer to put your widget into one of them.

This one draws bars with a name under each, as small as such a widget can be. For your application take the ready [`BarChart`](figures.md#barchart):

```rust
use rusty_gui::{font, prelude::*};

struct Chart {
    id: WidgetId,
    bounds: Rect,
    bars: Vec<(String, f32)>,
}

impl Widget for Chart {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, room: Constraints, ctx: &UiContext<'_>) -> Size {
        room.constrain(Size::new(room.max_width, ctx.theme.spacing.s8 * 6.0))
    }
    fn layout(&mut self, bounds: Rect, _ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let words: Vec<_> = self.bars.iter().map(|(name, n)| format!("{name} {n}")).collect();
        // What a screen reader says. It cannot see the bars.
        let semantics = Semantics::new(AccessRole::Image).named(words.join(", "));
        LayoutNode::new(self.id, "Chart", WidgetRole::Surface, bounds).with_semantics(semantics)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (theme, area) = (ctx.theme, self.bounds);
        let size = theme.type_scale.label;
        let most = self.bars.iter().map(|bar| bar.1).fold(1.0, f32::max);
        let step = area.width / self.bars.len().max(1) as f32;
        let floor = area.bottom() - font::line_height(size) - theme.spacing.s1;
        for (i, (name, n)) in self.bars.iter().enumerate() {
            let left = area.x + i as f32 * step;
            let height = (floor - area.y) * n / most;
            let bar = Rect::new(left, floor - height, step - theme.spacing.s2, height);
            canvas.fill_rounded_rect(bar, CornerRadii::all(theme.radii.xs), theme.palette.accent);
            let place = Point::new(left, floor + theme.spacing.s1);
            canvas.draw_text(name, place, size, FontWeight::Regular, theme.palette.muted);
        }
    }
    fn handle_event(&mut self, _event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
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

To give part of the tree another theme, wrap it: `Themer::new(child, theme)`. `WindowRoot::set_theme` changes the whole window, such as from light to dark.

## Events and responses

Hosts translate native input into `Event` values: pointer, key, text, scroll, IME composition, drop, focus and tick. A widget answers with an `EventResponse`:

| Field | Meaning |
| --- | --- |
| `handled` | The widget consumed the event. |
| `needs_repaint` | Something visible changed. |
| `request_focus`, `release_focus` | Take or give up keyboard focus. |
| `request_tick` | Keep sending `Event::Tick` frames, for a running transition. |
| `cursor` | The pointer shape to show. |

The focus of a window is one identifier. A root that holds several controls itself remembers which of them has the keyboard and passes it down in `focused`. `WindowRoot` and the containers do that.

Frames are driven by demand. An idle window paints nothing and wakes for nothing. A widget asks for ticks while a transition runs and stops asking when it settles.

## Layout nodes and probes

`layout` returns a `LayoutNode`: an identifier, a label, a `WidgetRole`, a rectangle and children. A node can also declare its padding, the foreground and background colors of its text, and whether it may overlap its siblings.

When a list lays out only the rows in view, give each row its place in the full list. For example, `Semantics::new(AccessRole::ListBoxOption).with_place(3, 100)` tells screen readers that this is the third of 100 options even when only five are visible.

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
use rusty_gui::prelude::*;

/// Draws a card and returns the room inside it.
fn draw_card(canvas: &mut Canvas<'_>, card: Rect, ctx: &UiContext<'_>) -> Rect {
    let t = ctx.theme;
    canvas.fill_rounded_rect(card, CornerRadii::all(t.radii.lg), t.palette.surface);
    canvas.stroke_rounded_rect(card, CornerRadii::all(t.radii.lg), 1.0, t.palette.border);
    card.inset(Insets::all(t.spacing.s4))
}
```

A theme is generated from one accent color, an appearance, a corner style and a density:

```rust
use rusty_gui::prelude::*;

let theme = Theme::generate(
    "Ember",
    "#ea580c",
    ThemeMode::Dark,
    CornerStyle::Soft,
    Density::Comfortable,
);
assert!(theme.check_contrast().is_empty());

// Nested corners stay concentric when the inner radius is derived from the outer one.
// A 12 px corner with an 8 px inset gives a 4 px inner corner.
let _inner = CornerRadii::all(theme.radii.lg).inner(theme.spacing.s2);
```

[Themes and tokens](/themes/) shows every value, and the [design system](../UI-DESIGN.md) explains when to use each one.

## Hosts

The same widget runs under different hosts. They keep 24 px free around the root, less in a narrow window. `WindowRoot` paints the background there too and sets that margin itself: `with_margin(0.0)` lets a list or a scroll area reach the edge.

| Host | Use |
| --- | --- |
| `run_window` | A native window on macOS, Linux or Windows, configured by a `WindowConfig`. |
| `HeadlessHost` | Tests and snapshots. It dispatches events, audits the layout and renders to pixels or a PNG file. |
| `rusty_gui::export_portable!` | Exports the application for WebAssembly, iOS and Android. See [one application on every platform](../PORTABLE.md). |
| `rusty_gui::platform::site` | Writes a semantic HTML page with a matching style sheet. See [HTML sites](../SITES.md). |

## Overlays

Menus, popovers, tooltips, sheets and dialogs register with a `LayerStack`. Escape and a press outside dismiss only the top layer, so a menu inside a dialog closes before the dialog does. Modal layers dim the content behind them with the theme's scrim and keep focus inside.

## Async work

On desktop, work that takes time runs on a thread of its own, so the window never waits. It sends its result through a `WindowHandle`, and the result arrives as an event:

```rust,no_run
use rusty_gui::{platform::WindowHandle, prelude::*};

fn main() -> Result<(), String> {
    let status = shared(Text::new("Reading..."));
    let line = status.clone();
    let screen = WindowRoot::new(status).on_event(move |_, event| {
        if let Event::User(news) = event {
            line.borrow_mut().set_text(news.data.clone());
        }
    });

    let handle = WindowHandle::new();
    let worker = handle.clone();
    std::thread::spawn(move || {
        let words = std::fs::read_to_string("notes.txt").unwrap_or_else(|e| e.to_string());
        worker.post_user_event(1, words);
    });
    let config = WindowConfig::desktop("Notes", 600, 320, Theme::default_dark());
    run_window(config.with_handle(handle), screen)
}
```

When there is more of this than one line can take, let messages carry it. `ReactiveApp::update` is then the only place that changes the state, returns a `Task` for work that finishes later, and `subscription` describes streams of events such as timers. Tests replace the clock with a fake one and step it by hand, so timing is deterministic. [Messages, tasks and ready controls](../AI-GUIDE.md#recipe-3-messages-tasks-and-ready-controls) shows how a `WindowRoot` drives it. The [builder's guide](../AI-GUIDE.md#deterministic-async-tests-testscheduler) shows the pattern.

In a browser, `std::thread::spawn` is unavailable. The [browser runtime](../PORTABLE-RUNTIME.md) runs `Task::blocking` on the browser thread. Keep that work short. Use asynchronous services or a Web Worker for slow operations.
