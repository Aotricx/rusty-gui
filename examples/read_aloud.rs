//! An answer that is read aloud by the voices of this computer, with the word it is at marked.
//!
//! Open the window. Nothing is heard before you press the button:
//!   cargo run --release --example read_aloud
//!
//! Or save a checked picture, with a voice that nobody hears:
//!   cargo run --example read_aloud -- --snapshot .private/evidence/read-aloud-dark.png
//!   cargo run --example read_aloud -- --snapshot .private/evidence/read-aloud-phone.png --compact --light
//!
//! `--no-voice` shows a computer without one.

use rusty_gui::platform::events::{EventSink, ServiceEvent, window_sink};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::platform::speech::{Readiness, Speaker, SpeechEvent, Voice, spoken_text};
use rusty_gui::{WindowHandle, prelude::*};

const ANSWER: &str = "## Low tide\n\n\
    The reef is dry **from noon to three**. Dr. Moreau's [tide table](https://example.com/tides) \
    says the water is back at 3:40.\n\n\
    1. Start at the north end.\n\
    2. Wear shoes, the rocks are sharp.\n\
    3. Turn around at two. 🐚";

/// The voices in the language of the answer. A Mac has a hundred and eighty in all.
fn english(speaker: &Speaker) -> Vec<Voice> {
    let mut voices = speaker.voices();
    voices.retain(|v| v.language.starts_with("en"));
    voices
}

fn read_aloud(speaker: Speaker) -> WindowRoot<Column> {
    let words = spoken_text(ANSWER);
    let answer = shared(RichText::new([TextSpan::new(words.as_str())]));
    let button = shared(Button::new("Read aloud").with_variant(ButtonVariant::Primary));
    let voice = shared(PickList::new(["System voice"]).with_label("Voice"));
    let speeds = [("0.75", "Slow"), ("1", "Usual"), ("1.5", "Fast")];
    let speeds = speeds.map(|(rate, name)| SegmentOption::new(rate, name));
    let speed = SegmentedControl::new(speeds.into()).with_label("Speed");
    let speed = shared(speed.with_selected("1"));
    let status = shared(Text::new("Looking for voices"));
    voice.borrow_mut().set_selected(0);

    let page = Column::new()
        .with_gap(16.)
        .push(answer.clone())
        .push(FormRow::new("Voice", voice.clone()))
        .push(FormRow::new("Speed", speed.clone()))
        .push(button.clone())
        .push(status.clone());
    let mut listed = false;
    WindowRoot::new(page).on_event(move |screen, event| {
        // Every report of the voice wakes the window, so nothing here asks for it.
        match SpeechEvent::from_event(event) {
            Some(SpeechEvent::Range { range, .. }) => {
                let word = Highlight::new(range).active();
                answer.borrow_mut().set_highlights([word]);
            }
            Some(SpeechEvent::Failed { reason, .. }) => status.borrow_mut().set_text(reason),
            Some(SpeechEvent::Started { .. }) => status.borrow_mut().set_text("Reading"),
            Some(SpeechEvent::Finished { .. } | SpeechEvent::Stopped { .. }) => {
                status.borrow_mut().set_text("Ready");
            }
            _ => {}
        }
        if !listed {
            match speaker.readiness() {
                Readiness::Looking => {}
                Readiness::NoVoice(why) => {
                    button.borrow_mut().set_disabled(true);
                    status.borrow_mut().set_text(why);
                    listed = true;
                }
                Readiness::Ready => {
                    let mut names = vec!["System voice".to_owned()];
                    let voices = english(&speaker);
                    names.extend(
                        voices
                            .iter()
                            .map(|v| format!("{} ({})", v.name, v.language)),
                    );
                    voice.borrow_mut().set_options(names);
                    voice.borrow_mut().set_selected(0);
                    status.borrow_mut().set_text("Ready");
                    listed = true;
                }
            }
        }
        if button.borrow_mut().was_clicked() {
            if speaker.speaking().is_some() {
                speaker.stop();
            } else {
                let chosen = voice.borrow().selected().and_then(|i| i.checked_sub(1));
                let chosen = chosen.and_then(|i| english(&speaker).into_iter().nth(i));
                let rate = speed.borrow().selected().and_then(|r| r.parse().ok());
                let id = chosen.as_ref().map(|v| v.id.as_str());
                speaker.speak(&words, id, rate.unwrap_or(1.));
            }
        }
        let reading = speaker.speaking().is_some();
        let label = if reading { "Stop" } else { "Read aloud" };
        button.borrow_mut().set_label(label);
        if !reading {
            answer.borrow_mut().clear_highlights();
        }
        screen.repaint();
    })
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let theme = Theme::dark_if(!flag("--light"));
    let (width, height) = if flag("--compact") {
        (390, 480)
    } else {
        (620, 390)
    };
    let handle = WindowHandle::new();
    let sink: EventSink<SpeechEvent> = window_sink(&handle);
    let Some(at) = args.iter().position(|arg| arg == "--snapshot") else {
        let config = WindowConfig::desktop("Read aloud", width, height, theme);
        return run_window(config.with_handle(handle), read_aloud(Speaker::new(sink)));
    };
    let file = args.get(at + 1).ok_or("--snapshot needs a file name")?;
    let ada = Voice {
        id: "ada".into(),
        name: "Ada".into(),
        language: "en-GB".into(),
    };
    let voices = if flag("--no-voice") {
        vec![]
    } else {
        vec![ada]
    };
    let (speaker, voice) = Speaker::fake(voices, sink);
    let page = read_aloud(speaker);
    let compact = flag("--compact");
    let mut host = HeadlessHost::new(page, theme, width, height, 2., compact);
    // A window does this by itself.
    let deliver = |host: &mut HeadlessHost<_>| {
        handle.drain(|event| {
            host.dispatch(event);
        })
    };
    deliver(&mut host);
    if !flag("--no-voice") {
        host.click_on("Read aloud")?;
        voice.finish();
        voice.reach(4..8);
        deliver(&mut host);
    }
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    let saved = host.render_to_png(file);
    saved.map(|_| ()).map_err(|e| e.to_string())
}
