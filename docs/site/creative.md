# Creative tools

Twelve tools for making things: cut a film, mix its sound, write a tune, develop a photo, draw, plan a flow of steps, move something along a curve, make a sticker, and turn a pot on a wheel. They work on a phone and on a desktop, by finger, mouse, pen, keyboard and screen reader, and in light and dark.

Each one holds the work and lets a person change it. It opens no files, decodes nothing and plays nothing, so it goes with whatever you use for that. What a person did is taken with a `take_…` method after an event, and undo and redo are built in. No tool has a limit of its own: an hour of film and a thousand notes stay smooth, since only what is in view is drawn.

```demo
route: craft
title: Creative tools
size: l
caption: Press the clay to make a neck, choose a glaze, paint a band and fire it. Below: cut a clip at the line, mute the guitar, draw on the whale.
```

| You want | Use |
| --- | --- |
| To cut film, titles and sound | [`VideoTimeline`](#videotimeline) |
| A fader and a meter for each track | [`MixerDesk`](#mixerdesk) |
| To write notes | [`PianoRoll`](#pianoroll) |
| To crop a photo and compare it | [`PhotoStage`](#photostage) |
| Light, contrast and warmth | [`AdjustStrip`](#adjuststrip-and-photolook) and `PhotoLook` |
| To see what is too dark or too bright | [`ToneHistogram`](#tonehistogram) |
| To tint shadows and highlights | [`GradingWheels`](#gradingwheels) |
| Values that change over time | [`CurveEditor`](#curveeditor) |
| Steps with lines between them | [`NodeFlow`](#nodeflow) |
| To draw on layers with a pen | [`SketchPad`](#sketchpad) |
| A sticker or a badge | [`StickerMaker`](#stickermaker) |
| Clay | [`PotteryWheel`](#potterywheel) |

A drum machine is there already as [`DrumPads`](glance-free.md), a diagram with text as [`DiagramEditor`](files-and-media.md), and a color as `ColorPicker`.

## A film studio from these tools

Seven of the tools share one film here. The wheels and dials color the picture at the line, the sticker flies along its curves, and the meters show the sound of the clips. The app has about 500 lines and draws only the preview itself.

```demo
route: film
title: Film studio
size: l
caption: Press Play, move a clip, change the sticker, or pull a key of its way. On a phone the tools take turns below the preview.
```

[`examples/gallery/craft/film.rs`](../../examples/gallery/craft/film.rs) has all of it. Start it with `cargo run --release --example craft -- --widget film-studio`.

## VideoTimeline

Film, sound and titles on tracks along a line of time. Clips move, get trimmed at their ends and are cut at the line. They show small pictures or the wave of their sound.

```shot
name: widget-video-timeline
frame: window
alt: A timeline with two titles, four clips of film with small pictures, music and two sounds. The clip Over the bridge is chosen, and a line stands at second seven
```

```rust
use rusty_gui::{TimelineChange, TimelineClip, TimelineTrack, TrackKind, VideoTimeline};

let mut film = VideoTimeline::new([
    TimelineTrack::new("Film", TrackKind::Picture, [
        // Six seconds that begin two seconds into a recording of twenty.
        TimelineClip::new("a", "Harbor", 0., 6.).with_source(2., 20.),
        TimelineClip::new("b", "Mill", 6., 5.).with_source(0., 12.),
    ]),
    TimelineTrack::new("Music", TrackKind::Sound, [
        TimelineClip::new("m", "Low Tide", 0., 11.).with_peaks(vec![0.2, 0.8, 0.5]),
    ]),
]);
film.set_position(7.5); // from your player, while it runs

while let Some(change) = film.take_change() {
    match change {
        TimelineChange::Sought(second) => println!("show {second}"),
        TimelineChange::Edited => println!("save the film"),
        TimelineChange::Chosen(_) => {}
    }
}
if let Some(clip) = film.tracks()[0].clip_at(film.position()) {
    // Which recording, and where in it.
    println!("{} at {:?}", clip.origin(), clip.source_at(film.position()));
}
```

- **Pictures** come when they are needed: `missing_pictures` names the clips in view that have none, and `set_pictures` hands them in. For the wave, [`media::peaks`](files-and-media.md) gives the numbers.
- **Ends are honest.** A clip gets no longer than its recording and never covers its neighbor. Moving clips catch on others, on the start and on the line. `with_snapping(false)` turns that off.
- **On a phone** two fingers zoom, a finger on the ruler moves the line, and a finger anywhere else scrolls.
- **Keyboard.** The arrow keys go from clip to clip. Shift and an arrow move the clip, Alt and an arrow change its end, S cuts, and Delete removes.

## MixerDesk

A strip for each track with a fader, a meter, left and right, mute and solo. The main strip stays beside them while the others scroll sideways.

```shot
name: widget-mixer-desk
frame: window
alt: A mixing desk with seven channels and their meters. The choir is muted
```

```rust
use rusty_gui::{MixerChannel, MixerDesk};

let mut desk = MixerDesk::new([
    MixerChannel::new("Voice").with_level(-2.),
    MixerChannel::new("Piano").with_level(-6.5).with_pan(-0.35),
]);
if desk.take_change().is_some() {
    // What your player multiplies the left and right sound of a track with.
    let [left, right] = desk.gains(1);
    println!("piano: {left} {right}");
}
// What it measured, for each track and then for all of it.
desk.set_levels(&[[0.4, 0.4], [0.2, 0.1], [0.5, 0.45]]);
```

- `gains` counts the fader, left and right, mute, solo and the main fader.
- A light stays on when a track was too loud, until it is pressed.
- A double press puts a fader or a dial back to its rest.

## PianoRoll

Notes on a grid of keys and time. A tap writes a note, a pull moves it, its end makes it longer, and the bars below say how hard it is struck.

```shot
name: widget-piano-roll
frame: window
alt: Four bars of notes beside the keys of a piano, with the strength of each note below
```

```rust
use rusty_gui::{PianoRoll, RollChange, RollNote};

let mut roll = PianoRoll::new([
    RollNote::new(60, 0., 1.),
    RollNote::new(64, 1., 1.).with_strength(0.9),
])
.with_length(16.)
.with_scale(0, [0, 2, 4, 5, 7, 9, 11]) // C major: the other keys are paler
.with_tempo(96.);

for note in roll.take_started() {
    println!("play {} for {} beats", note.pitch, note.length);
}
if let Some(RollChange::Heard(key, strength)) = roll.take_change() {
    println!("a person tried {key} at {strength}");
}
```

- **Time.** The roll counts beats by itself while it plays. With a player of your own, leave it paused and give it `set_position`.
- **Several at once.** Shift and a press add a note to the chosen ones, and Command or Ctrl with A takes all. Two quick presses take a note away.
- **Keyboard.** The arrow keys go to the next note in that direction. Shift moves the note, and Alt changes its length and strength.

## PhotoStage

A photo to work on: a frame to crop it, a ruler to put the horizon straight, turning and mirroring, and a line between before and after.

```shot
name: widget-photo-crop
frame: window
alt: A photo of a red train on a bridge, turned a little, with a crop frame, and a ruler for the angle below
```

```rust
use rusty_gui::scene::ImageData;
use rusty_gui::{Color, PhotoLook, PhotoMode, PhotoSetting, PhotoStage};
use std::sync::Arc;

let photo = Arc::new(ImageData::from_solid(1200, 800, Color::rgb(120, 90, 60)));
let mut stage = PhotoStage::new(photo);
stage.set_look(PhotoLook::default().with(PhotoSetting::Warmth, 0.3));
stage.set_mode(PhotoMode::Compare);

// The finished photo, for a file or to send. The one you gave stays as it was.
let done = stage.result(Some(2000));
println!("{} × {}", done.width(), done.height());
```

The frame never shows an empty corner: when the photo turns, it moves closer by as much as it must. `crop` is a small value to keep beside the photo, so that a person can go on another day.

## AdjustStrip and PhotoLook

The dials of a photo app and one fine ruler for the chosen dial, for one thumb. `PhotoLook` is the filter behind it and works without any widget.

```shot
name: widget-adjust-strip
frame: window
alt: Nine round dials from exposure to vignette. Warmth is chosen, and the ruler below stands at 36
```

```rust
use rusty_gui::{AdjustStrip, Adjustment, PhotoLook, PhotoSetting, PhotoStage};
use rusty_gui::scene::ImageData;
use rusty_gui::Color;

let mut strip = AdjustStrip::photo(&PhotoLook::default());
if strip.take_change().is_some() {
    let look: PhotoLook = strip.photo_look();
    println!("exposure {}", look.get(PhotoSetting::Exposure));
}
// A filter for a hundred pictures, without a window.
let warm = PhotoLook::default()
    .with(PhotoSetting::Warmth, 0.4)
    .with(PhotoSetting::Fade, 0.2);
let picture = warm.apply(&ImageData::from_solid(64, 64, Color::rgb(90, 110, 130)));

// Dials of your own.
let sound = AdjustStrip::new([Adjustment::new("Bass"), Adjustment::new("Treble")]);
```

## ToneHistogram

How the light of a picture is spread, from black on the left to white on the right. A corner lights up when a part of the picture is lost in black or white.

```shot
name: widget-tone-histogram
frame: window
alt: Red, green, blue and gray hills over a field from dark to bright
```

```rust
use rusty_gui::scene::ImageData;
use rusty_gui::{Color, ToneHistogram};

let mut tones = ToneHistogram::new(&ImageData::from_solid(8, 8, Color::BLACK));
let [black, white] = tones.lost();
println!("{:.0} % is black", black * 100.);
tones.set_picture(&ImageData::from_solid(8, 8, Color::rgb(90, 90, 90)));
```

## GradingWheels

Three wheels that tint the dark, the middle and the bright parts, each with a slider for its light. This is how films get their look. On a phone one wheel shows at a time.

```shot
name: widget-grading-wheels
frame: window
alt: Three color wheels. The shadows are pulled towards blue and the highlights towards orange
```

```rust
use rusty_gui::{Grade, GradeTone, GradingWheels, PhotoLook};

let mut wheels = GradingWheels::new(Grade {
    shadows: GradeTone::new(214., 0.4),
    lights: GradeTone::new(38., 0.35),
    ..Grade::default()
});
if let Some(grade) = wheels.take_change() {
    let look = PhotoLook::default().with_grade(grade);
    println!("{look:?}");
}
```

A double press puts a wheel back. The arrow keys move the mark.

## CurveEditor

Values that change over time: keys to pull, handles that bend the way between them, and five ready shapes.

```shot
name: widget-curve-editor
frame: window
alt: Three curves over six seconds. The one called Across is chosen, with four keys and the handles of the second
```

```rust
use rusty_gui::{CurveEditor, CurveKey, CurveShape, CurveTrack};

let mut curves = CurveEditor::new(6., [
    CurveTrack::new("Height", [
        CurveKey::new(0., 0.),
        CurveKey::new(2., 80.),
        CurveKey::new(6., 20.).with_shape(CurveShape::Hold),
    ])
    .with_range(0., 100.),
])
.with_grid(0.1);

// The same curve moves whatever you draw.
let height = curves.sample(0, 1.5);
println!("{height}");
curves.set_position(1.5);
```

Shift and the left or right arrow move a key in time, up and down change its value, and Delete removes it.

## NodeFlow

Steps as boxes with lines between them, for automations, conversations or how data goes from one place to another. Pull from an output to an input, or press one and then the other.

```shot
name: widget-node-flow
frame: window
alt: A new order goes to In stock, from there to Pack it or Order more, and both end at Write to them
```

```rust
use rusty_gui::{FlowChange, FlowNode, FlowWire, IconName, NodeFlow, Point};

let mut flow = NodeFlow::new([
    FlowNode::new("order", "New order", Point::new(0., 0.))
        .with_icon(IconName::Inbox)
        .with_inputs::<&str>([]) // a beginning
        .with_outputs(["Order"]),
    FlowNode::new("stock", "In stock?", Point::new(260., 0.)).with_outputs(["Yes", "No"]),
])
.with_wires([FlowWire::new("order", "stock")]);

flow.set_running(true); // dots go along the lines
if flow.take_change() == Some(FlowChange::Edited) {
    println!("{} steps, {} lines", flow.nodes().len(), flow.wires().len());
}
```

- An input takes one line, and a line that would run in a circle is refused. `with_circles(true)` allows it.
- **Keyboard.** The arrow keys go to the next box in that direction, Shift and an arrow move it, and Delete removes it with its lines.
- The star button puts all steps in order from left to right.
- In a page that scrolls, add `with_page_scrolling(true)`. One finger then scrolls the page, and two move the flow.

## SketchPad

Paper with ink, a pencil, a marker, an eraser and layers.

```shot
name: widget-sketch-pad
frame: window
alt: A drawing of a whale on two layers, with brushes, colors and a slider for the width above
```

```rust
use rusty_gui::{Color, Point, SketchBrush, SketchPad, SketchStroke};

let mut pad = SketchPad::new(800., 560.).with_open_layers(true);
pad.draw(SketchStroke {
    brush: SketchBrush::Pen,
    color: Color::BLACK,
    size: 8.,
    points: vec![(Point::new(40., 40.), Some(0.2)), (Point::new(300., 200.), Some(0.9))],
});
if pad.take_change() {
    let picture = pad.picture(2.);
    println!("{} pixels wide", picture.width());
}
```

- **A pen that presses.** Ink gets wider the harder a pen presses, in the browser, on a Mac, an iPad and Android. Windows and Linux do not report it yet. There, and with a finger, the speed of the hand decides.
- **Fingers.** One draws, two move and zoom the paper.
- **Keyboard.** The arrow keys move the pen over the paper, and Space puts it down or lifts it.
- **Lines stay lines.** `layers` has every stroke with its points, so a drawing can be kept small and come back as it was.

Any widget of your own can ask how hard a pen presses with `rusty_gui::input::PointerInfo::now().pressure()`.

## StickerMaker

A sticker with words that run along its edge, a sign in the middle, six shapes and eight sets of colors.

```shot
name: widget-sticker-maker
frame: window
alt: A round sticker with mountains that says North by rail and Film club, beside the fields, shapes, signs and colors it is made with
```

```rust
use rusty_gui::{Sticker, StickerMaker, StickerShape, StickerSign};

let mut maker = StickerMaker::new(Sticker {
    shape: StickerShape::Seal,
    sign: StickerSign::Leaf,
    top: "OLD MILL".into(),
    bottom: "SINCE 1892".into(),
    ..Sticker::default()
});
if maker.take_change() {
    // Clear around the edge, as large as you like.
    let picture = maker.sticker().picture(1024);
    println!("{}", picture.width());
}
```

`Sticker` also works alone, for instance for the badges of a course.

## PotteryWheel

A lump of wet clay that turns. A finger makes it narrow or wide, and the clay goes up where it gets thinner, since it does not get less. Then come grooves, bands of glaze, and the oven.

```shot
name: widget-pottery-wheel
frame: window
alt: A glazed vase on a potter's wheel with a turquoise neck, a cream band and a blue band
```

```rust
use rusty_gui::{Pot, PotStart, PotTool, PotteryWheel};

let mut wheel = PotteryWheel::new(Pot::new(PotStart::Vase).with_glaze(0.7, 1., 2));
wheel.set_tool(PotTool::Glaze);
if wheel.take_change() {
    // The wall from the foot to the rim, for a drawing or a machine that prints it.
    let walls = wheel.pot().walls();
    println!("{} rings, {:.2} high", walls.len(), wheel.pot().height());
}
```

- **Keyboard.** Up and down go along the wall, left and right press it in or pull it out. With another tool chosen, Enter uses it there.
- **Less motion.** The wheel stands still when the system asks for less motion, and a button stops it for anybody.

## Try them

```sh
cargo run --release --example craft
cargo run --release --example craft -- --widget pottery-clay
cargo run --release --example gallery -- --section craft
```

[`examples/gallery/craft.rs`](../../examples/gallery/craft.rs) has the samples of this page.
