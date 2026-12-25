//! The orb and the widgets for voice: what a person sees, hears and does with them.
mod kit;
use kit::*;
use rusty_gui::{
    AccessAction, CaptionWord, LiveCaptions, OrbStyle, RecordButton, RecordEvent, RecordMode,
    SoundTrack, SoundTrackEvent, Waveform, WaveformStyle, media::Spectrum, prelude::*,
};
use std::time::Duration;

fn tone(hz: f32, loud: f32) -> Vec<f32> {
    (0..4800)
        .map(|i| loud * (std::f32::consts::TAU * hz * i as f32 / 48_000.).sin())
        .collect()
}
fn heard(hz: f32, loud: f32) -> Spectrum {
    let mut sound = Spectrum::new(48_000);
    sound.push(&tone(hz, loud));
    sound
}

// ------------------------------------------------------------------------ Orb

#[test]
fn every_orb_passes_the_probe_in_every_setting() {
    for state in OrbState::ALL {
        for style in OrbStyle::ALL {
            audit(300, 340, || {
                Orb::new()
                    .with_state(state)
                    .with_style(style)
                    .with_size(OrbSize::Xl)
            });
        }
        audit(200, 100, || {
            Orb::new().with_state(state).with_size(OrbSize::Xs)
        });
    }
}

#[test]
fn the_sign_of_an_orb_stands_out_on_the_ball_as_it_is_painted() {
    for state in [OrbState::Offline, OrbState::Muted, OrbState::Error] {
        for dark in [true, false] {
            let mut look = theme(dark);
            look.motion.reduced = true;
            let orb = Orb::new().with_state(state).with_size(OrbSize::Xl);
            let mut h = Host::new(orb.with_caption(false), look, 240, 240, 2., false);
            let picture = h.render();
            // The middle of the ball holds the sign, and more ground than sign.
            let mut middle = Vec::new();
            for y in 190..290 {
                for x in 190..290 {
                    let i = (y * picture.width as usize + x) * 4;
                    let px = &picture.data[i..i + 3];
                    middle.push(Color::rgb(px[0], px[1], px[2]));
                }
            }
            middle.sort_by(|a, b| a.to_oklch().l.total_cmp(&b.to_oklch().l));
            let ground = middle[middle.len() / 2];
            let best = middle.iter().map(|c| c.contrast_ratio(ground));
            let best = best.fold(0., f32::max);
            assert!(best >= 4., "{state:?} dark={dark}: {best}");
        }
    }
}

#[test]
fn an_idle_orb_breathes_and_then_costs_nothing() {
    let mut h = host(Orb::new(), 200, 200);
    h.dispatch(&nudge());
    assert!(h.is_tick_armed());
    assert!(h.tick_interval_ms().is_some_and(|ms| ms >= 30.));
    let start = h.render();
    wait(&mut h, 2000.);
    assert_ne!(h.render().data, start.data, "it breathes");
    wait(&mut h, 14_000.);
    assert!(!h.is_tick_armed(), "it rests");
    h.widget.stir();
    h.dispatch(&nudge());
    assert!(h.is_tick_armed(), "it wakes when asked");
}

#[test]
fn a_closed_microphone_and_an_error_stand_still_after_the_change() {
    for state in [OrbState::Offline, OrbState::Muted, OrbState::Error] {
        let mut h = host(Orb::new().with_state(OrbState::Speaking), 200, 200);
        h.widget.set_level(1.);
        wait(&mut h, 500.);
        h.widget.set_state(state);
        h.dispatch(&nudge());
        assert!(h.is_tick_armed(), "{state:?} glides in");
        wait(&mut h, 3000.);
        assert!(!h.is_tick_armed(), "{state:?} is still");
    }
}

#[test]
fn an_orb_that_nobody_sees_asks_for_no_frames() {
    let page = |state| {
        Column::new()
            .push(Orb::new().with_state(OrbState::Muted))
            .push(Orb::new().with_state(state))
    };
    let mut h = host(Scrollable::new(page(OrbState::Speaking)), 200, 100);
    h.layout();
    h.dispatch(&nudge());
    wait(&mut h, 3000.);
    assert!(!h.is_tick_armed(), "the speaking one is below the window");
    let mut h = host(Scrollable::new(page(OrbState::Speaking)), 200, 300);
    h.dispatch(&nudge());
    assert!(h.is_tick_armed(), "and here it is in view");
}

