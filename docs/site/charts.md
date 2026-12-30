# Charts that answer a question

Did both library branches meet their loan goals? Choose **Week**, **Month** or **Year**. Each range loads a new set of goals, a trend for each branch and a comparison with the previous period.

```demo
route: charts
title: Library loans
size: l
caption: Switch off Harbor to see Grove alone. The first yearly report times out. Choose Try again to finish loading it.
```

**Copy table** puts the visible goal rows on the clipboard as CSV, including each actual count, goal and shortfall. The switches keep their settings across range changes and retries. Switch both off to clear the comparisons and disable copying.

Use Tab to reach the range and arrow keys to change it. In the goals table, move between branches with Up and Down and toggle one with Space. Press Enter on a button to use it.

Run the same report with `cargo run --example loan_report`. The figures and delay are simulated locally.

| You want to know | Use |
| --- | --- |
| Who is furthest from their goal? | [Goals](#goals) |
| Which stage loses the most people? | [Funnel](#funnel) |
| Which values rose or fell, and by how much? | [Period comparison](#period-comparison) |
| Did several series peak at the same time? | [Shared cursor](#shared-cursor) |
| Where does each group send its share? | [Flows](#flows) |
| Which groups have the widest spread around the median? | [Box plot](#box-plot) |
| How did gains and losses change the balance? | [Waterfall](#waterfall) |

Each `SeriesChart` exposes a table with named cells for screen readers. Give a large chart a finite height to page through the data without a second scroll area. Only visible rows are laid out and painted. Page Up, Page Down or the header arrows turn pages. Home and End jump to the ends. Read `active()` for the current selection and `take_pressed()` for activation. Both return the original zero-based index.

Values use regional separators and round to two decimal places. Override with `with_separators(group, decimal)`, append `with_unit("kg")`, or supply the whole value using `with_format`.

The title is a heading. In a small card choose another size with `with_title_size(theme.type_scale.copy_lg)`, or leave it out with `without_title()` when your own title stands above the chart. A screen reader still hears it as the name of the table.

## Goals

See what each group still needs and which groups have already reached their goal.

```shot
name: widget-goals
frame: window
alt: Funds raised with the largest gaps first, checks beside reached goals and one group without a goal
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::goals("Funds raised", [
    ("Harbor", 63000., Some(90000.)),
    ("West", 78000., None),
]).with_format(|v| format!("€{:.1}k", v / 1000.)).most_behind_first();
```

Tap a group or use the arrows and Enter to open its details in your app. A missing goal leaves the bar intact. Negative or nonfinite values count as missing.

## Funnel

Which stage loses the most people?

```shot
name: widget-funnel
frame: window
alt: Workshop signups with conversion rates and losses beside each stage
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::funnel("Visits", [("Viewed", 200), ("Applied", 75)]);
```

Tap a row or use the arrow keys and Enter to select it. The pale band shows the previous count. The table includes stepwise and overall conversion. A zero base gives no percentage.

## Period comparison

Which values rose or fell, and by how much?

```shot
name: widget-periods
frame: window
alt: Spring and summer trail visits connected by lines with signed changes
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::periods("Visits", ["May", "June"], [("Mill", 475., 870.)]);
```

Tap a row or use the arrow keys and Enter to select it. Open circles mark the earlier period and solid dots the later one. Changes are signed differences in the original units. A nonfinite reading makes the pair unavailable.

## Shared cursor

Did several series peak at the same time?

```shot
name: widget-trends
frame: window
alt: Hourly arrivals in four sparklines with one shared cursor
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::trends("Visits", [("Mill", vec![6., 15., 9.])]).with_legend().with_positions(["Morning", "Noon", "Evening"]);
```

Tap a row or use the arrow keys and Enter to select it. Move across any line or use Left and Right to inspect the same sample in every row. Screen readers can increment or decrement a row. Samples start together at equal intervals. Missing tails have no value. Long lines use progressively smaller sets of extrema for drawing.

## Flows

Where does each group send its share?

```shot
name: widget-flows
frame: window
alt: Passengers moving from River and Hill to three destinations in ribbons sized by volume
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::flows("Trips", [("Hill", "Port", 145.)]);
```

Tap a row or use the arrow keys and Enter to select it. Each ribbon joins a source to a destination. The scale covers the routes on the current page. Only finite nonnegative amounts contribute. From twelve routes the largest five appear first, or fewer when space is tight. Choose **Show all** or press Page Down to expand. Source dots match the ribbons.

## Box plot

Which groups have the widest spread around the median?

```shot
name: widget-box-plot
frame: window
alt: Wait times with the middle half boxed between minimum and maximum whiskers
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::box_plot("Minutes", [("Lunch", vec![6., 10., 17., 22., 28.])]);
```

Tap a row or use the arrow keys and Enter to select it. The numbers show the range followed by the median. Quartiles interpolate between adjacent sorted samples. Nonfinite values are omitted and groups without readings remain visible.

## Waterfall

How did gains and losses change the balance?

```shot
name: widget-waterfall
frame: window
alt: Stock changes with directional bars and balances after each step
```

```rust
use rusty_gui::SeriesChart;

let chart = SeriesChart::waterfall("Stock", 350., [("Delivery", 280.), ("Orders", -145.)]);
```

Tap a row or use the arrow keys and Enter to select it. Supply an opening value and signed changes in order. Each arrow runs from the previous balance to the next. A missing change makes subsequent balances unknown.

## Inspect a value

Hover or press a row to see all its measurements, including values abbreviated by a custom formatter. The arrow keys show the same details. Escape dismisses the hint. Supply the window layer stack with `with_layers` when using other overlays. Detail values use the underlying units, with the regional separators and any suffix supplied by `with_unit`.

## Switch series on and off

Add `with_legend()` to put a checkbox beside each row. Tap the checkbox or move to a row and press Space. The name stays in place so it is easy to bring back. Read `series_visible(index)` and restore a choice with `set_series_visible(index, visible)`. Both use the original input index, even after sorting. Switching changes visibility only. Calculated balances and shares still include the full input.

## Copy the current page

Call `shown_csv()` after layout in the copy action. The result follows display order and leaves out hidden series. Trends include the current position. Empty pages give an empty string. Values use a decimal point without grouping or a unit. Fields with commas, quotes or line breaks are quoted. Names beginning with spreadsheet formula indicators get a leading apostrophe.

```rust
use rusty_gui::{SeriesChart, ClipboardError, clipboard::Clipboard};

fn copy_page(chart: &SeriesChart, clipboard: &mut dyn Clipboard) -> Result<(), ClipboardError> {
    let text = chart.shown_csv();
    if text.is_empty() {
        return Ok(());
    }
    clipboard.write_text(&text)
}
```

## Empty, loading and failed charts

An empty input shows **No data**. Use `SeriesState::Empty` to explain how to find results, `Loading` while waiting, or `Failed` with a recovery step. Each keeps the chart title visible. Screen readers announce the status or alert. None of these states requests animation frames.

```rust
use rusty_gui::{SeriesChart, SeriesState};

let mut chart = SeriesChart::goals("Funds raised", [("North", 26., Some(48.))])
    .with_state(SeriesState::Loading);
chart.set_state(SeriesState::Failed("Reconnect and try again.".into()));
chart.set_state(SeriesState::Empty("Try a wider date range.".into()));
chart.set_state(SeriesState::Ready);
```

Leaving `Ready` clears the selection and any pending press. The rows, switches and tooltip disappear, and `shown_csv()` returns an empty string. Set `Ready` and lay out again to show the original rows with the same page and legend settings. Build a new chart for new measurements. The app handles requests and retries.

To preview these states, run the `goals` example with `--loading`, `--empty` or `--failed`. Add `--phone` for a compact window.

## A live trend

For a small plot beside a number, keep a `shared(Sparkline::new(samples))`.
Call `plot.borrow_mut().set_values(samples)` when new readings arrive.
Each sample is `Some(value)` or a gap (`None`). The arrow keys keep their
place by index, so a rolling series shows the new reading at that position.
Read it with `scrub_value()`. In a `WindowRoot` tick, call `screen.repaint()`
after updating the plot.
