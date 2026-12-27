# Widgets for AI models

Eleven widgets for people who work with models: compare answers, see where a model was unsure, fill in a prompt, look after what an agent remembers, follow its work and decide what it may do.

They display what your application gives them and report what the person did. None of them talks to a model. They have three things in common:

- Text from a model or a tool is untrusted. Invisible and reordering characters are made visible, and very long text is bounded.
- What the person did waits in a queue. Take it after each event with `take_event()`, or the method named below.
- Up and Down move through rows and buttons, Home and End jump to the ends, and Enter or Space presses. Tab reaches every control. Movement stops with reduced motion, and the picture still says the same.

```demo
route: workbench
title: Widgets for AI models
size: l
caption: The gallery section, running here. A script stands in for the model.
```

| You want to | Use |
| --- | --- |
| Compare two to four answers | [`ResponseCompare`](#responsecompare) |
| See how sure a model was of each word | [`TokenView`](#tokenview) |
| Fill in a prompt with gaps | [`PromptTemplate`](#prompttemplate) |
| See which memories shaped an answer and retry without one | [`MemoryList`](#memorylist) |
| Follow a picture being generated | [`ImageGeneration`](#imagegeneration) |
| Compare test scores of models | [`EvalBoard`](#evalboard) |
| See who gives work to whom and which delivery is missing | [`HandoffGraph`](#handoffgraph) |
| Replay what an agent did on a screen | [`ComputerSteps`](#computersteps) |
| See what a search found and what was used | [`RetrievalView`](#retrievalview) |
| Watch spending against a limit | [`CostMeter`](#costmeter) |
| Decide which tools an agent may use | [`ToolCatalog`](#toolcatalog) |

For live progress and revised plans, see [Agents at work](agents.md). For the conversation itself there are `Message`, `StreamingText`, `ToolCall`, `Confirmation` and `Composer`. To give agents a face, see [Characters and reactions](characters.md).

## ResponseCompare

Two to four answers to one question, side by side, or behind tabs where there is no room. Once every answer is complete, the passages that no other answer has are underlined and tinted. Time and cost are drawn to one scale.

To compare two versions of a file use `DiffView`.

```shot
name: widget-response-compare
frame: window
alt: Two answers with time and cost bars. Passages that only one answer has are underlined
```

```video
name: response-compare
alt: The second answer is written word by word. When it is complete the differences are marked and the first answer is preferred
caption: Streaming, then the differences, then a vote.
```

```rust
use rusty_gui::prelude::*;

let mut compare = ResponseCompare::new(vec![
    ComparedAnswer::new("a", "Swift").with_text("Use a lock.").with_duration_ms(900),
    ComparedAnswer::new("b", "Atlas").with_state(AnswerState::Waiting),
])
.with_prompt("How do I stop two refreshes at once?");

compare.push_text("b", "Use a ");
compare.push_text("b", "queue.");
compare.set_state("b", AnswerState::Done);
compare.set_usage("b", 2400, 0.004);
assert_eq!(compare.differences("b"), ["queue"]);

while let Some(event) = compare.take_event() {
    match event {
        CompareEvent::Voted(vote) => println!("{vote:?}"),
        CompareEvent::Stop(id) => compare.set_state(&id, AnswerState::Stopped),
        CompareEvent::Retry(id) => compare.set_state(&id, AnswerState::Waiting),
    }
}
```

- **States.** Each answer is `Waiting`, `Writing`, `Done`, `Stopped` or `Failed` with a reason. `with_blind(true)` hides the model names until the person has voted. An answer that starts again takes its vote back.
- **Reading back.** `text(id)` is everything an answer has said so far, and `differences(id)` the passages only it has.
- **Events.** `CompareEvent::Voted` with `AnswerVote::{Answer, Tie, Neither}`, or `None` when the vote was taken back, `Stop` and `Retry`.
- **Keyboard.** Where answers are behind tabs, Left and Right change the tab.

## TokenView

A model's text where every token shows how likely it was. Certain tokens stay plain. The less certain a token was, the thicker its underline. The strip on top shows the whole text at once, and the panel below lists what the model could have written instead.

For one value per answer use [`MoodMeter`](characters.md#moodmeter).

```shot
name: widget-token-view
frame: window
alt: A sentence with uncertain words underlined, a strip of bars above it and the alternatives of the selected token below
```

```rust
use rusty_gui::prelude::*;

let mut view = TokenView::new(vec![
    ScoredToken::new("Use a", 0.98),
    ScoredToken::new(" lock", 0.41)
        .with_alternatives([(" queue", 0.33), (" flag", 0.1)]),
])
.with_branching(true);
view.push_token(ScoredToken::new(".", 0.97));

// The first uncertain token is selected.
assert_eq!(view.current(), Some(1));

if let Some(TokenEvent::Branch { token, text }) = view.take_event() {
    println!("continue after token {token} with {text}");
}
```

- **States.** Tokens below 60 % count as uncertain. The current token is the selected one, or the first uncertain one. Pointing at a token previews it.
- **Events.** With `with_branching(true)`, picking an alternative sends `TokenEvent::Branch`.
- **Keyboard.** In the text, Left and Right go token by token, Up and Down line by line, Home and End to the ends. "Next uncertain" goes from one doubtful word to the next.

## PromptTemplate

A prompt with gaps that are filled in where they stand in the sentence. Write a gap as `{{name}}`. The prompt is handed over only when every value is acceptable.

Values are inserted as they are. Braces in a value never become another gap. For an open question use `Composer` or `PromptInput`.

```shot
name: widget-prompt-template
frame: window
alt: A prompt with four gaps in the sentence. Three are filled in, the topic is still empty, and the choices for the tone stand below
```

```rust
use rusty_gui::prelude::*;

let mut prompt = PromptTemplate::new("Translate {{text}} into {{language}}.")
    .with_variable(PromptVariable::new("text").with_max_chars(200))
    .with_variable(PromptVariable::new("language").with_choices(["Dutch", "Thai"]));

prompt.set_value("text", "good morning");
assert_eq!(prompt.rendered(), None);

prompt.set_value("language", "Thai");
assert_eq!(prompt.rendered().as_deref(), Some("Translate good morning into Thai."));

if let Some(text) = prompt.take_submitted() {
    println!("send {text}");
}
```

- **States.** A variable takes text, a whole number in a range (`with_number`) or one of a few options (`with_choices`), and is required unless you call `optional()`. `problem(name)` says in words what is wrong. A name used twice is edited once and repeated.
- **Events.** `take_changed()` after a value changed, `take_submitted()` with the finished prompt.
- **Keyboard.** Tab and Enter go from gap to gap and end at the button. In a choice, Up and Down change the option. Command+Enter or Ctrl+Enter uses the prompt from anywhere.

## MemoryList

Everything an agent remembers, with where it comes from, a search, and the means to pin, correct and forget. Forgetting can be undone for eight seconds. The clock stands still while the pointer or the keyboard is on the row.

```shot
name: widget-memory-list
frame: window
alt: Four memories with their source and age below a search field. One is pinned
```

```video
name: memory-list
alt: A memory is opened and forgotten. A line shrinks while the time to undo runs, and Undo brings the memory back
caption: Forgetting, the time to undo it, and undoing it.
```

```rust
use rusty_gui::prelude::*;

let mut memories = MemoryList::new(vec![
    MemoryEntry::new("tone", "Prefers short answers")
        .with_source("You said so")
        .with_age("3 weeks ago")
        .with_pinned(true),
    MemoryEntry::new("food", "Does not eat shellfish").with_source("Chat about dinner"),
]);
memories.forget("food");
assert_eq!(memories.take_event(), None);

// Before the list is closed, finish what still waits to be undone.
memories.settle();
assert_eq!(memories.take_event(), Some(MemoryEvent::Forgotten("food".into())));
```

- **States.** A row opens to the words it was learned from. An open row can be edited or forgotten. An edit cannot leave a memory empty.
- **Events.** `MemoryEvent::Pinned`, `Edited` with the new text, and `Forgotten`, which is sent when the time to undo has passed and never before.
- **Keyboard.** Enter opens a row. While editing, Enter saves and Escape keeps the old text. In the search, Escape clears it.

### Try an answer without one memory

A route skips the ridge. Open **Avoid steep paths** to see when you asked for level ground. If that preference only applied to an earlier trip, choose **Try without this**. The next request leaves it out once. The saved preference stays available.

```shot
name: widget-answer-memory
frame: window
alt: A route suggestion with two memories used, the original request for level ground and a button to retry without that preference
```

```rust
use rusty_gui::prelude::*;

let mut list = MemoryList::new(vec![
    MemoryEntry::new("slope", "Avoid steep paths"),
    MemoryEntry::new("water", "Prefer walks by the water"),
]).with_answer("Stay on the towpath.", ["slope", "water"]);

if let Some(omit) = list.take_retry_without() {
    // The application supplies a new answer using only the remaining memories.
    if omit == "slope" {
        list.set_answer("Return along the river after the climb.", ["water"]);
    } else {
        list.set_answer("Take the level meadow path.", ["slope"]);
    }
}
```

Tap a row or use Tab and Enter to open it, then activate **Try without this**. After the retry, **Without** names the omitted memory. **Put back** restores the preceding answer locally while that memory is still available and unchanged. It keeps one previous answer. Tap the segmented control or press Left and Right to switch between **Used here** and **All**. The full list supports search, edits and forgetting. A retry emits no deletion event. Call `retry_failed` if the request fails so the person can try again.

Supply the memories as they were when the answer was made and the IDs the app recorded. The list cannot infer which facts mattered. It counts missing or changed entries without attributing new text to the old answer. Try `--widget answer-memory`.

## ImageGeneration

A picture on its way: a field of tiles that fills with the progress, then the picture going from coarse to sharp, then its variants to choose from. The number of filled tiles is the progress, so a still image tells it too.

To show a finished picture alone use `Image`.

```shot
name: widget-image-generation
frame: window
alt: A finished picture of a lighthouse at dusk with four variants, the prompt and the buttons Use this picture, More like this and Try again
```

```video
name: image-generation
alt: Tiles fill while a picture is drawn, the lighthouse appears coarse and becomes sharp, and another variant is chosen
caption: Thirty steps, the reveal and another variant.
```

```rust
use rusty_gui::{prelude::*, scene::ImageData};
use std::sync::Arc;

let mut image = ImageGeneration::new("A lighthouse at dusk")
    .with_aspect(1.6)
    .with_steps(30);
image.set_state(ImageGenerationState::Drawing(0.0));
image.set_progress(0.4);

// The pixels your model sent, as RGBA.
if let Some(pixels) = ImageData::new(2, 2, vec![200; 16]) {
    image.finish(vec![Arc::new(pixels)]);
}
assert_eq!(image.state(), &ImageGenerationState::Done);

while let Some(event) = image.take_event() {
    println!("{event:?}");
}
```

- **States.** `Waiting`, `Drawing` with the finished share, `Done`, `Stopped` or `Failed` with a reason. `set_preview` shows a rough picture the model sent early, and `with_pictures` starts with finished ones from the history. Up to eight variants are shown.
- **Events.** `ImageGenerationEvent::Stop`, `Retry`, `Selected`, `Use` and `MoreLike`, the last three with the index of the variant.
- **Keyboard.** On the variants, the arrow keys, Home and End choose one.

## EvalBoard

Test cases by models. Every score is drawn with the range it is likely in and a tick where the earlier version stood. Only a difference larger than that range counts as better or as a regression.

For the outcome of ordinary software tests use `TestResults`.

```shot
name: widget-eval-board
frame: window
alt: Five test cases in two groups with scores for two models. One case is open and shows the question and both answers. One score has fallen by 23 points
```

```rust
use rusty_gui::prelude::*;

let mut board = EvalBoard::new(["Atlas 4", "Swift 3"]).with_cases(vec![
    EvalCase::new("refund", "Refund after 30 days")
        .with_group("Billing")
        .with_question("I bought it 40 days ago. Can I return it?")
        .with_scores([
            EvalScore::new(0.92).with_interval(0.86, 0.96).with_baseline(0.90),
            EvalScore::new(0.61).with_interval(0.50, 0.70).with_baseline(0.84),
        ]),
]);
assert_eq!(board.regressions(), 1);

// Scores may arrive one by one.
board.set_score("refund", 1, EvalScore::new(0.88));

while let Some(event) = board.take_event() {
    match event {
        EvalEvent::Opened(case) => println!("load {case}"),
        EvalEvent::OpenRun { case, model } => println!("show run {case} of model {model}"),
    }
}
```

- **States.** `EvalScore::running()` marks a score still to come. "Only regressions" hides the rest. Pressing a model's name sorts by its scores, a second press reverses the order, and a third restores it.
- **Events.** `EvalEvent::Opened`, a good moment to load the question and answers, and `OpenRun`.
- **Keyboard.** Up and Down walk the cases, Enter opens one.

## HandoffGraph

Agents as a graph, with the work moving between them. Work goes from left to right, and what an agent sends back returns below. A parcel travels along a connection while work is on its way, a dashed line waits, and a cross on a line marks work that was returned.

Where there is no room for columns, the agents form a list with the same connections in its margin. For a few agents and a lighter tone use [`CompanionCrew`](characters.md#companioncrew).

```shot
name: widget-handoff-graph
frame: window
alt: Four agents in a graph. The planner has handed work to a builder and a writer, and a patch is on its way to the reviewer
```

```video
name: handoff-graph
alt: A parcel travels from the builder to the reviewer, a missing test goes back below, and the reviewer approves
caption: A patch, one missing test sent back, and the approval.
```

```rust
use rusty_gui::prelude::*;

let mut graph = HandoffGraph::new(
    vec![
        HandoffAgent::new("plan", "Planner"),
        HandoffAgent::new("build", "Builder"),
    ],
    vec![Handoff::new("plan", "build", "Endpoint plan")],
);
graph.set_agent("build", ActivityState::Working, "Adds the endpoint");
graph.set_handoff_state("plan", "build", HandoffState::Accepted);
graph.push_agent(HandoffAgent::new("review", "Reviewer"));
graph.push_handoff(Handoff::new("build", "review", "Patch"));

if let Some(id) = graph.take_opened() {
    println!("show {id}");
}
```

- **States.** An agent has an `ActivityState` and a few words about its task. A handoff is `Waiting`, `Passing`, `Accepted` or `Returned`. Selecting an agent brings out its connections and lists what it got and gave.
- **Events.** `take_opened()` returns the agent the person asked to see.
- **Keyboard.** The arrow keys go to the nearest agent in that direction and select it. Enter opens it.

### When several agents contribute to one task

The editor needs both legs of a journey. The graph names the first missing delivery, even when the sender has yet to report a handoff. Select **Inspect Ferries** to see what the agent is working on and what it has exchanged.

```shot
name: widget-agent-join
frame: window
alt: The editor has the road route and still needs a timetable from Ferries
```

```rust
use rusty_gui::prelude::*;

let mut graph = HandoffGraph::new(
    vec![
        HandoffAgent::new("land", "Roads"),
        HandoffAgent::new("sea", "Ferries"),
        HandoffAgent::new("join", "Editor"),
    ],
    vec![
        Handoff::new("land", "join", "Route").with_state(HandoffState::Accepted),
        Handoff::new("sea", "join", "Timetable").with_state(HandoffState::Waiting),
    ],
).with_join("join", ["land", "sea"]);
graph.set_handoff_state("sea", "join", HandoffState::Accepted);
```

Tap Inspect or press Tab and Enter to select the contributor. Enter again requests their page. Each distinct contributor counts once. The newest retained handoff to the recipient must be accepted. Missing records stay outstanding. The graph displays up to 48 agents and keeps the last 400 handoffs. The host decides when work can continue. Try `--widget agent-join`.

## ComputerSteps

What an agent did on a screen: the screenshot with the marked click, the action in words, and a film strip to walk or play through. While the agent runs, the newest step is followed until the person looks back.

To watch and steer the screen live use `DesktopView` with `ControlBar`.

```shot
name: widget-computer-steps
frame: window
alt: A screenshot of an order page, the words Looked at the screen, a strip of seven steps and the controls to walk through them
```

```video
name: computer-steps
alt: Seven steps play one after another. A pointer glides to each click and a ring marks it
caption: Playing the steps of a refund.
```

```rust
use rusty_gui::prelude::*;

let mut steps = ComputerSteps::new(vec![])
    .with_title("Refund an order")
    .with_running(true);
steps.push(ComputerStep::new(StepAction::Open("shop.example.com".into())));
steps.push(
    ComputerStep::new(StepAction::Click("Orders".into()))
        .at(0.63, 0.05)
        .with_note("The order is listed there."),
);
steps.push(ComputerStep::new(StepAction::TypeHidden));
assert_eq!(steps.current(), Some(2));

if steps.take_event() == Some(ComputerStepsEvent::Stop) {
    steps.set_running(false);
}
```

- **States.** `StepAction` is `Look`, `Open`, `Click`, `Type`, `TypeHidden`, `Press` or `Scroll`. Use `TypeHidden` for passwords. `with_image` adds the screenshot, `at` the place as a share of it, and `with_failed` the reason a step failed. `play()` and `pause()` run the strip.
- **Events.** `ComputerStepsEvent::Stop` from the button that is there while the agent runs, and `Selected` with the step.
- **Keyboard.** Left and Right walk the steps from anywhere in the widget, Home and End go to the first and the last.

## RetrievalView

What a search over documents found, and what became of it. The picture on top has one column per passage, sorted and sized by score. Solid ones are in the answer, outlined ones were read, and short stubs were only found.

To list only the sources of an answer use `Sources` and `InlineCitation`.

```shot
name: widget-retrieval-view
frame: window
alt: Columns for 24 passages, three of them used. Below are the used passages with their source, score and the matching words marked
```

```rust
use rusty_gui::prelude::*;

let mut view = RetrievalView::new(
    "How long does a refund take?",
    vec![
        Passage::new("p1", "Refund policy", "A refund is paid within five days.")
            .with_place("Section 2")
            .with_score(0.91)
            .with_use(PassageUse::Used(1)),
        Passage::new("p2", "Refund policy, 2023", "A refund is paid within ten days.")
            .with_score(0.88)
            .with_use(PassageUse::Read)
            .with_reason("A newer version was found."),
    ],
);
while let Some(event) = view.take_event() {
    match event {
        RetrievalEvent::Open(id) => println!("show {id} in its source"),
        RetrievalEvent::Exclude(id, out) => println!("{id} left out: {out}"),
    }
}
```

- **States.** A passage was `Found`, `Read` or `Used` under a number. `set_searching(true)` says that results may still arrive through `push`. The filter narrows the list to what was used or widens it to everything.
- **Events.** `RetrievalEvent::Open` and `Exclude`.
- **Keyboard.** Up and Down walk the passages. Enter opens one and shows its reason and actions.

### Evidence for one sentence

```shot
name: widget-sentence-trail
frame: window
alt: Evidence 1 shows the cited shore log alongside a sentence about twelve nests
```

```rust
use rusty_gui::prelude::*;

let trail = RetrievalView::new("Nests", vec![
    Passage::new("a", "Shore log", "We counted twelve nests.")
        .with_use(PassageUse::Used(1)),
]).with_claim("There were twelve nests. [1]", [1]);
assert_eq!(trail.visible_ids(), ["a"]);
```

Tap Evidence to return from Used to the cited passages, or Tab to it and press Enter. The count tracks exact citation numbers supplied by your app. A citation shows attribution. Check the passage itself for support.

## CostMeter

Spending in a period against its limit. From the last known day on, the line continues dashed at the pace of the last seven days, inside a band that widens with how uneven those days were. A sentence says the outcome and the date.

For the tokens in a conversation use `ContextUsage`.

```shot
name: widget-cost-meter
frame: window
alt: A line of spending in June that will pass the limit of 75 dollars on June 25, the share of each model, a switch to stop at the limit and a button to change it
```

```rust
use rusty_gui::prelude::*;

let mut meter = CostMeter::new("Spend in June", 100.0)
    .with_days(vec![4.0, 6.0, 5.0], 30)
    .with_part("Atlas Large", 12.5)
    .with_part("Search", 2.5);
assert_eq!(meter.spent(), 15.0);
assert!(matches!(meter.outlook(), CostOutlook::WillPass { in_days: 17, .. }));

while let Some(event) = meter.take_event() {
    match event {
        CostEvent::ChangeLimit => meter.set_limit(200.0),
        CostEvent::StopAtLimit(stop) => println!("stop at the limit: {stop}"),
    }
}
```

- **States.** `outlook()` is `Unknown`, `OnTrack`, `WillPass` or `Over`. A limit of 0 means there is none. `with_currency` changes the sign, and `with_day_labels` names the days.
- **Events.** `CostEvent::ChangeLimit` and `StopAtLimit`. The widget only shows the choice. Your application has to stop the work.
- **Keyboard.** On the chart, Left and Right read it day by day, Home and End go to the first and the last day. The pointer can drag along it.

## ToolCatalog

Tools by group, each with allow, ask first or block. Every row says the worst the tool can do, as judged by your application and not by the tool. A tool that changed since the person decided is marked until they decide again, because a server can swap what a trusted name does.

To ask about one action at the moment it happens use `Confirmation`.

```shot
name: widget-tool-catalog
frame: window
alt: Tools in the groups Files and Web, each with what it can do and three options. One is locked by the organization and one has changed since it was allowed
```

```rust
use rusty_gui::prelude::*;

let mut tools = ToolCatalog::new(vec![
    CatalogTool::new("read", "Files", "Read file")
        .with_about("Reads a file of this project.")
        .with_permission(ToolPermission::Allow),
    CatalogTool::new("delete", "Files", "Delete file")
        .with_effect(ToolEffect::Destroys)
        .with_permission(ToolPermission::Block)
        .with_locked("Set by your organization"),
    CatalogTool::new("page", "Web", "Open page").with_effect(ToolEffect::Sends),
]);
// A tool asks until somebody decides otherwise.
assert_eq!(tools.permission("page"), Some(ToolPermission::Ask));

while let Some(event) = tools.take_event() {
    match event {
        ToolCatalogEvent::Changed(id, to) => println!("{id}: {to:?}"),
        ToolCatalogEvent::GroupChanged(group, to) => println!("all of {group}: {to:?}"),
    }
}
```

- **States.** `ToolPermission` is `Allow`, `Ask` or `Block`. `ToolEffect` is `Reads`, `Changes`, `Sends` or `Destroys`. `with_locked` keeps the person from changing a permission and says why, and `with_changed(true)` marks a tool whose description is no longer the one they allowed.
- **Events.** `ToolCatalogEvent::Changed` and `GroupChanged`. The widget records the decision. Your application has to enforce it.
- **Keyboard.** Up and Down go from tool to tool. Left and Right move through the options without granting anything, and Enter or Space picks one. On a group's name Left folds and Right unfolds it. In the search, Escape clears it.

## See it in an example

```sh
cargo run --release --example ai_workbench
cargo run --release --example ai_workbench -- --widget handoff-graph
cargo run --release --example gallery -- --section workbench
```

`--widget` takes any of the names above in lowercase with hyphens. [`examples/gallery/workbench.rs`](../../examples/gallery/workbench.rs) shows how each one is fed.
