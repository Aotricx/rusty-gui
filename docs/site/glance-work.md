# Glance cards for work

```demo
route: glance-work
title: Work cards
size: l
caption: Pull the lever of the second rocket all the way to the ring. Then go through the rack with the arrows beside the machine.
```

| You want to | Use |
| --- | --- |
| Watch a release and send it out | [`ReleaseLaunch`](#releaselaunch) |
| See which machine needs somebody | [`ServerRack`](#serverrack) |

Every card has a small, a medium and a large layout. `with_size` fixes one. Without
it the rectangle decides. All values come from your app, and the card reports what a
person wants. They look good on a wall too: a card at rest asks for no frames.

Tab goes through the controls of a card. `with_state` marks a reading that is old,
missing or not connected. A card that is not connected takes no orders. With reduced
motion the pictures stand still at their newest values.

## ReleaseLaunch

A build pipeline that ends in a launch. Each step holds the rocket with one arm until it
is done.

```shot
name: widget-release-ready
frame: window
alt: A rocket on its pad under the night sky. All five steps are done and a lever with a ring at its end waits to be pulled
```

```rust
use rusty_gui::{LaunchStage, ReleaseLaunch, StepState};

let mut launch = ReleaseLaunch::new("Website 2.4", ["Build", "Test", "Sign"])
    .with_steps([StepState::Done, StepState::Running]);

// When the pipeline reports:
launch.set_step(1, StepState::Done);
launch.set_step(2, StepState::Done);
assert!(launch.is_ready());

if launch.take_launch() {
    println!("publish it");
}
if let Some(step) = launch.take_again() {
    println!("run step {step} again");
}
// Once people can use it:
launch.set_stage(LaunchStage::Live);
```

When every step is done, a person pulls the lever of the large layout to the ring at its other
end, and the rocket takes off. Whoever lets go before is back at the beginning and nothing
happened, so no question has to come after it. With the keyboard, hold Enter or Space. A screen
reader finds a button. The same lever is a widget of its own: [`PullLever`](fields.md#pulllever).

A step that went wrong stops the countdown. The card names it and offers **Try again**.
The rocket stays on its way until you say `LaunchStage::Live`, and then it is in orbit.

## ServerRack

Your machines in their rack. The lamps flicker as hard as they work.

```shot
name: widget-server-rack
frame: window
alt: A rack with a switch, servers, disks and a battery. One lamp is yellow, and the large card shows that machine closer: files-1 is almost full at 93 percent
```

```rust
use rusty_gui::{RackKind, RackState, RackUnit, ServerRack};

let mut rack = ServerRack::new("Rack 4", [
    RackUnit::new(RackKind::Switch, "Switch").with_load(0.34),
    RackUnit::new(RackKind::Server, "web-1")
        .with_load(0.46)
        .with_past([0.2, 0.31, 0.58, 0.46])
        .with_fact("52 °C", "Heat"),
    RackUnit::new(RackKind::Storage, "files-1")
        .with_load(0.93)
        .with_state(RackState::Warning("Almost full".into())),
]);
// The one in trouble is shown first, until a person goes to another.
assert_eq!(rack.shown(), 2);
rack.set_shown(Some(1));
```

Give the whole list to `set_units` whenever something changed. What a person looks at stays.
A machine that is down has a red lamp and a cross, one that needs somebody a yellow lamp and a
triangle, so the state never hangs on the color alone. A screen reader hears a new trouble once.

`with_load` is how hard a server works, how full the disks are or how full the battery is.
`with_fact` adds two readings with your words, and `with_past` draws the last hours.
