# Characters and reactions

Eight widgets show what an agent is doing and what people think of it: a character that acts out ten states, the same character with a speech bubble, in a crew and on the edge of a text field, reactions to a message, a finished goal, and a meter for how sure or how busy an agent is.

Everything is drawn from vector parts in theme colors, so it is sharp at any size and follows the preset and appearance. Nothing depends on movement or color alone: each state has its own posture, its own sign and its own word.

```demo
route: characters
title: Characters and reactions
size: l
caption: The gallery section, running here. Pet the character, type to the one on the text field and drag the slider.
```

| You want to show | Use |
| --- | --- |
| What one agent is doing | [`Companion`](#companion) |
| What it says, with answers to choose from | [`CompanionBubble`](#companionbubble) |
| Several agents and what they pass on | [`CompanionCrew`](#companioncrew) |
| Company at a composer or a password field | [`CompanionPeek`](#companionpeek) |
| Reactions to a message | [`ReactionPicker`](#reactionpicker) and [`ReactionBurst`](#reactionburst) |
| A goal that was reached | [`Celebration`](#celebration) |
| How sure or how busy an agent is | [`MoodMeter`](#moodmeter) |

For a sober view of the same facts, use `StatusPill`, `AgentCard` or `ActivityRail`. The [widgets for AI models](ai-widgets.md) show the work itself.

## Companion

One agent as a character. Its species and colors follow from the name, like those of `AgentAvatar`, so the same agent looks the same everywhere. Its eyes follow the pointer, or a point you choose, and a press pets it.

```shot
name: widget-companion-states
frame: window
alt: The character Juniper in ten states: idle, listening, thinking, working, talking, waiting for you, happy, confused, sorry and asleep
caption: The ten states. The word beneath is the caption, which you can replace with `set_status` or turn off.
```

```video
name: companion
alt: A character is petted twice and little hearts rise. Then it thinks, works on a laptop and is happy
caption: Petting, then thinking, working and happy. One state blends into the next from the pose on screen.

name: companion-eyes
alt: Three characters whose eyes follow the pointer as it moves around them
caption: The eyes follow the pointer when it is near.
```

```rust
use rusty_gui::prelude::*;

let mut juniper = Companion::new("Juniper")
    .with_species(Species::Sprout)
    .with_size(CompanionSize::Lg)
    .with_state(CompanionState::Thinking);

// Later, when the agent reports back:
juniper.set_state(CompanionState::Happy);
juniper.set_status(Some("All tests pass"));

if juniper.take_petted() {
    juniper.set_status(Some("Thank you!"));
}
```

There are six species. Leave the choice to the name, or make it with `with_species`.

```shot
name: widget-companion-species
frame: window
alt: The six species: Sprout, Moth, Puff, Glimmer, Tuft and Pebble
```

- **States.** `CompanionState` is `Idle`, `Listening`, `Thinking`, `Working`, `Speaking`, `Waiting`, `Happy`, `Confused`, `Sorry` or `Asleep`. Listening, thinking, working and talking keep moving while they last, at no more than thirty frames a second. The others rest after twelve seconds and then ask for no frames. `set_level` moves the mouth with a voice. After `set_state` the caption and the value read out keep the old words until the new pose is complete; with reduced motion both change at once. This holds for `CompanionCrew` and `CompanionPeek` too.
- **Sizes.** `CompanionSize` is `Xs` (32 px, beside a line of text), `Sm` (48), `Md` (96) or `Lg` (160).
- **Events.** `take_petted()` is `true` once after a press. `with_interactive(false)` makes the character a picture outside the tab order.
- **Keyboard.** One tab stop. Enter or Space pets.
- **Assistive technology.** A button with the agent's name, whose value is the state or your status. Waiting, sorry, confused and happy are announced.

## CompanionBubble

A `Companion` that speaks. Words appear at a readable pace, the character talks along, and quick answers follow when the words are out. The bubble stands beside the character where there is room and above it where there is not.

The text is plain: links and markup do nothing. For formatted replies use `StreamingText`, and for a full conversation `Message`.

```shot
name: widget-companion-bubble
frame: window
alt: A cloud-shaped character asks whether to open the pull request. Below are the answers "Yes, open it" and "Show me first"
```

```video
name: companion-bubble
alt: The character thinks, a reply streams into its bubble, two answers appear and one is chosen
caption: A reply that streams in, then an answer.
```

```rust
use rusty_gui::prelude::*;

let mut talk = CompanionBubble::new(Companion::new("Wisp"));

// A whole sentence:
talk.say("All tests pass. Shall I open the pull request?");
talk.set_answers(["Yes, open it", "Show me first"]);

if let Some(answer) = talk.take_answer() {
    println!("chosen: {answer}");
}

// Or a reply that arrives in pieces:
talk.begin();
talk.push("The cache was cleared ");
talk.push("one step too early.");
talk.finish();
assert_eq!(talk.text(), "The cache was cleared one step too early.");
```

- **States.** The character thinks after `begin`, talks while words appear, and waits when there is an answer to give. Otherwise it returns to the state you set with `set_state`. `is_speaking()` tells whether words are still on their way.
- **Events.** `take_answer()` returns the chosen answer once. The others disappear with it.
- **Keyboard.** Tab moves through the character, the words when there are more than eight lines, and the answers. In the words, Up, Down, Page Up, Page Down, Home and End scroll. Left and Right move between answers, and Enter or Space chooses one.
- **Assistive technology.** Reads the reply as a whole when it is complete, not letter by letter.

## CompanionCrew

Several agents on one floor, each busy with its own work. `hand_off` sends a folder flying from one to another. Both watch it, the receiver is pleased, and a line beneath says who gave what to whom.

Use it for a handful of agents. For the order and state of every piece of work use [`HandoffGraph`](ai-widgets.md#handoffgraph), and for logs and controls `AgentRuns`.

```shot
name: widget-companion-crew
frame: window
alt: Three characters side by side with their names and what they do: Juniper plans, Marlow writes and Hazel tests. Juniper is selected
```

```video
name: companion-crew
alt: A folder flies from Juniper to Marlow, who throws up its arms, and later from Marlow to Hazel
caption: Two hand-offs. The line beneath names the giver, the thing and the receiver.
```

```rust
use rusty_gui::prelude::*;

let mut crew = CompanionCrew::new([
    CrewMember::new("plan", "Juniper").with_state(CompanionState::Working),
    CrewMember::new("write", "Marlow").with_status("Waiting for the plan"),
]);
crew.hand_off("plan", "write", "the test plan");
crew.set_state("write", CompanionState::Working, Some("Writing"));

while let Some(event) = crew.take_event() {
    match event {
        CrewEvent::Selected(id) => println!("selected {id}"),
        CrewEvent::Opened(id) => println!("open {id}"),
        CrewEvent::Arrived(item) => println!("{} has {}", item.to, item.what),
    }
}
```

- **States.** Every member has a `CompanionState` and, if you like, words of its own. `set_members` replaces the list; members that stay keep their pose. `hand_off` returns `false` when either agent is unknown. Several hand-offs follow one another.
- **Events.** `CrewEvent::Selected`, `Opened` (a second press, or Enter) and `Arrived`.
- **Keyboard.** One tab stop. The arrow keys, Home and End move the selection, a letter jumps to the next name that starts with it, and Enter or Space opens the selected agent.
- **Reduced motion.** A hand-off arrives at once, and the line reports it.

## CompanionPeek

Puts a character behind the upper edge of any widget, most often a composer. It watches the caret while somebody types and the pointer otherwise. For a secret, both hands go over its eyes.

The character is company, not a control. The widget below keeps its identifier, its focus and every event, and room for the head is always reserved, so nothing jumps.

```shot
name: widget-companion-peek
frame: window
alt: A character looks over the edge of a message field. On a password field it covers its eyes with both hands
```

```video
name: companion-peek
alt: The character watches the pointer, covers its eyes while a password is typed and looks up again afterwards
caption: Eyes covered for as long as the password field has the keyboard.
```

```rust
use rusty_gui::prelude::*;

let mut field = CompanionPeek::new("Wren", SecureInput::new("Password"));

// When the password field gets the keyboard, and again when it loses it:
field.set_eyes_covered(true);
field.set_eyes_covered(false);

// The widget below stays within reach.
let empty = field.child().value().is_empty();
field.child_mut().clear();
assert!(empty);
```

- **States.** Any `CompanionState` through `set_state`. `set_eyes_covered` covers the eyes, `set_ducked` hides the character behind the edge, and `with_position` places it from `0.0` to `1.0` along the edge.
- **Events.** None of its own. Pressing the character makes it duck for a moment. Ask the widget below for everything else.
- **Keyboard.** No tab stop.

## ReactionPicker

A bar of ten small drawn marks for a message, each with a name and a count. The name of the mark under the pointer or the keyboard stands beside the bar. Marks the reader chose carry a border and a bold count as well as a fill.

The marks are drawings from the library, so they look the same on every system.

```shot
name: widget-reactions
frame: window
alt: A message with a bar of ten marks beneath it, among them a heart, a thumb, a party popper with the count two, a light bulb and a check mark
```

```rust
use rusty_gui::prelude::*;

let mut bar = ReactionPicker::new(Reaction::COMMON)
    .with_count(Reaction::Cheer, 2, false)
    .with_count(Reaction::Agree, 1, true);

while let Some(change) = bar.take_change() {
    println!("{} added: {}", change.reaction.label(), change.added);
}
```

- **States.** `Reaction::ALL` has ten marks and `Reaction::COMMON` the six a small bar needs. `set_counts` replaces the counts once the server has answered.
- **Events.** `take_change()` returns the mark, whether it was added or taken back, and where it was, for a `ReactionBurst`.
- **Keyboard.** One tab stop. Left, Right, Home and End move along the bar, a letter jumps to the next mark whose name starts with it, and Enter or Space adds the mark or takes it back.

## ReactionBurst

Wraps any widget and plays a short flourish when somebody reacts. The mark rises from where it was put, and a few shapes that belong to it fly off and vanish. It lasts 0.9 seconds, never moves the layout and cannot be touched.

```video
name: reactions
alt: A heart, a party popper and a light bulb are chosen on the bar. Each mark rises over the message with small shapes around it
caption: The burst starts where the mark was pressed.
```

```rust
use rusty_gui::prelude::*;

let mut message = ReactionBurst::new(Notice::new("Marlow", "The map is online."));
let mut bar = ReactionPicker::new(Reaction::ALL);

while let Some(change) = bar.take_change() {
    if change.added {
        message.burst(change.reaction, change.at, 7);
    }
}
// Somebody else reacted. Their name is announced.
message.burst_from("Ada Lovelace", Reaction::Thanks, Point::new(120.0, 40.0), 8);
assert!(message.is_playing());
```

- **States.** `is_playing()` is `true` until the last flourish ends. The same seed always looks the same.
- **Events and keyboard.** None of its own. The wrapped widget keeps both.
- **Reduced motion.** The mark stands still at its place for the same time.
- **Assistive technology.** Announces the reaction, with the person's name from `burst_from`.

## Celebration

Marks a goal that was reached. A wreath closes around a check mark, or around the agent that did the work, while confetti flies out and comes to rest as a garland. It plays once, for a second and a half, and stays as the picture it ended with.

Keep it for things people waited for. A `Notice` or a `Badge` is enough for a saved file.

```shot
name: widget-celebration
frame: window
alt: Two finished celebrations with a wreath and confetti: one around a character with the title "Survey finished", one around a check mark with the title "Release is out" and a button
```

```video
name: celebration
alt: The wreath closes leaf by leaf around a cheering character while confetti flies out
```

```rust
use rusty_gui::prelude::*;

let mut done = Celebration::new("Release is out")
    .with_detail("All 214 checks passed")
    .with_agent("Hazel")
    .with_action("Open the notes");

if done.take_action() {
    println!("show the notes");
}
```

- **States.** Playing, then settled, which `is_settled()` tells. `settled()` starts at the finished picture, for a goal from yesterday, and `replay()` plays once more. `with_seed` arranges the confetti.
- **Events.** `take_action()` is `true` once after the optional button was pressed.
- **Keyboard.** The button is a tab stop. Enter or Space presses it.
- **Reduced motion.** The finished picture is there from the start.
- **Assistive technology.** Announces title and detail as one message.

## MoodMeter

A small face, a word and five steps for how sure or how busy an agent is. With reasons given, the row opens to show what raised the value and what lowered it.

Models are poor judges of themselves. Feed it a measured value where you have one. To show certainty word by word use [`TokenView`](ai-widgets.md#tokenview).

```shot
name: widget-mood-meter
frame: window
alt: Two open meters. The first reads Sure for confidence, with one reason for and one against. The second reads Overloaded for load, with a sweating face and two reasons
```

```rust
use rusty_gui::prelude::*;

let mut sure = MoodMeter::new(MoodScale::Confidence, 0.72).with_reasons([
    MoodReason::up("Three sources agree"),
    MoodReason::down("The newest one is from last spring"),
]);
assert_eq!(sure.word(), "Sure");
sure.set_value(0.9);

if let Some(open) = sure.take_toggled() {
    println!("reasons shown: {open}");
}
```

- **States.** `MoodScale::Confidence` goes from Guessing through Unsure, Fairly sure and Sure to Certain. `MoodScale::Load` goes from Free through Light, Busy and Stretched to Overloaded. Values are held to `0.0..=1.0`.
- **Events.** `take_toggled()` tells once that the reasons were opened or closed.
- **Keyboard.** With reasons, one tab stop. Enter or Space opens and closes the row, Right opens it and Left closes it.
- **Assistive technology.** Reads the word and the percentage.

### Unknown confidence

```shot
name: widget-confidence-gap
frame: window
alt: Unknown confidence with five empty steps and the reasons for uncertainty
```

```rust
use rusty_gui::prelude::*;

let mut meter = MoodMeter::unknown(MoodScale::Confidence)
    .with_reasons([MoodReason::down("Waiting for a second reading")]);
assert_eq!(meter.reading(), None);
meter.set_value(0.);
assert_eq!(meter.reading(), Some(0.));
meter.clear_reading();
```

Tap the row or press Enter to inspect reasons. Without reasons it is read only. Unknown has no spoken percentage. Use `reading()` when missing data matters because `value()` returns zero in both cases.

## See it in an example

```sh
cargo run --release --example companions
cargo run --release --example companions -- --view crew
cargo run --release --example gallery -- --section characters
```

`--view` takes `states`, `species`, `sizes`, `bubbles`, `crew`, `peek`, `mood`, `reactions` or `celebration`.
