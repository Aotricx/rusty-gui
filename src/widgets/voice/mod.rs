//! Sound made visible and touchable: live and recorded waveforms, a button to record with, and
//! captions that follow what is said. The orb that goes with them is [`Orb`](crate::Orb).

mod live_captions;
mod record_button;
mod sound_track;
mod waveform;

pub use live_captions::{CaptionWord, LiveCaptions};
pub use record_button::{RecordButton, RecordEvent, RecordMode};
pub(crate) use sound_track::peak_bars;
pub use sound_track::{SoundTrack, SoundTrackEvent};
pub use waveform::{Waveform, WaveformStyle};

use std::time::Duration;

/// Minutes and seconds, with hours only when there are any.
pub(crate) fn clock(at: Duration) -> String {
    let s = at.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
/// The same for a voice: "1 minute 4 seconds".
fn spoken(at: Duration) -> String {
    let s = at.as_secs();
    let part = |n: u64, word: &str| match n {
        0 => String::new(),
        1 => format!("1 {word} "),
        _ => format!("{n} {word}s "),
    };
    let text = format!(
        "{}{}{}",
        part(s / 3600, "hour"),
        part(s / 60 % 60, "minute"),
        part(s % 60, "second")
    );
    if text.is_empty() {
        "0 seconds".into()
    } else {
        text.trim_end().into()
    }
}
/// A level that came from outside.
fn level(v: f32) -> f32 {
    if v.is_nan() { 0. } else { v.clamp(0., 1.) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_and_spoken() {
        for (s, short, long) in [
            (0, "0:00", "0 seconds"),
            (61, "1:01", "1 minute 1 second"),
            (3_720, "1:02:00", "1 hour 2 minutes"),
        ] {
            let at = Duration::from_secs(s);
            assert_eq!((clock(at).as_str(), spoken(at).as_str()), (short, long));
        }
    }
}
