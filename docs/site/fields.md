# Fields for more than text

Nine fields for answers that are not a line of text: tags, a code from a message, a number, stars, a span on a scale, a place along a path, a lever for a decision, a span of days, and commands in a circle around the pointer.

They keep to the rules of the other fields. What the person changed is taken once with a `take_…` method after an event, errors stand in words below the field, and everything works with the keyboard, a mouse and a finger.

```demo
route: fields
title: Fields for more than text
size: l
caption: The gallery section, running here. The right code is 246 810. Drag along the trail and pull the lever. For the commands, right click the last card or hold a finger on it.
```

| You want to ask for | Use |
| --- | --- |
| Labels, people or addresses | [`TagInput`](#taginput) |
| A code from a message or an app | [`CodeInput`](#codeinput) |
| How many, how heavy, how much | [`NumberField`](#numberfield) |
| A rating | [`StarRating`](#starrating) |
| From and to on a scale | [`RangeSlider`](#rangeslider) |
| A place along a trail or a track | [`PathSlider`](#pathslider) |
| A decision that nobody makes by accident | [`PullLever`](#pulllever) |
| The first and the last day | [`DateRangePicker`](#daterangepicker) |
| One of up to eight commands, quickly | [`CommandDial`](#commanddial) |

For one line of text there is `TextBox`, for one day `DatePicker`, for one choice of many `PickList` and `ComboBox`. On a narrow phone with large text, `DatePicker` and `Calendar` use the full width of each day to keep both digits visible.

## TagInput

Enter or a comma turns the text into a tag, and a pasted list or column of a spreadsheet becomes many. A tag you know is offered in gray behind the cursor. One that is there already is pointed out instead of added twice.

```shot
name: widget-tag-input
frame: window
alt: A field with the tags ada@example.com and grace@example.com and a third one, linus, marked as not valid
```

```rust
use rusty_gui::TagInput;

let mut people = TagInput::new(["ada@example.com"])
    .with_label("Invite people")
    .with_placeholder("Add an address")
    .with_suggestions(["alan@example.com", "grace@example.com"])
    .with_check(|tag| tag.contains('@'))
    .with_limit(20);
people.add("linus");
assert!(!people.is_valid()); // it is kept and marked, so the person can mend it

if people.take_changed() {
    println!("{:?}", people.tags().collect::<Vec<_>>());
}
```

- **The check** and the format of a `RangeSlider` are closures. They can `move` in what they need, such as the domain of a company or the currency of the person.
- **Start over.** `clear()` empties the field, for example after the invitations went out.
- **Keyboard.** Tab or Right takes the offered tag. Backspace in the empty field first chooses the last tag, then removes it. Left and Right go from tag to tag.
- **Draft.** `draft()` is the text that is no tag yet. Look at it before you close a dialog.

### Editable recipients

Use `with_tokenizer(recipient_tokens)` to split a list on commas, semicolons and line breaks outside double quotes. A backslash protects the next character. An unfinished entry stays in the draft. Before submitting, call `commit_draft()` and check both its remainder and `is_valid()`. Use `with_validation` to provide an error message and `invalid_reason(index)` to show it beside the field.

With `with_edit_on_backspace(true)`, press a tag, press Enter on a chosen tag, or press Backspace in an empty field to edit an entry. The cross removes it. `take_edit()` tells the host which value was reopened. A suggestion can replace the draft with `set_draft(text)`.

### Identity tokens

Pass `IdentityToken::new(id, name, address)` values to `with_identities`. When two people share a name, their chips show their addresses. Screen readers announce both values, and `tags()` yields the submitted values. Use `accept` to choose a suggestion for the draft and `resolve` to identify a raw entry in place. A duplicate key or address leaves the choice unchanged.

Call `reconcile` with the complete directory when it changes. A renamed person keeps their place. If someone disappears or their address changes, the original address remains available in `unresolved()` for review. Check that list before sending. Use `take_edited_id()` to reopen the right contact and `remove_id` to remove one by key.

## CodeInput

A field for the six digits of a sign-in message. A whole code can be pasted, with spaces or without, and it is ready as soon as the last sign is there.

```shot
name: widget-code-input
frame: window
alt: Six cells in two groups of three. The first three hold 2, 4 and 6 and the fourth has the cursor
```

```rust
use rusty_gui::CodeInput;

let mut code = CodeInput::new(6).with_groups_of(3).with_label("Code from the message");
code.set_code("246 810");
assert!(code.is_complete());
assert_eq!(code.code(), "246810");

if let Some(entered) = code.take_completed() {
    if entered != "246810" {
        code.set_error("This is not the right code. Try it again.");
    }
}
```

- **Letters.** `with_letters(true)` takes them too. Anything else is left out while typing.
- **Secret codes.** `with_masked(true)` shows dots and signals a secret field to the system keyboard. Debug output omits the digits even when the code is visible.
- **Error.** The text stands below the cells and is read out. It goes with the next key.

## NumberField

A number, typed or changed with two buttons. `value()` is always a number within the limits, so you never read a half finished one. Someone who types 400 where 31 is the most gets 31 when they leave the field.

```shot
name: widget-number-field
frame: window
alt: A field with 6 boxes and one with 2.5 kg each, both with a minus and a plus button, and below them the sum of 15.0 kg
```

```rust
use rusty_gui::NumberField;

let mut every = NumberField::new(1., 31., 5.).with_unit("days").with_label("Repeat every");
if let Some(days) = every.take_changed() {
    println!("every {days} days");
}
let price = NumberField::new(0., f64::INFINITY, 12.5).with_step(0.5).with_decimals(2);
assert_eq!(price.value(), 12.5); // and the field shows 12.50
```

- **Keyboard.** Up and Down go one step, with Shift or Page Up and Page Down ten. Enter takes the number, and `was_submitted()` tells about it.
- **Buttons.** Hold one to go on. On a phone they do not open the keyboard.
- **Decimals.** The step says how many a number may have. A comma is read as a decimal point too, and 1,000 as a thousand.
- **Slider or field?** A [`Slider`](../AI-GUIDE.md) is quicker for a guess, such as the volume. Take this field when the person knows the number.

## StarRating

Point, tap or drag to rate. Pressing the chosen star again takes the rating back. Read only, it shows an average to the exact tenth.

```shot
name: widget-star-rating
frame: window
alt: Five stars of which three and a half are filled, and a smaller row that shows 4.3 from 1,284 people
```

```rust
use rusty_gui::StarRating;

let mut mine = StarRating::new(0.).with_halves(true).with_label("Your rating");
mine.set_value(3.5);
if let Some(stars) = mine.take_changed() {
    println!("the person gave {stars}");
}
let average = StarRating::new(4.3).with_read_only(true).with_note("1,284 people");
assert_eq!(average.value(), 4.3);
```

- **Keyboard.** The arrow keys change the rating, a digit sets it, and Home or Backspace takes it back.
- **Shape.** Empty stars are hollow, so the rating does not depend on color.

## RangeSlider

From and to on one scale. A histogram above it shows how much is left in the span. For fractional values, use a matching step. For example, `RangeSlider::new(0., 10., 1.25, 8.75).with_step(0.25)` keeps both quarter-second cuts.

```shot
name: widget-range-slider
frame: window
alt: A histogram with two hills above a track with two handles at $90 and $320. The bars between them are colored
```

```rust
use rusty_gui::RangeSlider;

let offers = [2., 8., 30., 44., 21., 12., 18., 6.];
let mut price = RangeSlider::new(0., 500., 90., 320.)
    .with_step(5.)
    .with_min_gap(20.)
    .with_label("Price")
    .with_format(|v| format!("${v:.0}"))
    .with_histogram(offers);
price.set_range(400., 100.); // either order
assert_eq!(price.range(), (100., 400.));

if price.take_changed() && !price.is_dragging() {
    println!("search again");
}
```

- **Pointer and touch.** Drag a handle, or the part between them to move both. With `with_named_markers` and `with_kept_length(true)`, a long cue moves below the duration when space is tight.
- **Keyboard.** Tab goes from the first handle to the second. The arrow keys move by a step, Page Up and Page Down jump between cues (or by a tenth of the scale without cues). Home and End go as far as allowed, including a partial last step.

## PathSlider

A slider along a line of your own: a trail, a river, a race track, a route on a plan. The thumb
follows the line and never jumps to a part of it that only comes near.

```shot
name: widget-path-slider
frame: window
alt: A trail that winds up in hairpins with a thumb on it at 2.9 kilometers. The part already walked is stronger, and rings mark a spring, a hut and the summit
```

```rust
use rusty_gui::PathSlider;

let mut way = PathSlider::new(0., 6.4, 2.1)
    .with_path("M4 86C26 92 44 80 66 84C96 90 128 78 122 68C116 58 62 72 52 60")
    .with_step(0.1)
    .with_label("On the trail")
    .with_stops([(2.1, "Spring"), (6.4, "Summit")])
    .with_done(1.6)
    .with_format(|km| format!("{km:.1} km"));
assert_eq!(way.stop(), Some("Spring"));

if let Some(km) = way.take_changed() {
    println!("show what is at {km}");
}
```

- **The line.** `with_path` takes the data of an SVG path, and `with_points` a list of positions, such as a recorded walk. It is fitted into the widget and keeps its shape. Equal steps of the value are equal distances along the line.
- **Drag.** Take the thumb or press on the line. On a touch screen, a finger beside the line moves the page. Escape while dragging goes back to the value before.
- **Keyboard.** The arrow keys go one step, Page Up and Page Down from stop to stop, Home and End to the ends.
- **What is done.** `with_done` marks a second value on the line, for instance how far somebody really is.

## PullLever

A lever for a decision that nobody makes by accident: publish, erase, open the gate. It acts when
the grip is pulled to the ring at the other end, so no "Are you sure?" has to come after it.

```shot
name: widget-pull-lever
frame: window
alt: A lever that leans to the left on its base. An arc with arrows leads to a ring at the right, and the words below say Publish the catalog, pull it all the way
```

```rust
use rusty_gui::PullLever;

let mut lever = PullLever::new("Publish the catalog")
    .with_hint("Pull it all the way")
    .with_done("Published");

if lever.take_pulled() {
    println!("send it");
}
// It stays down. When it may be used again:
lever.set_thrown(false);
```

- **Let go before the end** and it springs back. Nothing happened.
- **Keyboard.** Hold Enter or Space for less than a second. Let go before and it goes back.
- **Screen readers** find a button with your label, and pressing it acts at once.
- **Danger.** `with_danger(true)` draws it in the color of things that cannot be taken back. Where they can be, a plain button and a way to undo is still the better choice.

## DateRangePicker

Two months beside each other, or one on a phone. Press the first and the last day in any order, or drag from one to the other. The days that would be chosen are shown on the way.

```shot
name: widget-date-range-picker
frame: window
alt: May and June 2026 with a band from May 14 to June 3, four spans to choose at once, and the words 21 days
```

```rust
use rusty_gui::{DateRange, DateRangePicker, SimpleDate};

let day = |month, day| SimpleDate { year: 2026, month, day };
let mut report = DateRangePicker::new()
    .with_label("Report")
    .with_today(day(5, 20))
    .with_limits(None, Some(day(5, 20))) // nothing after today
    .with_presets([("Last 7 days", DateRange::new(day(5, 14), day(5, 20)))])
    .with_range(DateRange::new(day(5, 12), day(5, 4)));
assert_eq!(report.range().map(DateRange::days), Some(9)); // both ends count

if report.take_changed() {
    println!("{:?}", report.range());
}
```

- **Keyboard.** The arrow keys move by a day and a week, Page Up and Page Down by a month. Hold Shift with Page Up or Page Down to move by a year in any calendar. Enter takes a day, and Escape takes the first one back.
- **Region.** The first day of the week and the names follow the region of the person. `locale::current().date(range.start)` writes a day the same way for a text of your own, and `format_iso()` writes `2026-05-14`.
- **Limits.** With a last day in the present month, the month before stands beside it, and the arrows stop at the limits. A preset is disabled if either end falls outside the limits. `SimpleDate::today()` is the day where the person is.

## CommandDial

Up to eight commands in a circle around the pointer. Each lies in its own direction, so after a few times the hand knows the way: press, flick, let go.

```shot
name: widget-command-dial
frame: window
alt: A circle with eight commands over a picture: Copy at the top, then Share, Favorite, Archive, Delete in red, Details, Edit, and Restore, which is switched off
```

```rust
use rusty_gui::{CommandDial, DialItem, IconName, Text};

let mut photo = CommandDial::new(Text::new("harbor-at-dusk.png"), [
    DialItem::new("copy", "Copy", IconName::Copy),
    DialItem::new("edit", "Edit", IconName::Edit),
    DialItem::new("delete", "Delete", IconName::Trash).danger(true),
    DialItem::new("undo", "Restore", IconName::Refresh).disabled(true),
])
.with_label("Photo");

if let Some(id) = photo.take_action() {
    println!("{id}");
}
```

- **Open it.** Right click, hold a finger, or press the menu key or Shift+F10. A button can call `open()`.
- **Choose.** Hold, move and let go, or let go in the middle and press a command. The arrow keys and the digits work as well. Escape or the middle closes it.
- **Place.** Give the same command the same direction everywhere. The circle always stays inside the window.
- **Your own layout.** While `is_open()` is true, give the dial every event first and paint it last, as for any overlay. `with_layers` binds it to the overlay stack of your window.

## See it in an example

```sh
cargo run --release --example fields
cargo run --release --example fields -- --widget command-dial
cargo run --release --example gallery -- --section fields
```

[`examples/gallery/fields.rs`](../../examples/gallery/fields.rs) has the samples of this page.
