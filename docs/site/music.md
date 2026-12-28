# Making music

Run `cargo run --example music` for a silent studio. Try `--widget patch` to isolate the synth. The cards draw what you play and report changes. Your app chooses the audio engine, owns recordings and keeps time.

```demo
route: glance-music
title: Silent studio
size: l
caption: Drag a cable from Noise to Level. Tap Square and then Filter to unplug the orange cable. Try dropping the needle on the record.
```

## Play a card

Touch the instrument itself. Tab moves between controls, arrows adjust a value, Home and End go to its limits and Space or Enter presses a button. Escape cancels a drag. Screen readers get named buttons, choices and adjustable values.

### PatchSynth

Drag a cable from a wave to a socket, or tap the two in order. Repeat that connection to unplug it. `routes()` gives each input (filter, pitch, level) a source (0 sine, 1 square, 2 noise) or `None`.

### Turntable

Touch a groove to drop the needle. Move towards the label to go later. `position()` in percent, `pitch()` as a signed rate change in percent and `playing()`.

### LoopStation

Tap a ring to record, repeat, overdub and repeat again. Stop keeps the take. `tracks()` gives a `LoopMode` per ring.

### GraphicEq

Pull a point up to boost the band or down to cut it. `gains()` gives ±12 dB at 60, 250, 1000, 4000 and 12000 Hz.

### TapeDeck

Drag across the reels to wind. The needle shows how much tape has passed. Use the keys to run the deck. `position()` in percent and `transport()` for direction and stop.

### GuitarChords

Slide across the neck to change root. Pick major, minor or seventh. `frets()` from low E to high E in standard tuning. Skip −1, play 0 open.

### Theremin

Move right to raise pitch, up to get louder. Lift to end a note. Use Hold to sustain a keyboard note. `tone()` gives hertz and amplitude from zero to one, or `None` for silence.

### Kalimba

Sweep the tines, or move with arrows and press Space to pluck. Drain `take_notes()` after each event for MIDI note numbers, including repeated strikes.

### AmpEnvelope

Drag attack, decay and release sideways. Pull sustain up or down. `stages()` gives attack and decay in milliseconds, sustain in percent and release in milliseconds.

### FifthsWheel

Turn clockwise to go up a fifth. Switch to the relative minor without changing the key signature. `tonic()` in semitones above C and `minor()`.

## Connect the player

Read `take_changed()` after each event, including cancellation. Supply elapsed percentages with `TapeDeck::set_position`, `Turntable::set_position` and `LoopStation::set_progress` when visible. Repaint when the reading changes. These updates do not signal user input. Reduced motion keeps decorative rotation and guitar strings still. Use `with_state(GlanceState::Stale("12 min ago".into()))` to show a read-only snapshot. A missing reading shows the supplied message.

```rust
use rusty_gui::prelude::*;

let mut deck =
    TapeDeck::new();
deck.set_position(25);
assert!(!deck.take_changed());
```

The available rectangle chooses the layout. Use `with_size(GlanceSize::Small)` for a single gesture, such as cycling the filter source, plucking middle C or changing attack. Medium puts related controls together. Large adds the full set of sockets, transport keys, octave choices or detail about individual values. Use `set_size(None)` to return to automatic layout.
