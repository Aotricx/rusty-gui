# Inspecting measurements

Use a `SeriesChart` when each item needs its own label, values and graphic. Include units in the title. The chart measures for all rows. Give a large dataset a finite viewport to page through it without an inner scroll area. Only the visible rows enter layout, painting and the accessibility table. A missing measurement keeps its place and reads “No data”.

Arrow keys move the selection. Home and End jump to either end. Page Up, Page Down and the two header controls turn pages. A screen reader can step through rows or inspect the named cells of the page. Read `active()` for the current index or `take_pressed()` after a click, tap, Enter or Space. Indices start at zero.

## [Funds raised](../examples/goals.rs)

`SeriesChart::goals` compares actuals with optional goals. A check means reached. Use `most_behind_first()` to order by shortfall. Selection indices still refer to the input.

Pass (name, actual, optional goal) rows. Negative or nonfinite measurements are missing. Values use regional separators and round to two decimal places. Override with `with_separators(group, decimal)`, append `with_unit("kg")`, or supply the whole value using `with_format`.
