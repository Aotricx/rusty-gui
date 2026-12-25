//! The orb and everything else that shows sound, each with something to try.
use super::sound;
use rusty_gui::{
    AccessAction, CaptionWord, LiveCaptions, RecordButton, RecordEvent, Router, SoundTrack,
    SoundTrackEvent, Waveform, WaveformStyle,
    files::PickedFile,
    input::RouteItem,
    media::{self, Playback, Player, PlayerCommand, Spectrum},
    prelude::*,
};
use std::time::Duration;

/// Widgets below each other, and the script that ties them together.
pub struct Stage<S> {
    id: WidgetId,
    pub parts: S,
    rects: Vec<Rect>,
    router: Router<usize>,
    play: fn(&mut S, f32) -> bool,
    runs: fn(&S) -> bool,
}
/// The widgets of a [`Stage`], in the order they are shown.
pub trait Parts {
    fn all(&self) -> Vec<&dyn Widget>;
    fn all_mut(&mut self) -> Vec<&mut dyn Widget>;
}
impl<S: Parts> Stage<S> {
    pub fn new(parts: S, play: fn(&mut S, f32) -> bool, runs: fn(&S) -> bool) -> Self {
        Self {
            id: WidgetId::next(),
            parts,
            rects: Vec::new(),
            router: Router::new(),
            play,
            runs,
        }
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let all = self.parts.all();
        let focus = self.router.focused().and_then(|i| all.get(*i));
        self.router.paint_ctx(self.id, focus.map(|w| w.id()), ctx)
    }
    fn after(&mut self, mut r: EventResponse, dt: f32) -> EventResponse {
        r.needs_repaint |= (self.play)(&mut self.parts, dt);
        r.request_tick |= self.wants_tick();
        r
    }
    fn sizes(&self, width: f32, ctx: &UiContext<'_>) -> Vec<Size> {
        let room = Constraints::loose(Size::new(width, f32::INFINITY));
        (self.parts.all().iter())
            .map(|w| w.measure(room, ctx))
            .collect()
    }
}
impl<S: Parts> Widget for Stage<S> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        (self.runs)(&self.parts) || self.parts.all().iter().any(|w| w.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let sizes = self.sizes(c.max_width, ctx);
        let gap = ctx.theme.spacing.s4 * sizes.len().saturating_sub(1) as f32;
        let wide = sizes.iter().fold(0_f32, |m, s| m.max(s.width));
        let high = sizes.iter().map(|s| s.height).sum::<f32>();
        c.constrain(Size::new(wide, high + gap))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut y = r.y;
        self.rects.clear();
        for size in self.sizes(r.width, ctx) {
            let x = r.x + (r.width - size.width) * 0.5;
            self.rects.push(Rect::new(x, y, size.width, size.height));
            y += size.height + ctx.theme.spacing.s4;
        }
        let child = self.child(ctx);
        let nodes = (self.parts.all_mut().into_iter().zip(&self.rects))
            .map(|(w, r)| w.layout(*r, &child))
            .collect();
        LayoutNode::new(self.id, "Stage", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        for w in self.parts.all() {
            w.paint(c, &child);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut items: Vec<RouteItem<'_, usize>> = (self.parts.all_mut().into_iter())
            .zip(&self.rects)
            .enumerate()
            .map(|(i, (w, r))| RouteItem::leaf(i, *r, w))
            .collect();
        let r = self.router.route(self.id, &mut items, e, ctx);
        let dt = match e {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        self.after(r, dt)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        let mut response = EventResponse::IGNORED;
        for (i, w) in self.parts.all_mut().into_iter().enumerate() {
            let r = w.handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.router.set_focused(Some(i));
                }
                response = r;
                break;
            }
        }
        self.after(response, 0.)
    }
}

/// A tune, its waveform, and the player of the system once somebody presses play.
pub struct Song {
    samples: Vec<f32>,
    pub track: SoundTrack,
    player: Option<Player>,
    sound: Spectrum,
}
impl Song {
    fn new() -> Self {
        let samples = sound::tune();
        let length = Duration::from_secs_f32(samples.len() as f32 / sound::RATE as f32);
        Self {
            track: SoundTrack::new(media::peaks(&samples, 240), length).with_label("Small tune"),
            player: None,
            sound: Spectrum::new(sound::RATE),
            samples,
        }
    }
    /// Passes on what the person asked for, and follows the player. Whether that is to be seen.
    fn go_on(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self.track.take_event() {
            changed = true;
            let player = self.player.get_or_insert_with(|| {
                Player::open(&PickedFile::from_bytes(
                    "tune.wav",
                    sound::wav(&self.samples),
                ))
            });
            player.command(match event {
                SoundTrackEvent::Play => PlayerCommand::Play,
                SoundTrackEvent::Pause => PlayerCommand::Pause,
                SoundTrackEvent::Seek(to) => PlayerCommand::Seek(to),
            });
        }
        if self.track.is_playing() {
            if let Some(player) = &mut self.player {
                let status = player.status();
                if status.stage != media::PlayerStage::Opening && !status.waiting {
                    changed |= self.track.follow(&status);
                }
            }
            let at = (self.track.position().as_secs_f32() * sound::RATE as f32) as usize;
            let from = at.saturating_sub(1024);
            self.sound
                .push(&self.samples[from.min(self.samples.len())..at.min(self.samples.len())]);
        }
        changed
    }
}

