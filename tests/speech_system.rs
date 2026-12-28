//! The real voice of this computer, spoken into memory: nobody hears it.
//!
//! `SPEECH_ALOUD=1` takes the way to the loudspeaker instead, for a machine that has none. The service
//! of Linux plays the sound itself, so there it is the only way.
use rusty_gui::platform::events::channel_sink;
use rusty_gui::platform::speech::{Readiness, Speaker, SpeechEvent as E};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// Runs the loop of the main thread for a moment, where the voice of macOS answers.
fn turn() {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const c_void;
            fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, once: u8) -> i32;
        }
        // SAFETY: the usual mode of the loop of this thread.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 1) };
    }
}

/// The events up to the first that `last` accepts.
fn until(events: &Receiver<E>, last: impl Fn(&E) -> bool) -> Vec<E> {
    let began = Instant::now();
    let mut found = Vec::new();
    while began.elapsed() < Duration::from_secs(40) {
        turn();
        let wait = Duration::from_millis(if cfg!(target_os = "macos") { 0 } else { 50 });
        while let Ok(event) = events.recv_timeout(wait) {
            let over = last(&event);
            found.push(event);
            if over {
                return found;
            }
        }
    }
    panic!("The voice did not answer: {found:?}");
}
fn ended(event: &E) -> bool {
    matches!(
        event,
        E::Finished { .. } | E::Stopped { .. } | E::Failed { .. }
    )
}

fn main() {
    let aloud = std::env::var_os("SPEECH_ALOUD").is_some();
    if cfg!(target_os = "linux") && !aloud {
        println!("not run: a voice of Linux would be heard");
        return;
    }
    let (sink, events) = channel_sink();
    let speaker = if aloud {
        Speaker::new(sink)
    } else {
        Speaker::unheard(sink)
    };
    until(&events, |e| matches!(e, E::Ready | E::NoVoice { .. }));
    if let Readiness::NoVoice(why) = speaker.readiness() {
        assert!(!aloud, "{why}");
        println!("not run: {why}");
        return;
    }
    let voices = speaker.voices();
    println!("{} voices, the first is {:?}", voices.len(), voices[0]);
    assert!(
        voices
            .iter()
            .all(|v| !v.id.is_empty() && !v.name.is_empty())
    );
    assert!(voices.iter().any(|v| v.language.starts_with("en")));

    // To the end, with characters that count twice in the ranges of macOS and Windows, and a mark-up
    // of SAPI that must be read and not obeyed.
    let text = "The 🌊 tide is <silence msec=\"9000\"/> low. Überall ist Wasser!";
    let speech = speaker.speak(text, None, 2.);
    let heard = until(&events, ended);
    assert_eq!(heard.first(), Some(&E::Started { speech }), "{heard:?}");
    assert_eq!(heard.last(), Some(&E::Finished { speech }), "{heard:?}");
    let said: Vec<_> = heard
        .iter()
        .filter_map(|e| match e {
            E::Range { range, .. } => Some(&text[range.clone()]),
            _ => None,
        })
        .collect();
    println!("{said:?}");
    let names = |word: &str| said.iter().any(|s| s.contains(word));
    assert!(names("tide") && names("Wasser"), "{said:?}");

    // Another voice, stopped in the middle of a long text.
    let english = voices.iter().rfind(|v| v.language.starts_with("en"));
    let voice = english.map(|v| v.id.as_str());
    let long = "The boat leaves in the morning, and the sea is calm. ".repeat(200);
    let speech = speaker.speak(&long, voice, 1.);
    until(&events, |e| matches!(e, E::Range { .. }));
    speaker.stop();
    assert_eq!(speaker.speaking(), None);
    let heard = until(&events, ended);
    assert_eq!(heard.last(), Some(&E::Stopped { speech }));

    // Nothing of the old text comes after the new one began.
    let speech = speaker.speak("Good night.", None, 1.);
    let heard = until(&events, ended);
    let ours = |e: &E| match e {
        E::Started { speech: s } | E::Range { speech: s, .. } | E::Finished { speech: s } => {
            *s == speech
        }
        _ => false,
    };
    assert!(heard.iter().all(ours), "{heard:?}");

    speaker.speak(&long, None, 1.);
    let began = Instant::now();
    drop(speaker);
    assert!(began.elapsed() < Duration::from_secs(2));
    println!("ok");
}
