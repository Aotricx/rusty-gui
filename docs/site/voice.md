# Voice and sound

Five widgets for apps that listen and talk: a living orb that shows what a voice agent is doing, a live waveform, a recording to play and seek in, a button to record with, and captions that follow a voice word by word.

None of them opens a microphone or plays a sound. They show what you give them and tell you what the person asked for, so they work with any source: a microphone, a model that streams its voice, or a file. To have a text read by the computer itself, see [Read aloud](read-aloud.md).

```demo
route: voice
title: Voice and sound
size: l
caption: The gallery section, running here. Switch the orb through its states and looks, then press play. The voice is made up and no microphone is opened.
```

| You want to | Use |
| --- | --- |
| Show what a voice agent is doing | [`Orb`](#orb) |
| Show a microphone or a voice, live | [`Waveform`](#waveform) |
| Play a recording and seek in it | [`SoundTrack`](#soundtrack) |
| Record a message | [`RecordButton`](#recordbutton) |
| Show what is being said | [`LiveCaptions`](#livecaptions) |

## Feed them with sound

`media::Spectrum` turns samples into what a picture needs: how loud it is, and how loud each of sixteen parts of the sound is, from 80 Hz to 8 kHz. Push every block that is recorded or played. Both numbers follow the ear, so a whisper is still seen and a shout does not leave the picture.

```rust
use rusty_gui::{Orb, OrbState, Waveform, media::Spectrum};

struct Call { sound: Spectrum, orb: Orb, wave: Waveform }

impl Call {
    fn new() -> Self {
        Self {
            sound: Spectrum::new(24_000), // samples a second
            orb: Orb::new().with_state(OrbState::Listening),
            wave: Waveform::new().with_label("Microphone"),
        }
    }
    /// For every block of the microphone or of the voice.
    fn heard(&mut self, block: &[i16]) {
        self.sound.push_i16(block);
        self.orb.hear(&self.sound);
        self.wave.hear(&self.sound);
    }
}

let mut call = Call::new();
call.heard(&[2_000; 480]);
assert!(call.orb.level() > 0.);
```

`push` takes numbers from -1 to 1, and `push_interleaved` a sound with several channels. If you only know one loudness, `set_level` on each widget is enough.

## Orb

A ball of light for a voice agent. It breathes while idle, grows a crown of bars from every part of your voice while it listens, swirls while it thinks and swells with its own voice while it speaks. Any state glides into any other from the picture that is on screen.

```shot
name: widget-orb-states
frame: window
alt: Eight orbs: a dim hollow ball, one with light running round its rim, a calm ball, one with a crown of bars, one with circling sparks, one with rings, a gray one with a crossed-out microphone, and a red one with an exclamation mark
caption: The eight states. Each has its own shape or sign, so none depends on color.
```

```rust
use rusty_gui::prelude::*;

let mut orb = Orb::new()
    .with_size(OrbSize::Xl)
    .with_style(OrbStyle::Liquid)
    .with_tint(OrbTint::Data(4))
    .with_state(OrbState::Connecting);

// The connection is there, then the agent talks.
orb.set_state(OrbState::Idle);
orb.set_state(OrbState::Speaking);
orb.set_level(0.7);
assert_eq!(orb.state().label(), "Speaking");
```

```shot
name: widget-orb-styles
frame: window
alt: The same speaking orb as a glass ball with folds of silk, as a drop with a wavy edge, as a ring of threads and as a ball of points
caption: The four looks: `Silk`, `Liquid`, `Threads` and `Dust`.
```

- **States.** `OrbState` is `Offline`, `Connecting`, `Idle`, `Listening`, `Thinking`, `Speaking`, `Muted` or `Error`. The word stands below the ball. `with_caption(false)` hides it, for a place that says it already.
- **Sizes.** `OrbSize` goes from `Xs`, 32 px beside a line of text, to `Xl`, 240 px. `Fill` takes the room it is given, up to a whole screen.
- **Colors.** `OrbTint` is the accent of the theme, one of its series colors, a color of yours, or a blend of two. A failed orb always takes the danger color.
- **Rest.** An idle orb breathes for twelve seconds and then stands still, which costs nothing. `with_rest_after(None)` lets it breathe on, and `stir()` wakes it.
- **Reduced motion.** Each state is one still picture with its sign.

## Waveform

What a microphone or a voice sounds like right now.

```shot
name: widget-waveforms
frame: window
alt: Four live waveforms: bars of the last seconds, a row of bars that is alike on both sides, three woven lines and bars around a circle
caption: `Bars`, `Mirrored`, `Line` and `Circular`.
```

```rust
use rusty_gui::{Waveform, WaveformStyle};

let mut wave = Waveform::new()
    .with_style(WaveformStyle::Mirrored)
    .with_label("Your microphone")
    .with_height(48.);
wave.set_level(0.6);
wave.set_paused(true); // keeps the picture and stands still
assert!(wave.is_paused());
```

- **Styles.** `Bars` shows the last seconds, the newest on the right. `Mirrored` and `Circular` show the parts of the sound at this moment, and `Line` swings with it. Put `Circular` around a picture or a small orb.
- **Silence.** It asks for no frames while there is nothing to hear, while it is paused and while it is scrolled out of sight.
- **An earlier start.** `with_past(levels)` fills the bars with what was heard before it came on screen.

## SoundTrack

A recording at a glance, with the part that was played, a play button and the time.

```shot
name: widget-sound-track
frame: window
alt: A play button, a waveform whose first third is colored, a line at the present place and the time
```

The widget plays nothing itself. Pass what the person asks for to a `media::Player`, and let the track follow it. `media::peaks` makes the picture of a whole recording from its samples.

```rust
use rusty_gui::{SoundTrack, SoundTrackEvent, files::PickedFile, media::{self, Playback, Player, PlayerCommand}};
use std::time::Duration;

struct Message { track: SoundTrack, player: Player }

impl Message {
    fn new(file: &PickedFile, samples: &[f32], rate: u32) -> Self {
        let length = Duration::from_secs_f64(samples.len() as f64 / f64::from(rate));
        let track = SoundTrack::new(media::peaks(samples, 240), length).with_label("Voice message");
        Self { track, player: Player::open(file) }
    }
    /// After each event, ticks included.
    fn go_on(&mut self) {
        while let Some(event) = self.track.take_event() {
            self.player.command(match event {
                SoundTrackEvent::Play => PlayerCommand::Play,
                SoundTrackEvent::Pause => PlayerCommand::Pause,
                SoundTrackEvent::Seek(to) => PlayerCommand::Seek(to),
            });
        }
        self.track.follow(&self.player.status());
    }
}
```

A `MediaPlayer` that is on screen works as well: call its `play`, `pause` and `seek`, and follow its `status()`. [Files, media and documents](files-and-media.md) says which sounds play where.

- **Pointer and touch.** Press or drag anywhere on the waveform.
- **Keyboard.** Space plays and pauses. Left and Right go five seconds, Home and End to the ends.
- **Screen readers** hear a slider: "3 seconds of 8 seconds".

## RecordButton

Tap it to record and tap it again to stop, or hold it like a walkie-talkie and let go. Drawn aside while it is held, or with Escape, the recording is thrown away.

```shot
name: widget-recorder
frame: window
alt: A quiet waveform above a round red button with a microphone, the time 0:00 and the words Tap or hold
```

```rust
use rusty_gui::{RecordButton, RecordEvent, RecordMode};
use std::time::Duration;

let mut button = RecordButton::new()
    .with_mode(RecordMode::Either)
    .with_limit(Duration::from_secs(120));

while let Some(event) = button.take_event() {
    match event {
        RecordEvent::Started => { /* open the microphone */ }
        RecordEvent::Stopped(length) => println!("keep {length:?}"),
        RecordEvent::Cancelled => { /* throw it away */ }
    }
}
// From every block of the microphone: the ring follows the voice.
button.set_level(0.4);
```

- **Modes.** `Either` takes a tap and a hold. `Toggle` takes only taps, and `Hold` records only while it is held.
- **Limit.** With `with_limit` a ring fills, and the recording ends by itself with `Stopped`.
- **Keyboard.** Enter or Space starts and stops, and held it works like the pointer. Escape throws the recording away.

## LiveCaptions

Large captions for a voice that reads or answers. The word being said is underlined, what was said is dark, what comes is lighter, and the present line stays in view.

```shot
name: widget-live-captions
frame: window
alt: Three lines of large text. The words up to reef are dark, reef is underlined, and the rest is lighter
```

```rust
use rusty_gui::{CaptionWord, LiveCaptions};
use std::time::Duration;

let mut captions = LiveCaptions::new([
    CaptionWord::new("Low", 0, 240),
    CaptionWord::new("tide", 240, 520),
]);
captions.push(CaptionWord::new("is at noon.", 520, 1_300)); // as they arrive
captions.set_time(Duration::from_millis(300));              // where the voice is
assert_eq!(captions.current(), Some(1));

if let Some(to) = captions.take_seek() {
    println!("the person pressed a word: go to {to:?}");
}
```

- **Going back.** Press a word to hear it again. With the keyboard, Left and Right go from word to word, and Enter takes one.
- **Pieces.** A `CaptionWord` can be a word, a phrase, or a sentence of a language without spaces. A long one goes on in the next line.
- **Lines.** `with_lines(2)` keeps it small.
- **Screen readers.** `with_announcements(true)` reads new sentences out. Leave it off while a voice says the same.

## What they cost

Paint times of a release build on an Apple laptop, for one frame at 2× scale. A display with 120 frames a second leaves 8.3 ms for each.

| Widget | For the graphics card | Software renderer |
| --- | --- | --- |
| Orb, 240 px, `Silk` | 0.6 ms | 3.9 ms, speaking 4.6 ms |
| Orb, 240 px, `Liquid` | 1.2 ms | 4.9 ms, speaking 6.0 ms |
| Orb, 240 px, `Threads` | 0.5 ms | 5.7 ms, speaking 7.0 ms |
| Orb, 240 px, `Dust` | 0.04 ms | 3.7 ms, speaking 4.3 ms |
| Orb, 900 px, `Silk` | 1.4 ms | about 20 ms |
| Waveform of bars, 560 × 64 px | 0.003 ms | 0.06 ms |
| Waveform as a line, 560 × 64 px | 0.02 ms | 0.5 ms |
| Waveform in a circle, 240 px | 0.002 ms | 0.2 ms |

An orb is one picture and a few shapes, so a window that is drawn by the graphics card only pays the first column. The second column is the software renderer, as in a headless run or on Linux. There an orb that fills a screen moves at about 50 frames a second, and a smaller one is the better choice.

## See it in an example

```sh
cargo run --release --example voice
cargo run --release --example voice -- --widget orb
cargo run --release --example voice -- --measure
cargo run --release --example gallery -- --section voice
```

[`examples/gallery/voice.rs`](../../examples/gallery/voice.rs) shows how each one is fed, and plays a tune through the player of the system.
