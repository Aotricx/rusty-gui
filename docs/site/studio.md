# Making and choosing

Try each control with a keyboard or a finger. Run one sample locally with `cargo run --example studio -- --widget group-schedule`. For a phone picture add `--compact --light --snapshot shot.png`.

```demo
route: studio
title: Making and choosing
size: l
caption: Try the controls in the live gallery. Changes stay in the sample.
```

| You want to | Use |
| --- | --- |
| Filter a table or reveal follow-up fields | [`QueryBuilder`](#querybuilder) |
| Find time for a group | [`Availability`](#availability) |
| Trim a clip at a marked time | [`RangeSlider`](#rangeslider) |
| Record or clear a keyboard shortcut | [`ShortcutRecorder`](#shortcutrecorder) |
| Review and edit permissions by role | [`PermissionMatrix`](#permissionmatrix) |
| Set a repeating event or reminder | [`RepeatEditor`](#repeateditor) |
| Check text contrast on a background | [`ColorPicker`](#colorpicker) |
| Write or read source code | [`CodeEditor`](#codeeditor) |

## Availability

Find openings shared by everyone, without showing private meeting titles.

```shot
name: widget-group-schedule
frame: window
alt: Five schedules with bands marking four common openings
```

```rust
use rusty_gui::{Availability, Meeting, SimpleDate};

if let Some(day) = SimpleDate::new(2026, 5, 4) {
    let busy = Meeting::new("a", "Busy", day, 540, 585);
    let group = Availability::new(day, &[]).with_duration(45)
        .with_people([("Mira", busy.into_iter().collect()), ("Nina", vec![])]);
    assert_eq!(group.openings()[0], 585..630);
}
```

Tap a time or use Up, Down and Enter. Hover or focus a time to see its band across the calendars. Read `take_selection()` to draft an invitation. Each calendar must use the same local day and time zone. `update` returns to combined mode.

Slots start on quarter hours when possible. A shorter gap keeps its first minute if rounding would lose it. Use `with_exact_starts(true)` to start at the first minute of each gap, `with_start_step` to change alignment in minutes and `with_suggestions_per_gap` to change the number of non-overlapping suggestions (four by default).

## RangeSlider

Keep a piece of a recording and see its duration while trimming.

```shot
name: widget-trim-range
frame: window
alt: A waveform with five cue points and the selected minute and eight seconds
```

```rust
use rusty_gui::RangeSlider;

let clip = RangeSlider::new(0., 120., 24., 92.)
    .with_histogram([0.2, 0.8, 0.7, 0.1])
    .with_named_markers([(24., "Arrival"), (92., "Close")])
    .with_kept_length(true);
assert_eq!(clip.range(), (24., 92.));
```

Hover a cue to read its name. Tap the strip to move the closer end to the nearest cue, or drag the rail between the handles to move both. Tab switches ends, Page Up and Page Down jump between cues and arrows fine-tune. The step and minimum gap still apply. A final cue at the maximum is selectable even when the last step is only partial. Use the same units for peaks along the strip, cues and range. The app applies the cut.

## ShortcutRecorder

Capture a key combination or choose a suggested shortcut by touch.

```shot
name: widget-shortcut
frame: window
alt: An outline command with three keycaps, Record and Clear actions and suggested shortcuts
```

```rust
use rusty_gui::prelude::*;

let shortcut = ShortcutRecorder::new("Show outline", None);
assert!(!shortcut.recording());
```

Choose Record shortcut by touch, click or Enter, then press a combination on a hardware keyboard. Escape, Tab, Cancel and loss of focus leave the old value intact. Supply `with_suggestions` for touch alone. Forward keys before application shortcuts while `recording()` is true. After `take_changed()`, check `value()` for conflicts before binding it. System shortcuts may never reach the app.

Call `set_conflict(Some("Used by Search"))` to announce a collision or `set_conflict(None)` to clear it. A different shortcut clears the warning automatically. `set_value` restores a default without reporting an edit. Printable keys need Ctrl, Alt or Command unless you opt in with `with_plain_keys(true)`. Function keys work on their own.

## PermissionMatrix

Compare what each role can do and change individual grants without disturbing locked settings.

```shot
name: widget-permissions
frame: window
alt: Guest, editor and owner columns with checks, dashes and locks across five actions
```

```rust
use rusty_gui::prelude::*;

let draft = PermissionMatrix::new(["Guest", "Editor"], ["Read", "Edit"])
    .with_grant(0, 0, true).with_lock(0, 1);
assert_eq!(draft.granted(0, 0), Some(true));
```

Tap a cell or use Tab and Space to toggle a grant. At large text sizes each permission sits above the row of roles. A check means allowed, a dash means off and a lock keeps the current setting. Tap a role name to reveal All and None. These only affect unlocked cells in that role. Use `with_lock_reason` to explain a policy on hover, tap and keyboard focus. Wide tables break into groups of columns. The indices in `granted(role, action)` start at zero. After `take_changed()` validate and authorize the draft in the host before saving it.

## RepeatEditor

Read a repeat rule in plain words as you choose a frequency, interval, weekdays and when the series ends.

```shot
name: widget-repeat
frame: window
alt: A reminder every two weeks on Monday, Wednesday and Friday
```

```rust
use rusty_gui::prelude::*;

let start = SimpleDate { year: 2026, month: 6, day: 17 };
let editor = RepeatEditor::new().with_start(start).with_rule(RepeatRule {
    frequency: Frequency::MonthlyWeekday,
    end: RepeatEnd::After(3),
    ..RepeatRule::default()
});
let dates: Vec<_> = editor.value().dates(start).collect();
assert_eq!(dates[1].day, 15); // Third Wednesday of July
```

Tap or use Tab and Space to pick a frequency, change the interval or toggle days. The week starts according to the current locale. `weekdays()` counts Monday as zero. When the end choices need more room, use the Ends menu. Weekdays wrap onto another row when seven touch targets do not fit. Monthly events can use the day number or the ordinal weekday of the start. Choose no end, an inclusive last date or an occurrence count. Arrow Down opens the calendar. Escape closes it.

Check `is_valid()` before saving `value()`. Restore with `set_value`. Store the start separately. A saved rule remembers the first day of the week independently of later locale changes. A day number missing from a month moves to its last day, including February 29 in a common year. The next month uses the original number again. A fifth weekday skips months without one. Use `dates(start).take(n)` to preview the next dates. Apply local time and daylight saving rules in the app.

## ColorPicker

Preview a color against a background and see whether it has enough contrast for ordinary or large text.

```shot
name: widget-contrast
frame: window
alt: The live caption color, a sample on the chosen background and its contrast ratio
```

```rust
use rusty_gui::prelude::*;

let palette = Theme::default_light().palette;
let picker = ColorPicker::new(palette.accent_ink)
    .with_contrast_against(palette.surface);
assert!(picker.contrast_ratio().is_some());
```

Drag the shade and hue, tap a preset or edit the hex value. Tab between controls and adjust with arrows. The spoken status and sample follow the last valid color. The check compares opaque RGB colors at 4.5 to 1 for ordinary text and 3 to 1 for large text. The app supplies the final background after compositing. Clear it with `set_contrast_against(None)` to hide the preview.

## QueryBuilder

Describe when a review needs a follow-up, then use the same rule to show extra form fields and filter the table.

```shot
name: widget-review-rule
frame: window
alt: Open reviews with either no owner or a due date before June 17, followed by the matching reviews
```

```rust
use rusty_gui::prelude::*;

let fields = [
    QueryField::new("status", "Status", QueryKind::Choice(vec!["Open".into(), "Closed".into()])),
    QueryField::new("owner", "Owner", QueryKind::Text),
    QueryField::new("due", "Due date", QueryKind::Date),
];
let rule = QueryRule::All(vec![
    QueryRule::test("status", QueryOp::Is, "Open"),
    QueryRule::Any(vec![
        QueryRule::test("owner", QueryOp::Empty, ""),
        QueryRule::test("due", QueryOp::Before, "2026-06-17"),
    ]),
]);
let editor = QueryBuilder::new(fields).with_value(rule);
assert!(editor.matches(|key| match key {
    "status" => Some("Open"),
    "due" => Some("2026-06-20"),
    _ => None, // No owner
}));
```

For a long filter, choose **Full rule** to read the whole sentence. Choose **All** to require every condition or **Any** to allow alternatives. Use **Add** on the group you want to extend. Under **Edit**, move a row up or down, into a neighboring group or out one level. Removing a group removes its children too. **Undo** restores them together. Tap a control or use Tab, arrow keys and Enter. Escape closes the current menu or calendar. Give the editor its measured height in the page's scrolling column.

Use stable field IDs. The field kind chooses the editor and comparisons. Narrow the list with `QueryField::with_comparisons` and replace the standard labels with `QueryBuilder::with_words`. Supply dates as `YYYY-MM-DD`, numbers as finite decimal strings and yes/no values as `true` or `false`. Text and choices are case-sensitive. An absent or blank value counts as empty.

Save `value().clone()` after `take_changed()` and load with `set_value`. The tree keeps missing field IDs and their operands. Empty groups, unfinished tests and unavailable fields block matching across the whole rule, even in **Any**. Check `is_valid()` before applying a draft. The app supplies the reference date and handles storage.

## CodeEditor

Write code, or read it with `read_only(true)`. Lines indented under another fold away, so a long file shows its outline.

```shot
name: widget-code-editor
frame: window
alt: A build file with colored words, line numbers and one folded block with three dots after its first line
```

```rust
use rusty_gui::{CodeEditor, syntax::Lang};

let source = "fn main() {\n    greet();\n}\n\nfn greet() {\n    println!(\"Hello\");\n}\n";
let mut editor = CodeEditor::new(source, Lang::from_path("src/main.rs"));
assert!(editor.toggle_fold(1)); // the first line is 1
assert!(editor.is_folded(1));
assert_eq!(editor.text(), source); // nothing is lost
editor.find_for("greet"); // opens what hides the match
if editor.take_changed() {
    println!("save {}", editor.text());
}
```

Press the arrow beside a number to fold, and press it or the three dots to open. The arrows show while the pointer is over the numbers. On a phone they always show, and a tap anywhere on the number does it.

| Keys | macOS | Windows, Linux |
| --- | --- | --- |
| Fold, unfold at the caret | Option+Cmd+`[`, `]` | Ctrl+Shift+`[`, `]` |
| Find, replace | Cmd+F, Cmd+H | Ctrl+F, Ctrl+H |
| Add the next match to the selection | Cmd+D | Ctrl+D |
| Turn lines into a comment and back | Cmd+`/` | Ctrl+`/` |
| Undo, redo | Cmd+Z, Shift+Cmd+Z | Ctrl+Z, Ctrl+Shift+Z |

- **Folds** follow the text while it is edited. A match, an undone change or `goto_line` in a hidden line opens its fold. `fold_all` leaves the outermost lines, `unfold_all` shows everything.
- **Height.** Without a height of its own the editor is as high as its lines, up to 40. In a pane it fills the room and scrolls.
- **Languages.** `Lang::from_path` takes a file name or an ending: Rust, TypeScript, JavaScript, Python, Go, Swift, Java, Kotlin, C, C++, C#, Ruby, Dart, PHP, Groovy with Gradle, Lua, R, SQL, shell scripts, HTML, CSS, JSON, YAML, TOML, Markdown and patches. Others stay plain. `DiffView`, `CodeBlock` and Markdown use the same ones.