#[test]
fn every_state_looks_different_without_color_and_without_motion() {
    let pictures = OrbState::ALL.map(|state| {
        let mut h = still(
            Orb::new()
                .with_state(state)
                .with_tint(OrbTint::Color(Color::rgb(128, 128, 128)))
                .with_caption(false),
            96,
            96,
        );
        h.dispatch(&nudge());
        assert!(!h.is_tick_armed(), "{state:?}");
        h.render()
    });
    // Error keeps its red, so it is compared by brightness as well.
    let gray = |p: &Pixmap| -> Vec<i32> {
        p.data
            .chunks_exact(4)
            .map(|c| (i32::from(c[0]) + i32::from(c[1]) * 2 + i32::from(c[2])) / 4)
            .collect()
    };
    let gray = pictures.each_ref().map(gray);
    for a in 0..gray.len() {
        for b in a + 1..gray.len() {
            let far = gray[a]
                .iter()
                .zip(&gray[b])
                .filter(|(x, y)| (*x - *y).abs() > 40)
                .count();
            assert!(
                far > 60,
                "{:?} and {:?} differ in {far} pixels",
                OrbState::ALL[a],
                OrbState::ALL[b]
            );
        }
    }
}

#[test]
fn any_state_glides_into_any_other_without_a_jump() {
    for from in OrbState::ALL {
        for to in OrbState::ALL {
            let mut h = host(Orb::new().with_state(from).with_caption(false), 96, 96);
            wait(&mut h, 160.);
            let before = h.render();
            h.widget.set_state(to);
            h.step_tick(8.);
            let after = h.render();
            // Only a sign may appear at once. A jump would change most of the ball.
            let changed = before
                .data
                .chunks_exact(4)
                .zip(after.data.chunks_exact(4))
                .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 70))
                .count();
            assert!(changed < 900, "{from:?} to {to:?}: {changed} pixels jump");
        }
    }
}

#[test]
fn an_orb_moves_with_the_level_and_with_single_bands() {
    let picture = |sound: Option<Spectrum>| {
        let mut h = host(Orb::new().with_state(OrbState::Listening), 200, 200);
        h.dispatch(&nudge());
        if let Some(sound) = sound {
            h.widget.hear(&sound);
        }
        wait(&mut h, 400.);
        (h.widget.displayed_level(), h.render())
    };
    let (quiet, silence) = picture(None);
    let (low, bass) = picture(Some(heard(120., 0.6)));
    let (_, treble) = picture(Some(heard(5000., 0.6)));
    assert!(quiet < 0.01 && low > 0.3);
    assert_ne!(silence.data, bass.data);
    assert_ne!(bass.data, treble.data, "low and high notes look different");
}

#[test]
fn a_screen_reader_hears_of_states_that_need_a_person() {
    use rusty_gui::accessibility::LivePoliteness;
    let mut h = host(Orb::new().with_state(OrbState::Error), 200, 200);
    let root = h.layout();
    let said = root.semantics.as_ref();
    assert_eq!(said.and_then(|s| s.name.as_deref()), Some("Agent error"));
    assert_eq!(said.map(|s| s.live), Some(LivePoliteness::Polite));
    h.widget.set_state(OrbState::Speaking);
    let root = h.layout();
    assert_eq!(
        root.semantics.as_ref().map(|s| s.live),
        Some(LivePoliteness::Off)
    );
}

// ------------------------------------------------------------------- Waveform

#[test]
fn every_waveform_passes_the_probe_in_every_setting() {
    for style in WaveformStyle::ALL {
        audit(400, 220, || Waveform::new().with_style(style));
    }
}

#[test]
fn a_waveform_follows_the_sound_and_rests_in_silence() {
    for style in WaveformStyle::ALL {
        let mut h = host(Waveform::new().with_style(style), 400, 220);
        h.dispatch(&nudge());
        assert!(!h.is_tick_armed(), "{style:?}: silence costs nothing");
        let silence = h.render();
        h.widget.hear(&heard(300., 0.7));
        h.dispatch(&nudge());
        wait(&mut h, 300.);
        assert!(h.is_tick_armed(), "{style:?}");
        assert_ne!(h.render().data, silence.data, "{style:?}");
        h.widget.set_level(0.);
        wait(&mut h, 30_000.);
        assert!(!h.is_tick_armed(), "{style:?}: silence again");
    }
}

#[test]
fn a_waveform_can_open_in_the_middle_of_a_call() {
    let wave = Waveform::new().with_past([0.1, 0.5, 0.9]);
    let past: Vec<f32> = wave.past().take(4).collect();
    assert_eq!(past, [0.9, 0.5, 0.1, 0.]);
}

