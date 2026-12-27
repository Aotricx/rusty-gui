# Messages, tours and boards

Five widgets that lead a person through work: messages that stack up and can be undone, a tour of a window, the steps of a longer task, a board with cards to pull, and two pictures to compare.

```demo
route: guides
title: Messages, tours and boards
size: l
caption: The gallery section, running here. Send a photo, start the tour and pull a card to another column.
```

| You want to | Use |
| --- | --- |
| Say that something happened, with a way back | [`ToastStack`](#toaststack) |
| Show somebody around | [`GuidedTour`](#guidedtour) |
| Show where a person is in a longer task | [`Stepper`](#stepper) |
| Let work move from column to column | [`KanbanBoard`](#kanbanboard) |
| Show before and after | [`CompareSlider`](#compareslider) |

## Message attachments

Put an `AttachmentTray` inside a `MessageBubble` and let the history scroll. Give each file a stable ID and use `AttachmentItem::with_actions` to choose its commands. At large text sizes, commands move below the preview when they would crowd the filename. Read `take_event()` to find the requested action and file ID.

For a long conversation use a `WidgetList` with a `ReadingPosition`. When space is tight, the Jump to latest button shows a down arrow and the new message count. Its full name stays available to screen readers.

## ToastStack

Short messages above your window. New ones come in at the edge and push the older ones back. Pointing at them spreads them out and stops their time. A title may take two lines, and on a phone the button goes below a longer message.

```shot
name: widget-toast-stack
frame: window
alt: A window with three messages stacked at the lower right. The first says Message archived and has an Undo button
```

Wrap the root of your window in it.

```rust
use rusty_gui::{Button, Toast, ToastEvent, ToastPlace, ToastStack, Tone};

let mut window = ToastStack::new(Button::new("Send")).with_place(ToastPlace::BottomRight);

window.push(Toast::new("Message archived").with_id("mail-7").with_action("Undo"));

// Something that takes a while, and what became of it:
window.push(Toast::working("photo", "Sending photo"));
window.update("photo", Toast::new("Photo sent").with_tone(Tone::Success));

while let Some(event) = window.take_event() {
    match event {
        ToastEvent::Action(id) => println!("undo {id}"),
        ToastEvent::Closed(id) => println!("{id} was read"),
    }
}
```

- **Time.** A message goes by itself after a few seconds. One that is working, or that you give `with_lifetime(None)`, stays.
- **Your own widget** is behind `child()` and `child_mut()`.
- **Close it** with its cross, by pulling it to the side with the mouse, a finger or two on a trackpad, or with the keyboard: F8 goes to the messages, Delete closes one and Escape goes back.
- **Do not hide what matters.** A message may be gone before it is read. A fault that needs an answer belongs into the page.
- **Screen readers** hear the title and the text as soon as it comes, and a failed one (`Tone::Danger`) at once.

## GuidedTour

Darkens the window, keeps one widget in the light and says a few words about it.

```shot
name: widget-guided-tour
frame: window
alt: A dark window in which only the search field is bright. A card below it says Find anything and has three dots and the buttons Skip and Next
```

Stops name their widgets by the label a screen reader reads, so the widgets need no change. A name in several places means the first one, and the title of a card is only its title: give `at_widget(card.id())` to light the whole card.

```rust
use rusty_gui::{Button, GuidedTour, TourEnd, TourStep};

let mut window = GuidedTour::new(Button::new("Export"), [
    TourStep::new("Welcome", "Two things to know before you start."),
    TourStep::new("Take it with you", "This saves the page as a file.").at("Export"),
]);
window.start();
assert_eq!(window.step(), Some(0));

match window.take_ended() {
    Some(TourEnd::Finished) => println!("do not show it again"),
    Some(TourEnd::Skipped(at)) => println!("left at stop {at}"),
    None => {}
}
```

- **Finding the place.** A widget in a scrolled area is scrolled into view. One that is missing puts the words in the middle of the window. `at_widget(id)` points at a widget that has none.
- **Trying it out.** `with_open_target(true)` lets the person use the widget in the light during that stop, with the pointer or by typing. Tab goes from the buttons into the widget and back.
- **Keyboard.** Enter or Right goes on, Left goes back and Escape ends the tour.

## Stepper

What is done, where the person is and what follows, side by side or below each other. Where the names have no room, only the present one is written, and more steps than fit as circles become short bars.

```shot
name: widget-stepper
frame: window
alt: Four steps in a row. Cart and Address have a check mark, Payment is the present one and Review follows
```

```rust
use rusty_gui::{Step, Stepper};

let mut steps = Stepper::new(["Cart", "Address", "Payment"].map(Step::new)).with_current(1);
steps.set_error(1, true); // the address was refused
steps.set_error(1, false);
steps.advance();
steps.advance();
assert!(steps.is_finished());

if let Some(step) = steps.take_chosen() {
    println!("show step {step}");
}
```

```shot
name: widget-stepper-vertical
frame: window
alt: Four steps below each other with a line of text each. The second one went wrong and has a warning sign
caption: `with_vertical(true)`, with a text for each step and one that failed.
```

- **Going back.** A step that is done can be pressed. `with_free_order(true)` opens the ones ahead as well.
- **Keyboard.** The arrow keys go from step to step and Enter opens one.

## KanbanBoard

Cards in columns. Pull a card to another place and the others make room for it.

```shot
name: widget-kanban-board
frame: window
alt: The columns To do, Doing and Done with cards. Doing has three cards and a limit of two, and says so with a warning sign
```

```rust
use rusty_gui::{KanbanBoard, KanbanCard, KanbanColumn};

let mut board = KanbanBoard::new([
    KanbanColumn::new("todo", "To do").with_cards([
        KanbanCard::new("a", "Write the text").with_tag("Text", 2).with_note("Fri"),
    ]),
    KanbanColumn::new("doing", "Doing").with_limit(2),
]);
board.push_card("doing", KanbanCard::new("b", "Choose the photos"));
assert_eq!(board.cards("doing").count(), 1);

while let Some(to) = board.take_move() {
    println!("{} is now in {}, at place {}", to.card, to.to, to.index);
}
if let Some(card) = board.take_opened() {
    println!("open {card}");
}
```

- **Touch.** Hold a card until it lifts, then pull it. A finger that moves at once scrolls, and columns that do not fit scroll to the side.
- **Keyboard.** The arrow keys go from card to card. Space lifts one, the arrow keys carry it, Space puts it down and Escape brings it back. Enter opens a card.
- **From your side.** `remove_card` and `insert_card` move a card without the person, for example back when they undo it.
- **Limit.** A column over its limit says so. It does not refuse the card.
- **Screen readers** hear where a card went: "Choose the photos is in Done, 2 of 2".

## CompareSlider

Two pictures of the same thing in one frame, with a line to pull between them.

```shot
name: widget-compare-slider
frame: window
alt: Hills at sunset. The left half is gray as the camera saw it, the right half has warm colors
```

```rust
use rusty_gui::{CompareSlider, scene::ImageData};
use std::sync::Arc;

fn compare(camera: ImageData, edited: ImageData) -> CompareSlider {
    let mut compare = CompareSlider::new(Arc::new(camera), Arc::new(edited))
        .with_labels("Camera", "Edited");
    compare.set_position(0.3);
    compare
}
```

- **Use it** by pulling the line, pressing anywhere, or with the arrow keys, Page Up and Page Down.
- **Shape.** The frame has the shape of the first picture, and both fill it.

## See it in an example

```sh
cargo run --release --example guides
cargo run --release --example guides -- --widget kanban-board
cargo run --release --example gallery -- --section guides
```

[`examples/gallery/guides.rs`](../../examples/gallery/guides.rs) has the samples of this page.
