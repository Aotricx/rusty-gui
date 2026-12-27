# Agents at work

Can you reach the lighthouse by noon? Press **Play** in **Cross the inlet**. Watch the plan and the calls to the ferry board and trail guide. Pause to inspect a call.

```demo
route: agents
title: A run from start to end
size: l
caption: At six seconds the clock stops for you. Take over, choose the ferry or the footbridge, then hand the plan back.
```

Your choice changes the arrival time and the passage cited in the answer. Open the passage to check it, then expand a usage row for the running total. **Replay** starts over. Tap the controls or use Tab and Enter. Left and Right choose the crossing.

One scripted clock drives the whole example. Waiting, pausing and finishing stop the clock. All times, sources and charges are invented. Run it alone with `cargo run --example ai_workbench -- --widget agent-run`. For comparisons, memory and evidence, see [Widgets for AI models](ai-widgets.md).

| You want to | Use |
| --- | --- |
| Follow a changing checklist | [`Plan`](#plan) |
| Preview context window eviction and pinned tokens | [`ContextMap`](#contextmap) |
| Find blocked and overlapping tool calls | [`ToolWaterfall`](#toolwaterfall) |
| Take over paused agent work or hand it back | [`HandoffCard`](#handoffcard) |
| Track input and output tokens and cost per turn | [`UsageStream`](#usagestream) |
| Replay a voice conversation at an interruption | [`VoiceTurns`](#voiceturns) |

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

When a run ends early, `set_stopped(Some("Cancelled by you"))` says so on the card, open or closed. Working and waiting steps show as stopped and queued ones as not started. `set_stopped(None)` shows their states again.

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

## ToolWaterfall

`ToolWaterfall` uses each call’s start offset and parent to show which calls ran together and which child is waiting. A run step’s active duration alone cannot locate it on this clock. Blue bars have finished, a dot at the end marks running work and a cross marks failure. Use `push` for each `ToolSpan` and `under(parent_index)` to nest it. `set_wait` surfaces a known blocker. Call `update` when activity resumes. `set_error` marks a failed call and shows your short reason on its row. `set_stopped` ends a run early: finished calls keep their results, running ones show as stopped and pending ones as not started. Expand a call for its parent and exact timings.

```shot
name: widget-tool-waterfall
frame: window
alt: Nested calls share a time axis while the west ferry waits for departure times
```

```rust
use rusty_gui::prelude::*;

let mut calls = ToolWaterfall::new(vec![
    ToolSpan::new("Find route", 0, 900, ToolState::Running),
]);
let i = calls.push(ToolSpan::new("Ferry", 100, 800, ToolState::Running).under(0));
calls.set_wait(i, "Waiting for departure times");
assert_eq!(calls.elapsed_ms(), 900);
```

Tap a call or use Up, Down and Enter. List each parent before its children and keep each branch together. An invalid parent leaves a root call. Supply observed durations because the widget never runs a clock.

More than six calls are shown a page at a time, the newest first in view. The arrows move to earlier and later calls, and a page stays where it is while new calls arrive. When a call failed, **Failed** shows only the failures. Try `--widget tool-waterfall`.

## HandoffCard

`HandoffCard` lets a person take over paused work and hand it back. The avatar and name identify who handed it over. Set `with_progress` and `with_next` for the briefing. Consume `take_request()` once and call `resolve` with the result. On failure the task stays with its owner, the card says what could not be done above the button and the person can retry. The host controls ownership and permissions.

```shot
name: widget-human-handoff
frame: window
alt: A handover from Scout showing work done, a question and a Take over button
```

```rust
use rusty_gui::prelude::*;

let mut card = HandoffCard::new("Scout", "Pick a route")
    .with_progress("Checked the tide")
    .with_next("Call the west ferry");
assert!(!card.is_mine());
assert_eq!(card.take_request(), None);
```

Tap the action or use Tab and Enter. The card waits for a host reply. Resolve a lost connection with an error. Taking over never grants permission to run tools. Try `--widget human-handoff`.

## UsageStream

`UsageStream` shows where a run spent tokens and which turn cost the most. Append a `UsageTurn` with input and output counts, then call `set_price` when the charge arrives. Prices are millionths of a shared currency. `total_micros` remains absent until every price arrives. With no price at all the card says that the cost is unknown and counts tokens only. Expand any turn for the running subtotal.

```shot
name: widget-usage-stream
frame: window
alt: Four turns with paired input and output bars, the largest known charge and one missing price
```

```rust
use rusty_gui::prelude::*;

let mut usage = UsageStream::new(vec![]);
let index = usage.push(UsageTurn::new("Draft", 300, 80, None));
assert_eq!(usage.total_micros(), None);
usage.set_price(index, Some(4200));
assert_eq!(usage.total_micros(), Some(4200));
```

Tap a row or use Up, Down and Enter. The legend follows the bar order, input then output. Token counts use the platform language’s grouping character. Each event must use the same currency. The widget does no currency conversion. Try `--widget usage-stream`.

## VoiceTurns

`VoiceTurns` lines up both sides of a conversation and marks interruptions. Use `push` to append turns as they arrive. Select a turn to request replay from its start with `take_seek()`.

```shot
name: widget-voice-turns
frame: window
alt: Two aligned speaker tracks and a transcript with the moment the person interrupted
```

```rust
use rusty_gui::prelude::*;

let mut turns = VoiceTurns::new(vec![VoiceTurn::agent(0, 2200, "Take the east road")]);
turns.push(VoiceTurn::person(1800, 750, "Wait").interrupting());
assert_eq!(turns.take_seek(), None);
```

Tap a turn or use Up, Down and Enter. Times show minutes and seconds from the start. Hover, focus with the keyboard or hold a row to see milliseconds. Bind the hint to the host stack with `with_layers`. A reported interruption adds “Cut off” beside the preceding speaker’s time when the speaker changes. The host handles audio and identifies interruptions. Overlap alone may just be an acknowledgment. Try `--widget voice-turns`.

## Try it

Run `cargo run --example gallery -- --section agents` or `cargo run --example ai_workbench -- --widget revised-plan`. Add `--compact --light --snapshot plan.png` to the latter for a phone preview.
