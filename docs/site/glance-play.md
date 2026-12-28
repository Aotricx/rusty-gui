# Games, sport and nights out

Aim the cue, mark a throw or follow a car through the field. The app supplies the position, applies the rules and decides what happens after a move. Each card works on its own.

```demo
route: glance-play
title: Games and sport
size: l
caption: Drag across the pool table to aim the cue. Follow the dotted line from the white ball.
```

Run `cargo run --example glance_play` for all ten together. Add `-- --widget pitch` to isolate the formation or `-- --compact --width 320 --light --snapshot play.png` to save the page at phone width.

## Make a move

Tap the picture or drag to preview a choice. Release to send it. Escape or a cancelled touch restores the starting choice. Tab reaches the picture as one control. Right and Up advance, Left and Down go back, Home and End reach the endpoints. Enter or Space repeats a move. A screen reader can read the choice, increment, decrement or set the numeric value.

Read `value()` for the preview and drain `take_move()` after each event for the most recent committed choice. Indexes start at zero. Call `set_value(n)` to position the control without sending a move. Empty feeds have no control. Only a live feed accepts input. Use `with_size` to fix a layout or leave it to the available rectangle.

```rust
use rusty_gui::{DartBoard, GlanceSize};

let mut board = DartBoard::new(301)
    .with_size(GlanceSize::Large);
board.set_value(40);
assert_eq!(board.points(), 60);
assert_eq!(board.take_move(), None);
board.set_visit(241, [60]);
```

## What the app receives

Table, wall and pitch positions are fractions from the top left. On the table and pitch, the number comes before the two coordinates.

### Pool (`pool`)

`PoolTable::new((0.2, 0.5), [(8, 0.7, 0.5)])`

Clockwise degrees from the right of the cue ball. Use `set_table` after a shot.

### Darts (`darts`)

`DartBoard::new(301)`

Singles 0–19 clockwise from 20, doubles 20–39, triples 40–59, outer bull 60 and bull 61. Read `points()` before applying any checkout rule. The large board shows earlier throws from `set_visit`.

### Bowling (`bowling`)

`BowlingLane::new([true; 10])`

Board index from the left. `set_pins` takes standing pins in number order. The large lane lists the leave.

### Climbing (`climb`)

`ClimbingWall::new([(0.3, 0.9), (0.5, 0.5)])`

Nearest hold in the route. Large adds height and the next direction. Replace the route with `set_route`.

### Race circuit (`race`)

`RaceCircuit::new([(7, 1.3), (3, 1.1)])`

Index in the timing feed. Pass car number and laps including partial progress to `set_positions`. Reordering keeps the same car selected. Large shows the leaders.

### Football (`pitch`)

`FootballPitch::new([(1, 0.1, 0.5), (9, 0.9, 0.4)])`

Index of the nearest shirt. `set_team` tracks the shirt number. The team attacks right. Medium and large show shirt numbers. Large adds the selected channel.

### Prize claw (`claw`)

`PrizeClaw::new(["Bear", "Cat"])`

Prize bay from the left. Restock with `set_prizes`.

### Fireworks (`sky`)

`FireworkShow::new(5)`

Launch station from the left. `set_stations` changes the count.

### Fishing (`lake`)

`FishingLake::new([1.2, 4.5, 2.1])`

Index of the sounding under the float. `set_depths` takes equally spaced depths in meters. Large includes the depth range.

### Wine cellar (`cellar`)

`WineCellar::new([("Merlot", 2019, 4)])`

Lot in shelf order. Pass name, vintage and bottle count to `set_lots`. Empty slots remain selectable for restocking.
