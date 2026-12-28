# Read aloud

`platform::speech` reads a text with the voices of the computer, for a "Read aloud" button on an answer, an article or a message. It works on macOS, Windows and Linux. No text leaves the computer, unless the person installed a voice that sends it somewhere.

```rust,no_run
use rusty_gui::platform::speech::{Speaker, SpeechEvent, spoken_text};
use rusty_gui::platform::events::{ServiceEvent, window_sink};
use rusty_gui::{WindowHandle, prelude::*};

let handle = WindowHandle::new();
let speaker = Speaker::new(window_sink(&handle));
let words = spoken_text("The reef is dry **until three**. See [the table](https://example.com).");
let button = shared(Button::new("Read aloud"));

let page = WindowRoot::new(Column::new().push(button.clone())).on_event(move |_, event| {
    if let Some(SpeechEvent::Failed { reason, .. }) = SpeechEvent::from_event(event) {
        eprintln!("{reason}");
    }
    if button.borrow_mut().was_clicked() {
        match speaker.speaking() {
            Some(_) => speaker.stop(),
            None => _ = speaker.speak(&words, None, 1.),
        }
    }
    let label = if speaker.speaking().is_some() { "Stop" } else { "Read aloud" };
    button.borrow_mut().set_label(label);
});
let config = WindowConfig::desktop("Answer", 600, 320, Theme::default_dark());
run_window(config.with_handle(handle), page)?;
# Ok::<(), String>(())
```

Keep one `Speaker` for the window. Dropping it stops the voice.

## Is there a voice

`Speaker::new` returns at once and looks for voices elsewhere. `SpeechEvent::Ready` or `SpeechEvent::NoVoice` wakes the window when that is known, and `readiness()` says it at any time. Show the button when there is a voice, or say the reason of `NoVoice`.

| System | Voices | What is marked while it reads |
| --- | --- | --- |
| macOS | Those of `AVSpeechSynthesizer`, also the ones added in the system settings | Each word |
| Windows | Those of SAPI and the ones added in the settings of Windows | Each word |
| Linux | Speech Dispatcher, when it is installed with a voice such as eSpeak NG | Each sentence |
| Browsers, iOS and Android | None. A page can use the voice of the browser itself | |

`voices()` lists them with a name and a language such as `en-US`. Save the `id` of the one a person chose and give it to `speak`. If that voice is gone later, the voice of the system reads instead. The system voice speaks one language, so choose a voice of the right language when a text may be in another.

## Speak and stop

`speak(text, voice, rate)` begins with a text and ends the one before. A rate of 1 is the usual speed and 2 twice as fast. It returns a number that every event of this text carries:

| Event | When |
| --- | --- |
| `Started` | The voice begins |
| `Range` | It reached these bytes of the text. Give them to `RichText::set_highlights` |
| `Finished` | The whole text was read |
| `Stopped` | `stop()`, another text or the system ended it |
| `Failed` | The voice could not go on, with the reason |

Exactly one of the last three ends every text. A long text goes to the system sentence by sentence, so `stop()` is quiet at once.

On macOS the events arrive while the program runs its windows. A program without a window has to run the loop of its main thread.

## Words worth hearing

`speak` reads what it is given. `spoken_text` makes that from Markdown: marks, blocks of code, addresses of links and emoji are left out, a bare address becomes the name of its site, and each row of a table is read with the titles of its columns.

```rust
use rusty_gui::platform::speech::spoken_text;

let answer = "| Day | Tide |\n|---|---|\n| Monday | 9:10 |\n\nMore at https://example.com/tides?week=2.";
assert_eq!(spoken_text(answer), "Day: Monday, Tide: 9:10\nMore at example.com.");
```

The ranges of the events count in the text you gave to `speak`, so mark the words there and not in the Markdown.

## Test it in silence

`Speaker::fake` has a voice that nobody hears. The test says how far it is.

```rust
use rusty_gui::platform::{events::channel_sink, speech::{Speaker, SpeechEvent, Voice}};

let ada = Voice { id: "ada".into(), name: "Ada".into(), language: "en-GB".into() };
let (sink, events) = channel_sink();
let (speaker, voice) = Speaker::fake(vec![ada], sink);
let speech = speaker.speak("One. Two.", Some("ada"), 1.);
voice.finish();
voice.finish();
assert_eq!(voice.said().len(), 2);
assert_eq!(events.try_iter().last(), Some(SpeechEvent::Finished { speech }));
```

`cargo run --release --example read_aloud` opens a window with an answer, a choice of voices and three speeds. [`examples/read_aloud.rs`](../../examples/read_aloud.rs) has the code.
