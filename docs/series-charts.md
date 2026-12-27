# Inspecting measurements

Use a `SeriesChart` when each item needs its own label, values and graphic. Include units in the title. The chart measures for all rows. Give a large dataset a finite viewport to page through it without an inner scroll area. Only the visible rows enter layout, painting and the accessibility table. A missing measurement keeps its place and reads “No data”.

Arrow keys move the selection. Home and End jump to either end. Page Up, Page Down and the two header controls turn pages. A screen reader can step through rows or inspect the named cells of the page. Read `active()` for the current index or `take_pressed()` after a click, tap, Enter or Space. Indices start at zero.

## [Orders packed](../examples/bullet.rs)

`BarChart::bullet` shows actual and target together on a shared scale. Give it a title and (name, actual, target) rows. Negative or nonfinite pairs are missing. The returned `SeriesChart` pages by touch or keyboard and exposes a table to screen readers.
