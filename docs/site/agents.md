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

Exact step text identifies a step. Repeated names match in order. Surviving steps keep their relative order and state. New steps use their supplied positions. Use `set_step_state` to report progress separately.

## Try it

Run `cargo run --example gallery -- --section agents` or `cargo run --example ai_workbench -- --widget revised-plan`. Add `--compact --light --snapshot plan.png` to the latter for a phone preview.