/// The orb with a switch for every state and look, a voice and a tune.
pub struct Studio {
    pub orb: Orb,
    states: Tabs,
    styles: SegmentedControl,
    song: Song,
    ms: f32,
}
impl Parts for Studio {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.orb, &self.states, &self.styles, &self.song.track]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![
            &mut self.orb,
            &mut self.states,
            &mut self.styles,
            &mut self.song.track,
        ]
    }
}
fn state_tabs(state: OrbState) -> Tabs {
    let states = OrbState::ALL.map(|s| TabItem::new(s.label(), s.label()));
    Tabs::new(states.into())
        .with_columns(3)
        .with_selected(state.label())
        .with_label("State")
}
pub fn studio() -> Stage<Studio> {
    let state = OrbState::Speaking;
    let styles = OrbStyle::ALL.map(|s| SegmentOption::new(s.label(), s.label()));
    let parts = Studio {
        orb: Orb::new().with_size(OrbSize::Xl).with_state(state),
        states: state_tabs(state),
        styles: SegmentedControl::new(styles.into()),
        song: Song::new(),
        // A loud moment, for a picture that stands still.
        ms: NOW,
    };
    let play = |s: &mut Studio, dt: f32| {
        let mut changed = false;
        s.ms += dt;
        if s.states.take_changed() {
            let state = OrbState::ALL.map(|o| (o.label(), o));
            let to = state.iter().find(|o| Some(o.0) == s.states.selected());
            s.orb.set_state(to.map_or(OrbState::Idle, |o| o.1));
            changed = true;
        }
        if s.styles.take_changed() {
            let to = OrbStyle::ALL
                .into_iter()
                .find(|o| Some(o.label()) == s.styles.selected());
            s.orb.set_style(to.unwrap_or_default());
            changed = true;
        }
        let before = s.song.track.is_playing();
        changed |= s.song.go_on();
        if s.song.track.is_playing() {
            s.orb.hear(&s.song.sound);
            if !before && s.orb.state() != OrbState::Speaking {
                s.orb.set_state(OrbState::Speaking);
                s.states = state_tabs(OrbState::Speaking);
            }
        } else {
            s.orb.set_level(sound::speech(s.ms));
            s.orb.set_bands(&sound::vowels(s.ms));
        }
        changed
    };
    let runs = |s: &Studio| s.song.track.is_playing();
    let mut stage = Stage::new(parts, play, runs);
    (stage.play)(&mut stage.parts, 0.);
    stage
}

/// A waveform that hears the voice.
pub struct Heard {
    pub wave: Waveform,
    ms: f32,
    /// Whether it speaks without end, or stands still.
    speaks: bool,
}
impl Parts for Heard {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.wave]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.wave]
    }
}
/// A loud moment of the voice, for pictures that stand still.
const NOW: f32 = 22_270.;
fn heard(style: WaveformStyle) -> Stage<Heard> {
    // It opens in the middle of a sentence.
    let past = (0..256).map(|i| sound::speech(NOW - (255 - i) as f32 * 55.) * 0.8);
    let wave = Waveform::new().with_style(style).with_past(past);
    let wave = wave.with_label("Microphone");
    let parts = Heard {
        wave,
        ms: NOW,
        speaks: true,
    };
    let play = |s: &mut Heard, dt: f32| {
        s.ms += dt;
        if s.speaks && dt > 0. {
            let mut sound = Spectrum::new(16_000);
            // A few samples of the voice, as a microphone would give them.
            let loud = sound::speech(s.ms) * 0.42;
            let pitch = 0.06 + 0.03 * (s.ms / 700.).sin();
            let block: [f32; 1024] = std::array::from_fn(|i| {
                let x = i as f32 * pitch;
                loud * (0.6 * x.sin() + 0.35 * (3. * x).sin() + 0.3 * (9.1 * x).sin())
            });
            sound.push(&block);
            s.wave.hear(&sound);
        }
        false
    };
    Stage::new(parts, play, |_| false)
}
pub fn bars() -> Stage<Heard> {
    heard(WaveformStyle::Bars)
}
pub fn mirrored() -> Stage<Heard> {
    heard(WaveformStyle::Mirrored)
}
pub fn line() -> Stage<Heard> {
    heard(WaveformStyle::Line)
}
pub fn circular() -> Stage<Heard> {
    heard(WaveformStyle::Circular)
}