#[test]
fn a_paused_waveform_keeps_its_picture() {
    let mut h = host(Waveform::new(), 400, 120);
    h.widget.set_level(0.8);
    h.dispatch(&nudge());
    wait(&mut h, 600.);
    h.widget.set_paused(true);
    h.dispatch(&nudge());
    let before = h.render();
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed());
    assert_eq!(h.render().data, before.data);
}

// ----------------------------------------------------------------- SoundTrack

fn track() -> SoundTrack {
    let peaks = (0..200).map(|i| (i as f32 * 0.3).sin().abs()).collect();
    SoundTrack::new(peaks, Duration::from_secs(100))
}

#[test]
fn a_sound_track_passes_the_probe_in_every_setting() {
    audit(420, 120, track);
    audit(260, 120, track);
    audit(420, 120, || SoundTrack::new(Vec::new(), Duration::ZERO));
    audit(420, 120, || track().with_play_button(false));
}

#[test]
fn a_sound_track_is_played_and_sought_by_mouse() {
    let mut h = host(track(), 420, 80);
    let play = at(&mut h, "Play").center();
    click(&mut h, play);
    assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Play));
    let r = h.layout().bounds;
    drag(
        &mut h,
        Point::new(r.x + 80., r.center().y),
        Point::new(r.right() + 40., r.center().y),
    );
    assert_eq!(
        h.widget.take_event(),
        Some(SoundTrackEvent::Seek(Duration::from_secs(100))),
        "dragging past the end stops there, with one event"
    );
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn a_sound_track_is_played_and_sought_by_keyboard() {
    let mut h = host(track(), 420, 80);
    tab(&mut h);
    h.dispatch(&key(Key::Character(' ')));
    assert_eq!(h.widget.take_event(), Some(SoundTrackEvent::Play));
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.position(), Duration::from_secs(5));
    h.dispatch(&key(Key::End));
    assert_eq!(h.widget.position(), Duration::from_secs(100));
    h.dispatch(&key(Key::Home));
    assert_eq!(h.widget.position(), Duration::ZERO);
}

#[test]
fn a_disabled_sound_track_does_nothing() {
    let mut h = host(track(), 420, 80);
    h.widget.set_disabled(true);
    let r = h.layout().bounds;
    click(&mut h, r.center());
    click(&mut h, Point::new(r.x + 10., r.center().y));
    assert_eq!(h.widget.take_event(), None);
}

// --------------------------------------------------------------- RecordButton

#[test]
fn a_record_button_passes_the_probe_in_every_setting() {
    audit(240, 200, RecordButton::new);
    audit(240, 200, || {
        let mut b = RecordButton::new().with_limit(Duration::from_secs(30));
        b.start();
        b
    });
    audit(240, 200, || {
        let mut b = RecordButton::new().with_caption(false);
        b.set_disabled(true);
        b
    });
}

#[test]
fn a_tap_records_until_the_next_tap() {
    let mut h = host(RecordButton::new(), 240, 200);
    let p = Point::new(120., 45.);
    click(&mut h, p);
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Started));
    wait(&mut h, 1600.);
    assert!(h.widget.is_recording());
    click(&mut h, p);
    let Some(RecordEvent::Stopped(long)) = h.widget.take_event() else {
        panic!("it stops")
    };
    assert!((long.as_secs_f32() - 1.6).abs() < 0.05, "{long:?}");
}

#[test]
fn holding_records_until_the_button_is_let_go() {
    let mut h = host(RecordButton::new(), 240, 200);
    let p = Point::new(120., 45.);
    h.dispatch(&down(p));
    wait(&mut h, 800.);
    h.dispatch(&up(p));
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Started));
    assert!(matches!(
        h.widget.take_event(),
        Some(RecordEvent::Stopped(_))
    ));
}

#[test]
fn sliding_away_or_escape_throws_the_recording_away() {
    let p = Point::new(120., 45.);
    let hold = RecordButton::new().with_mode(RecordMode::Hold);
    let mut h = host(hold, 240, 200);
    h.dispatch(&down(p));
    wait(&mut h, 800.);
    h.dispatch(&Event::PointerMove(Point::new(10., 45.)));
    h.dispatch(&up(Point::new(10., 45.)));
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Started));
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Cancelled));

    let mut h = host(RecordButton::new(), 240, 200);
    tab(&mut h);
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert!(h.widget.is_recording());
    h.dispatch(&key(Key::Escape));
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Started));
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Cancelled));
}

