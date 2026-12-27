# Studio

Open the Studio section of the gallery, or run `cargo run --example studio -- --widget meeting`. Add `--snapshot shot.png`, `--compact` and `--light` for a picture on a light phone screen. Substitute the sample names below.

## Group scheduling

In `meeting`, pass names paired with vectors of meetings to `with_people`. It replaces the combined calendar. Use the same local day and time zone throughout. Each bar marks busy times. Screen readers announce intervals without titles. Press a time or use arrows and Enter, then read `take_selection()` to draft an invitation. `update` returns to combined mode.

Group slots start on quarter hours when possible, falling back to the exact start when rounding would lose the gap. Use `with_exact_starts(true)` for the earliest minute of every gap. `with_start_step` changes the alignment in minutes and `with_suggestions_per_gap` changes how many non-overlapping suggestions to show (four by default). Hover or focus a suggestion to see its band across the schedules. The chosen band remains when focus leaves.

## Media cues

In `trim`, supply peaks with `with_histogram` and cue positions in the same units as the range. Tap the strip above the rail to move the closer end to the nearest cue. Tab switches ends, Page Up and Page Down jump forward and back, arrows fine-tune. The step and minimum gap still apply. Read `range()` to preview the edit. The source stays intact.