/// A recording that plays with the player of the system.
pub struct Note(Song);
impl Parts for Note {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.0.track]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.0.track]
    }
}
pub fn note() -> Stage<Note> {
    let mut song = Song::new();
    song.track.set_position(Duration::from_millis(3_100));
    Stage::new(Note(song), |s, _| s.0.go_on(), |s| s.0.track.is_playing())
}

/// A button to record with, and what it hears.
pub struct Recorder {
    pub button: RecordButton,
    wave: Waveform,
    said: Badge,
}
impl Parts for Recorder {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.wave, &self.button, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.wave, &mut self.button, &mut self.said]
    }
}
pub fn recorder() -> Stage<Recorder> {
    let parts = Recorder {
        button: RecordButton::new().with_limit(Duration::from_secs(30)),
        wave: Waveform::new().with_label("Microphone").with_height(40.),
        said: Badge::new("Nothing recorded"),
    };
    let play = |s: &mut Recorder, _| {
        let mut changed = false;
        while let Some(event) = s.button.take_event() {
            s.said = Badge::new(match event {
                RecordEvent::Started => {
                    s.wave.clear();
                    "Recording".to_owned()
                }
                RecordEvent::Stopped(long) => format!("Kept {:.1} s", long.as_secs_f32()),
                RecordEvent::Cancelled => "Thrown away".to_owned(),
            });
            changed = true;
        }
        // No microphone is opened here: the voice is made up.
        let loud = if s.button.is_recording() {
            sound::speech(s.button.elapsed().as_secs_f32() * 1000.)
        } else {
            0.
        };
        s.button.set_level(loud);
        s.wave.set_level(loud);
        changed
    };
    Stage::new(parts, play, |_| false)
}

const TEXT: &str = "Low tide is at noon today, so the reef will be open for three hours. \
    Start at the north end, keep the sun behind you, and be back at the boat before two.";

/// Captions with a voice nobody hears.
pub struct Spoken {
    pub captions: LiveCaptions,
    talk: Button,
    ms: f32,
    talking: bool,
}
impl Parts for Spoken {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.captions, &self.talk]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.captions, &mut self.talk]
    }
}
fn talk_button(on: bool) -> Button {
    Button::new(if on { "Pause" } else { "Read aloud" }).with_variant(ButtonVariant::Secondary)
}
pub fn captions() -> Stage<Spoken> {
    let mut at = 0;
    let words = TEXT.split_whitespace().map(|word| {
        let long = 110 + word.len() as u64 * 45;
        let start = at;
        at += long + if word.ends_with(['.', ',']) { 260 } else { 40 };
        CaptionWord::new(word, start, start + long)
    });
    let mut captions = LiveCaptions::new(words);
    captions.set_time(Duration::from_millis(2_640));
    let parts = Spoken {
        captions,
        talk: talk_button(false),
        ms: 2_640.,
        talking: false,
    };
    let play = |s: &mut Spoken, dt: f32| {
        let mut changed = false;
        if s.talk.was_clicked() {
            s.talking = !s.talking;
            let end = s
                .captions
                .words()
                .last()
                .map_or(0., |w| w.end.as_secs_f32());
            if s.talking && s.ms >= end * 1000. {
                s.ms = 0.;
            }
            s.talk = talk_button(s.talking);
            changed = true;
        }
        if let Some(to) = s.captions.take_seek() {
            s.ms = to.as_secs_f32() * 1000.;
        }
        if s.talking {
            s.ms += dt;
            s.captions.set_time(Duration::from_secs_f32(s.ms / 1000.));
            changed = true;
            if s.captions
                .words()
                .last()
                .is_some_and(|w| w.end <= s.captions.time())
            {
                s.talking = false;
                s.talk = talk_button(false);
            }
        }
        changed
    };
    Stage::new(parts, play, |s| s.talking)
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 8] = [
    ("orb", || Box::new(studio())),
    ("recorder", || Box::new(recorder())),
    ("waveform-mirrored", || Box::new(mirrored())),
    ("sound-track", || Box::new(note())),
    ("waveform-bars", || Box::new(bars())),
    ("live-captions", || Box::new(captions())),
    ("waveform-line", || Box::new(line())),
    ("waveform-circular", || Box::new(circular())),
];
