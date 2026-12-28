//! Reading aloud with a voice that nobody hears.
use rusty_gui::platform::events::{ServiceEvent, channel_sink, window_sink};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::platform::speech::{
    FakeVoice, Readiness, Speaker, SpeechEvent as E, Voice, spoken_text,
};
use rusty_gui::{Button, Theme};
use std::sync::{Arc, Mutex, mpsc::Receiver};

fn voice(id: &str, language: &str) -> Voice {
    Voice {
        id: id.into(),
        name: id.to_uppercase(),
        language: language.into(),
    }
}
fn speaker() -> (Speaker, FakeVoice, Receiver<E>) {
    let (sink, events) = channel_sink();
    let (speaker, voice) = Speaker::fake(vec![voice("ada", "en-GB"), voice("kai", "de-DE")], sink);
    assert_eq!(events.try_recv(), Ok(E::Ready));
    (speaker, voice, events)
}
fn all(events: &Receiver<E>) -> Vec<E> {
    events.try_iter().collect()
}
/// The sentences that `text` is read in.
fn sentences(text: &str) -> Vec<String> {
    let (speaker, voice, _events) = speaker();
    speaker.speak(text, None, 1.);
    while voice.is_speaking() {
        voice.finish();
    }
    voice.said().into_iter().map(|s| s.text).collect()
}

#[test]
fn a_text_is_read_to_its_end_and_every_word_is_named_in_it() {
    let (speaker, voice, events) = speaker();
    let text = "Überall Wasser. Bring shoes!";
    let speech = speaker.speak(text, Some("kai"), 1.5);
    assert_eq!(speaker.speaking(), Some(speech));
    voice.begin();
    voice.reach(0.."Überall".len());
    voice.finish();
    voice.begin();
    voice.reach(6..11);
    voice.finish();
    let events = all(&events);
    let words: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            E::Range { speech: s, range } if *s == speech => Some(&text[range.clone()]),
            _ => None,
        })
        .collect();
    assert_eq!(words, ["Überall", "shoes"]);
    assert_eq!(events.first(), Some(&E::Started { speech }));
    assert_eq!(events.last(), Some(&E::Finished { speech }));
    assert_eq!(events.len(), 4);
    assert_eq!(speaker.speaking(), None);
    let said = voice.said();
    assert_eq!(said[1].text, "Bring shoes!");
    assert_eq!((said[1].voice.as_deref(), said[1].rate), (Some("kai"), 1.5));
}

#[test]
fn stop_is_quiet_at_once_and_says_so_once() {
    let (speaker, voice, events) = speaker();
    let speech = speaker.speak("One. Two. Three.", None, 1.);
    voice.begin();
    speaker.stop();
    assert!(!voice.is_speaking());
    speaker.stop();
    voice.finish();
    assert_eq!(all(&events), [E::Started { speech }, E::Stopped { speech }]);
    assert_eq!(voice.said().len(), 1, "the rest is never begun");
}

#[test]
fn another_text_takes_the_place_of_the_first() {
    let (speaker, voice, events) = speaker();
    let first = speaker.speak("An answer.", None, 1.);
    let second = speaker.speak("Another answer.", None, 1.);
    assert_ne!(first, second);
    voice.begin();
    voice.finish();
    assert_eq!(
        all(&events),
        [
            E::Stopped { speech: first },
            E::Started { speech: second },
            E::Finished { speech: second },
        ]
    );
}

#[test]
fn dropping_the_speaker_stops_the_voice() {
    let (speaker, voice, events) = speaker();
    speaker.speak("One. Two.", None, 1.);
    voice.begin();
    drop(speaker);
    assert!(!voice.is_speaking());
    voice.finish();
    assert_eq!(voice.said().len(), 1);
    assert_eq!(all(&events).len(), 1);
}

#[test]
fn a_computer_without_a_voice_says_why_and_a_broken_one_too() {
    let (sink, events) = channel_sink();
    let (silent, _voice) = Speaker::fake(vec![], sink);
    assert!(matches!(silent.readiness(), Readiness::NoVoice(_)));
    let speech = silent.speak("Hello.", None, 1.);
    let heard = all(&events);
    assert!(matches!(&heard[0], E::NoVoice { reason } if !reason.is_empty()));
    assert!(matches!(&heard[1], E::Failed { speech: s, .. } if *s == speech));
    assert_eq!(silent.speaking(), None);

    let (speaker, voice, events) = speaker();
    let speech = speaker.speak("One. Two.", None, 1.);
    voice.fail("The loudspeaker is gone.");
    let reason = "The loudspeaker is gone.".to_owned();
    assert_eq!(all(&events), [E::Failed { speech, reason }]);
    assert_eq!(speaker.speaking(), None);
}

#[test]
fn a_saved_voice_that_was_removed_is_replaced() {
    let (speaker, voice, _events) = speaker();
    speaker.speak("Hello.", Some("removed"), f32::NAN);
    assert_eq!(voice.said()[0].voice, None);
    assert_eq!(voice.said()[0].rate, 1.);
}