#[test]
fn a_held_space_bar_talks_and_repeats_do_not_stop_it() {
    let mut h = host(RecordButton::new(), 240, 200);
    tab(&mut h);
    for _ in 0..6 {
        h.dispatch(&key(Key::Character(' ')));
        wait(&mut h, 120.);
    }
    assert!(h.widget.is_recording());
    h.dispatch(&key_up(Key::Character(' ')));
    assert!(!h.widget.is_recording());
}

#[test]
fn a_recording_ends_at_its_limit_also_without_motion() {
    let button = RecordButton::new().with_limit(Duration::from_secs(2));
    let mut h = still(button, 240, 200);
    h.widget.start();
    h.dispatch(&nudge());
    wait(&mut h, 2500.);
    assert_eq!(h.widget.take_event(), Some(RecordEvent::Started));
    assert_eq!(
        h.widget.take_event(),
        Some(RecordEvent::Stopped(Duration::from_secs(2)))
    );
    assert!(!h.is_tick_armed());
}

#[test]
fn a_press_through_a_screen_reader_starts_and_stops() {
    let mut h = host(RecordButton::new(), 240, 200);
    h.layout();
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(h.widget.is_recording());
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(!h.widget.is_recording());
}

// --------------------------------------------------------------- LiveCaptions

fn captions() -> LiveCaptions {
    let words = "Every word lights up at the moment it is spoken and the lines move on by \
                 themselves so that a person can follow along without losing the place";
    LiveCaptions::new(words.split(' ').enumerate().map(|(i, word)| {
        let from = i as u64 * 300;
        CaptionWord::new(word, from, from + 260)
    }))
    .with_lines(2)
}

#[test]
fn captions_pass_the_probe_in_every_setting() {
    audit(420, 140, captions);
    audit(420, 140, || LiveCaptions::new([]));
}

#[test]
fn captions_show_the_spoken_word_and_move_on() {
    let mut h = host(captions(), 300, 100);
    h.dispatch(&nudge());
    assert!(!h.is_tick_armed());
    h.widget.set_time(Duration::from_millis(1000));
    assert_eq!(h.widget.current(), Some(3));
    let start = h.render();
    h.widget.set_time(Duration::from_millis(6000));
    h.dispatch(&nudge());
    wait(&mut h, 1200.);
    assert_ne!(h.render().data, start.data);
    assert!(!h.is_tick_armed(), "the lines have arrived");
}

#[test]
fn a_phrase_wider_than_the_captions_goes_on_in_the_next_line() {
    // What a source that tells no single words sends, and a language without spaces.
    let phrases = [
        "So the whole coast lay in front of us and nobody said a word for a while",
        "\u{6d77}\u{5cb8}\u{304c}\u{76ee}\u{306e}\u{524d}\u{306b}\u{5e83}\u{304c}\u{308a}\u{3001}\u{8ab0}\u{3082}\u{4f55}\u{3082}\u{8a00}\u{308f}\u{306a}\u{304b}\u{3063}\u{305f}\u{3002}",
    ];
    for phrase in phrases {
        let words = [
            CaptionWord::new(phrase, 0, 4_000),
            CaptionWord::new("Then everybody laughed", 4_000, 4_300),
        ];
        let mut h = still(LiveCaptions::new(words).with_lines(2), 260, 120);
        h.layout();
        // The second line belongs to the phrase too.
        click(&mut h, Point::new(40., 34. + 34.));
        assert_eq!(h.widget.take_seek(), Some(Duration::ZERO), "{phrase}");
        // Near its end the captions have moved on to the lines that are said now.
        let start = h.render();
        h.widget.set_time(Duration::from_millis(3_900));
        h.dispatch(&nudge());
        assert_ne!(h.render().data, start.data);
        // Down from the phrase is the next word, not the same one again.
        tab(&mut h);
        h.dispatch(&key(Key::ArrowDown));
        h.dispatch(&key(Key::Enter));
        assert_eq!(h.widget.take_seek(), Some(Duration::from_millis(4_000)));
    }
}

#[test]
fn a_word_takes_the_sound_to_its_place() {
    let mut h = host(captions(), 420, 140);
    h.layout();
    click(&mut h, Point::new(30., 34.));
    assert_eq!(h.widget.take_seek(), Some(Duration::ZERO));
    tab(&mut h);
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Enter));
    let to = h.widget.take_seek();
    assert!(to.is_some_and(|to| to > Duration::ZERO), "{to:?}");
}
