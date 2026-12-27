# A board people arrange

`GlanceBoard` puts cards on a grid and lets people make it their own: move a card, make it small, medium or large, take it off and bring it back. Two columns fit on a phone, more on a desktop, and the cards keep their order.

```demo
route: glance-board
title: A board people arrange
size: l
caption: Press Arrange. Then pull a card to another place, or pull its corner. With a finger, hold a card until it lifts.
```

## Make a board

```rust
use rusty_gui::prelude::*;

let mut board = GlanceBoard::new([
    BoardCard::new("water", "Water", WaterDay::new(2000.)).with_size(GlanceSize::Small),
    BoardCard::new("lamp", "Lamp", RoomLight::new("Desk", 70.)),
    BoardCard::new("speed", "Speed", SpeedTrip::new(120.)).put_away(),
]);
board.set_editing(true); // For an Arrange button of your own.
```

A card is any widget with a key for your app and a name for people. The [glance cards](glance.md) change their layout with the size, so give them no size of their own. Put the board into a page that scrolls and leave some room around it, as the round buttons hang over the corners.

## Arrange

| To | Mouse and finger | Keyboard |
| --- | --- | --- |
| Begin and end | Your button, or hold a card with a finger | Your button, and Escape ends |
| Move a card | Pull it. A finger holds it first | Space, arrow keys, Space |
| Change its size | Pull its corner, or press the corner for the next size | Plus and minus |
| Take it off | The button at its corner | Delete |
| Bring one in | Press a card below the board, or pull it to its place | Go on to it with the arrow keys, then Enter |
| Take a step back | A button that calls `undo` | Ctrl+Z, or Cmd+Z on a Mac |

The page scrolls along while somebody holds a card at its edge. Screen readers hear where a card went, and can move, resize and remove it with their own commands.

While nobody arranges, the cards work as they do anywhere else.

## Keep it for the next start

Ask `take_change` after each event, and save the arrangement as lines of text.

```rust
use rusty_gui::{platform::saved, prelude::*};

fn keep(board: &mut GlanceBoard) -> std::io::Result<()> {
    if board.take_change().is_some() {
        let places = board.arrangement();
        let lines: Vec<_> = places.iter().map(ToString::to_string).collect();
        saved::write("my-app", "cards", &lines.join("\n"))?;
    }
    Ok(())
}

fn restore(board: &mut GlanceBoard) {
    if let Some(text) = saved::read("my-app", "cards") {
        let places: Vec<_> = text.lines().filter_map(|line| line.parse().ok()).collect();
        board.arrange(&places);
    }
}
```

A line reads `medium weather`. A card your app no longer has is left out, and a new one waits below the board.

## Choose cards your own way

The cards that are put away stand below the board while it is arranged. If your app has a chooser of its own, turn that off with `with_shelf(false)`, list `away()` and call `add` with a key.

The example [`home_screen`](../../examples/home_screen.rs) is a whole app around the board, with undo and saving.
