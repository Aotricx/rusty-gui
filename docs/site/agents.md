# Agents at work

Follow a running task and see what changed. For comparisons, memory and evidence, see [Widgets for AI models](ai-widgets.md).

```demo
route: agents
title: Agents at work
size: l
caption: A field survey changes course.
```

| You want to | Use |
| --- | --- |
| Follow a changing checklist | [`Plan`](#plan) |
| Preview context window eviction and pinned tokens | [`ContextMap`](#contextmap) |

## Plan

The team already collected the readings. When the gauges disagree, two checks appear and the old estimate drops out of the progress count.

```shot
name: widget-revised-plan
frame: window
alt: Six steps with two New tags, two check marks and a dropped estimate below No longer planned
```

```rust
use rusty_gui::prelude::*;

let mut plan = Plan::new("Map the inlet").with_steps(vec![
    PlanStep::new("Read gauges", ActivityState::Done),
    PlanStep::new("Estimate", ActivityState::Queued),
]);
plan.revise(vec![
    PlanStep::new("Read gauges", ActivityState::Queued),
    PlanStep::new("Check buoy", ActivityState::Working),
], "The gauges disagree.");
assert_eq!(plan.completed(), 1);
plan.set_step_state(1, ActivityState::Done);
```

Tap the title or press Enter or Space to fold the plan. After three dropped steps, tap Show more or reach it with Tab and press Enter. Changes last one revision. An empty reason clears all marks.

Exact step text identifies a step. Repeated names match in order. Steps follow the incoming order. Matching steps keep their state. Use `set_step_state` to report progress separately.

## ContextMap

`ContextMap` previews which tokens will fall out. Supply `ContextPart` groups oldest first and mark fixed groups with `pinned()`. Use `set_reserve` for the next turn. The bar previews retained tokens and the reserve on the right, and `shortfall()` reports what still cannot fit.

```shot
name: widget-context-map
frame: window
alt: Four groups fill the window. The oldest 3,000 tokens of earlier messages fall out to make room for a reserve.
```

```rust
use rusty_gui::prelude::*;

let mut map = ContextMap::new(100, vec![
    ContextPart::new("Instructions", 20).pinned(),
    ContextPart::new("History", 70).with_preview("First note"),
]);
map.set_reserve(25);
assert_eq!(map.evicted(1), 15);
```

Tap a group with a preview or use Up, Down and Enter to read the opening lines. Leave private text out of previews. Use `with_separator` to override the platform language’s grouping character. This preview assumes token-level trimming in the supplied order. Use the host’s own retention rules for actual removal. Try `--widget context-map`.

## Try it

Run `cargo run --example gallery -- --section agents` or `cargo run --example ai_workbench -- --widget revised-plan`. Add `--compact --light --snapshot plan.png` to the latter for a phone preview.
