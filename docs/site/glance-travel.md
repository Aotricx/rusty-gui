# Glance cards for travel

| You want to | Use |
| --- | --- |
| Give directions turn by turn | [`Navigation`](#navigation) |

A glance card answers one question. It has three layouts of their own: small for one number
or shape, medium with what belongs around it, and large with the whole story and its controls.
Call `with_size` to choose one, or give the card a rectangle and let it choose. When you change
the size, the same shapes move to their new places.

Every value comes from your app, with your units and words. Say how far it can be trusted with
`set_state`: `GlanceState::Live`, `Stale("12 min ago")`, `Offline("Not connected")` or
`Missing("No position yet")`. The picture turns gray and the second line says why. Nothing asks
for a frame while nothing moves, and with reduced motion everything stands in its place at once.

## Navigation

Give directions turn by turn on a map drawn from your own streets.

```shot
name: widget-navigation
frame: window
alt: Directions to turn right in 120 meters, small, medium and large, on a map with the way in blue
```

```rust
use rusty_gui::prelude::*;

// Meters east and south of any fixed point.
let at = |x: f32, y: f32| Point::new(x, y);
let map = StreetMap::new([
    Street::new("Elm Street", [at(0., -300.), at(0., 300.)]),
    Street::new("Oak Avenue", [at(-300., -120.), at(400., -120.)]).with_width(16.),
])
.with_ground(Ground::Park, [at(20., -90.), at(90., -90.), at(90., 0.), at(20., 0.)]);

let mut card = Navigation::new(map, [at(0., 200.), at(0., -120.), at(300., -120.)])
    .with_steps([
        // The number is the point of the route where it happens.
        RouteStep::new(1, RouteTurn::Right, "Turn right").with_street("Oak Avenue"),
        RouteStep::new(2, RouteTurn::Arrive, "Arrive").with_street("Harbor Hall"),
    ])
    .with_size(GlanceSize::Large);

// With every new position:
card.set_progress(140.);
card.set_speed(Some(("26".into(), "km/h".into())));
card.set_summary("2 min", "480 m · 10:42");
assert_eq!(card.route_length(), 620.);
```

The arrow glides from one position to the next in the time you set with `with_fix_interval`,
a second by default. The map goes out by itself until the next turn is in the picture.
`with_distance_format` writes distances your way, for example in miles.

In the large size press a step to see its place on the map, and press it again to go back to the
position. Up and Down walk through the steps, and Escape goes back. `take_preview` tells your app
about it. The compass turns the map with the heading. Screen readers hear the next step when it
changes and get the distance, the time and the speed as the description.

The card knows no roads and looks for no way: pass the streets, the route and the steps of your
own service. Do not use it as the only guide on the road.