#[test]
fn a_text_without_words_is_over_at_once() {
    let (speaker, voice, events) = speaker();
    let speech = speaker.speak(" \n… --- 👋", None, 1.);
    assert_eq!(all(&events), [E::Finished { speech }]);
    assert!(voice.said().is_empty());
}

/// The app speaks the next answer when one is finished, right from the sink.
#[test]
fn a_sink_may_use_the_speaker() {
    let own: Arc<Mutex<Option<Speaker>>> = Arc::default();
    let (seen, inside) = (Arc::new(Mutex::new(Vec::new())), own.clone());
    let log = seen.clone();
    let (speaker, voice) = Speaker::fake(
        vec![voice("ada", "en-GB")],
        Arc::new(move |event| {
            if event == (E::Finished { speech: 1 }) {
                if let Some(speaker) = inside.lock().unwrap().as_ref() {
                    speaker.speak("Next.", None, 1.);
                }
            }
            log.lock().unwrap().push(event);
        }),
    );
    speaker.speak("First.", None, 1.);
    *own.lock().unwrap() = Some(speaker);
    voice.finish();
    voice.finish();
    let last = seen.lock().unwrap().last().cloned();
    assert_eq!(last, Some(E::Finished { speech: 2 }));
}

#[test]
fn a_window_wakes_for_every_event() {
    let mut host = HeadlessHost::new(
        Button::new("Stop"),
        Theme::default_dark(),
        200,
        60,
        1.,
        false,
    );
    let handle = host.handle();
    let (speaker, voice) = Speaker::fake(vec![self::voice("ada", "")], window_sink(&handle));
    let before = handle.wake_count();
    speaker.speak("Hello there.", None, 1.);
    voice.reach(6..11);
    assert!(handle.wake_count() > before || host.pump_wakes().is_some());
    for event in [
        E::Ready,
        E::NoVoice {
            reason: "\"why\"".into(),
        },
        E::Started { speech: 1 },
        E::Range {
            speech: 2,
            range: 3..9,
        },
        E::Finished { speech: 3 },
        E::Stopped { speech: 4 },
        E::Failed {
            speech: 5,
            reason: "gone".into(),
        },
    ] {
        assert_eq!(E::decode(&event.encode()), Some(event));
    }
}

#[test]
fn a_text_is_cut_where_a_person_takes_a_breath() {
    for (text, parts) in [
        ("One. Two! Three?", &["One.", "Two!", "Three?"][..]),
        (
            "Dr. Moreau pays 3.50 at 9 a.m. today.",
            &["Dr. Moreau pays 3.50 at 9 a.m. today."],
        ),
        (
            "\"Really?\" she asked. (Yes.) Go on",
            &["\"Really?\" she asked.", "(Yes.)", "Go on"],
        ),
        (
            "Wait... what? J. Doe left.",
            &["Wait... what?", "J. Doe left."],
        ),
        (
            "Tides\nSee e.g. the table\n\n1. Wear shoes",
            &["Tides", "See e.g. the table", "1. Wear shoes"],
        ),
        ("今日は晴れ。明日は雨！", &["今日は晴れ。", "明日は雨！"]),
        ("Open notes.txt and v1.2", &["Open notes.txt and v1.2"]),
    ] {
        assert_eq!(sentences(text), parts, "{text}");
    }
}

#[test]
fn a_text_without_full_stops_is_cut_too_and_nothing_is_lost() {
    let words = "sand and shells, ".repeat(200);
    let solid = "砂".repeat(900);
    for text in [words.as_str(), solid.as_str()] {
        let parts = sentences(text);
        assert!(parts.len() > 3 && parts.iter().all(|p| p.len() <= 600));
        let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(letters(&parts.concat()), letters(text));
    }
}

#[test]
fn markdown_becomes_words_worth_hearing() {
    for (markdown, words) in [
        (
            "# Low *tide*\n\nBring `shoes` ✅ and ~~sand~~ water.",
            "Low tide\nBring shoes and sand water.",
        ),
        (
            "Before\n\n```rust\nfn main() {}\n```\n\nAfter\n\n---",
            "Before\nAfter",
        ),
        (
            "See [the map](https://example.com/m?x=1), (https://www.example.com/a_b).",
            "See the map, (example.com).",
        ),
        (
            "3. Pack\n4. Go\n   - by **boat**",
            "3. Pack\n4. Go\nby boat",
        ),
        ("> Quiet, please.\n\n- [x] Done 👨‍👩‍👧", "Quiet, please.\nDone"),
        (
            "| Day | Tide |\n|---|---|\n| Monday | 9:10 |\n| Tuesday | |",
            "Day: Monday, Tide: 9:10\nDay: Tuesday",
        ),
        ("", ""),
    ] {
        assert_eq!(spoken_text(markdown), words, "{markdown}");
    }
}
