//! Controls and picture for anything that plays. See [`MediaPlayer`].
use super::{
    ActivityState, ButtonVariant,
    agent::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width, wrapped},
    icon::symbol,
    slider,
};
use crate::{
    AccessActionKind, AccessRole, AccessValue, Canvas, Color, CornerRadii, Event, EventResponse,
    IconName, Key, MouseButton, Point, Rect, Semantics, Theme, ThemeMode, UiContext,
    files::PickedFile,
    image::ImageData,
    input::CursorIcon,
    media::{Captions, Playback, Player, PlayerCommand, PlayerStage, PlayerStatus},
    platform::portable::calls::{Ask, tell},
};
use std::{collections::VecDeque, sync::Arc, time::Duration};

const PLAY: u64 = 1;
const TRACK: u64 = 2;
const MUTE: u64 = 3;
const VOLUME: u64 = 4;
const RATE: u64 = 5;
const FULL: u64 = 6;
/// Text that is only read aloud.
const PICTURE: u64 = 7;
const CAPTIONS: u64 = 8;
const SHOW: u64 = 9;

const RATES: [f32; 6] = [1., 1.25, 1.5, 2., 0.5, 0.75];
const HOP: Duration = Duration::from_secs(5);
/// A short wait is not worth a word.
const PATIENCE_MS: f32 = 300.;
/// How long the controls stay over a film that has the whole screen of a phone.
const STAY_MS: f32 = 3000.;

/// What the owner of a [`MediaPlayer`] may want to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaPlayerEvent {
    /// The person wants the whole screen, or to leave it. Give the widget all of the window and set
    /// it with [`WindowAction::SetFullscreen`](crate::window::WindowAction::SetFullscreen). On a phone
    /// giving it the window is enough: the bars of the system go by themselves, a wide film turns
    /// the screen, and the gesture that goes back leaves it.
    FullScreen(bool),
    /// It came to the end.
    Ended,
    /// It cannot be played, for this reason. The widget shows it as well.
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Track,
    Volume,
}

/// Plays a video or a sound: its picture, a line to move along, volume, speed and an optional button
/// for the whole screen.
///
/// The picture is a part of the scene like everything else, also in a browser, so menus and dialogs
/// lie over it. What plays is any [`Playback`], usually a [`Player`].
///
/// Space or K starts and stops, the left and right arrows move by five seconds and J and L by ten, up
/// and down change the volume, M mutes, `<` and `>` change the speed, C shows the captions and F asks
/// for the whole screen.
///
/// ```no_run
/// use rusty_gui::{files::PickedFile, widgets::MediaPlayer};
///
/// let film = PickedFile::from_path("reef.webm")?;
/// let player = MediaPlayer::open("Reef at noon", &film);
/// # Ok::<(), rusty_gui::files::FileError>(())
/// ```
pub struct MediaPlayer {
    shell: Shell,
    title: String,
    playback: Box<dyn Playback>,
    status: PlayerStatus,
    picture: Option<Arc<ImageData>>,
    /// Whether pictures are expected before the file says so.
    video: bool,
    volume: f32,
    muted: bool,
    rate: f32,
    full_button: bool,
    full: bool,
    /// What each is called, and its words.
    captions: Vec<(String, Captions)>,
    /// The one that is shown.
    caption: Option<usize>,
    /// Its words at this moment.
    words: Option<String>,
    drag: Option<Drag>,
    /// Where the thumb is held.
    held: Option<Duration>,
    /// Running before the thumb was taken.
    resume: bool,
    waited: f32,
    /// Since the controls over a film were touched, in ms.
    idle: f32,
    stage: Rect,
    /// Where the controls lie over the picture.
    band: Rect,
    track: Rect,
    level: Rect,
    /// Room beside the lines for half a thumb.
    edge: f32,
    asked: (u32, u32),
    events: VecDeque<MediaPlayerEvent>,
}
impl std::fmt::Debug for MediaPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPlayer")
            .field("title", &self.title)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl MediaPlayer {
    /// Controls `playback`. The title names it for a screen reader, and stands above a sound.
    #[must_use]
    pub fn new(title: impl Into<String>, playback: impl Playback + 'static) -> Self {
        let title = title.into();
        let mut playback: Box<dyn Playback> = Box::new(playback);
        playback.titled(&title);
        let status = playback.status();
        let picture = playback.picture();
        let mut shell = Shell::new();
        shell.nav.focus_on(PLAY);
        Self {
            shell,
            title,
            playback,
            status,
            picture,
            video: true,
            volume: 1.,
            muted: false,
            rate: 1.,
            full_button: false,
            full: false,
            captions: Vec::new(),
            caption: None,
            words: None,
            drag: None,
            held: None,
            resume: false,
            waited: 0.,
            idle: 0.,
            stage: Rect::ZERO,
            band: Rect::ZERO,
            track: Rect::ZERO,
            level: Rect::ZERO,
            edge: 0.,
            asked: (0, 0),
            events: VecDeque::new(),
        }
    }
    /// Plays a file with the decoders of the system or the browser.
    #[must_use]
    pub fn open(title: impl Into<String>, file: &PickedFile) -> Self {
        Self::new(title, Player::open(file))
    }
    /// Says before the file is open that it has no pictures, so that no room is kept for them.
    #[must_use]
    pub fn sound_only(mut self) -> Self {
        self.video = false;
        self
    }
    /// Offers captions, called by their language or what else they are. A button turns them on, and
    /// goes through them when there are several.
    #[must_use]
    pub fn with_captions(mut self, name: impl Into<String>, captions: Captions) -> Self {
        self.add_captions(name, captions);
        self
    }
    /// [`Self::with_captions`] for captions that come later.
    pub fn add_captions(&mut self, name: impl Into<String>, captions: Captions) {
        if !captions.is_empty() {
            self.captions.push((name.into(), captions));
        }
    }
    /// Shows the captions with this number, in the order they were added, or none.
    pub fn show_captions(&mut self, which: Option<usize>) {
        self.caption = which.filter(|n| *n < self.captions.len());
        self.words = self.words_at(self.at());
    }
    /// The number of the captions that are shown, also after the person changed it.
    #[must_use]
    pub fn captions_shown(&self) -> Option<usize> {
        self.caption
    }
    /// Adds the button for the whole screen. The owner does it when
    /// [`MediaPlayerEvent::FullScreen`] comes.
    #[must_use]
    pub fn with_full_screen(mut self) -> Self {
        self.full_button = true;
        self
    }
    /// Starts it. A browser allows sound only while a press or a key is handled.
    pub fn play(&mut self) {
        self.playback.command(PlayerCommand::Play);
        self.refresh();
    }
    /// Stops it where it is.
    pub fn pause(&mut self) {
        self.playback.command(PlayerCommand::Pause);
        self.refresh();
    }
    /// Goes to a time.
    pub fn seek(&mut self, to: Duration) {
        let to = to.min(self.status.length.unwrap_or(Duration::MAX));
        self.playback.command(PlayerCommand::Seek(to));
        self.refresh();
    }
    /// How loud, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        if volume.is_finite() {
            self.volume = volume.clamp(0., 1.);
            self.muted = false;
            self.tell_volume();
        }
    }
    /// Makes it silent, or as loud as before. A browser lets a film start by itself only when it is
    /// silent.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.tell_volume();
    }
    /// How fast it plays, 1 as it was made. From a quarter to four times.
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() {
            self.set_rate(speed.clamp(0.25, 4.));
        }
    }
    /// How fast it plays, also after the person changed it.
    #[must_use]
    pub fn speed(&self) -> f32 {
        self.rate
    }
    /// The volume that is set, also while it is muted.
    #[must_use]
    pub fn volume(&self) -> f32 {
        self.volume
    }
    /// Whether it is silent.
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.muted
    }
    /// Says whether the owner shows it on the whole screen, after the window changed by itself.
    pub fn set_full_screen(&mut self, full: bool) {
        self.fill(full);
    }
    /// What it does, and how far it is.
    #[must_use]
    pub fn status(&self) -> &PlayerStatus {
        &self.status
    }
    /// The next thing that happened.
    pub fn take_event(&mut self) -> Option<MediaPlayerEvent> {
        self.events.pop_front()
    }

    fn tell_volume(&mut self) {
        let volume = if self.muted { 0. } else { self.volume };
        self.playback.command(PlayerCommand::Volume(volume));
    }
    fn words_at(&self, time: Duration) -> Option<String> {
        let (_, captions) = self.captions.get(self.caption?)?;
        captions.at(time)
    }
    /// The next captions, or none after the last.
    fn next_captions(&mut self) -> EventResponse {
        if self.captions.is_empty() {
            return EventResponse::IGNORED;
        }
        self.show_captions(Some(self.caption.map_or(0, |n| n + 1)));
        EventResponse::HANDLED_REPAINT
    }
    fn has_picture(&self) -> bool {
        match self.status.stage {
            PlayerStage::Opening => self.video,
            PlayerStage::Failed(_) => self.video || self.status.size.is_some(),
            _ => self.status.size.is_some(),
        }
    }
    fn running(&self) -> bool {
        self.status.stage == PlayerStage::Playing
    }
    fn usable(&self) -> bool {
        !matches!(self.status.stage, PlayerStage::Failed(_))
    }
    /// The time that is shown: where the thumb is held, or where it plays.
    fn at(&self) -> Duration {
        self.held.unwrap_or(self.status.at)
    }
    /// Asks what it does now. Whether anything a person sees has changed.
    fn refresh(&mut self) -> bool {
        let status = self.playback.status();
        let picture = self.playback.picture();
        let at = status.at;
        let new_picture = match (&self.picture, &picture) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (a, b) => a.is_some() != b.is_some(),
        };
        if status.stage != self.status.stage {
            match &status.stage {
                PlayerStage::Ended => self.events.push_back(MediaPlayerEvent::Ended),
                PlayerStage::Failed(why) => {
                    self.events.push_back(MediaPlayerEvent::Failed(why.clone()));
                }
                _ => {}
            }
        }
        // The thumb moves by a part of a pixel for each frame. Without pictures it is enough to
        // follow it as far as it can be seen.
        let step = match status.length {
            Some(length) if self.track.width > 0. => length.div_f32(self.track.width * 2.),
            _ => Duration::from_secs(1),
        }
        .min(Duration::from_secs(1));
        let moved = status.at.abs_diff(self.status.at) >= step
            || status.at.as_secs() != self.status.at.as_secs();
        let changed = new_picture
            || moved
            || PlayerStatus {
                at: self.status.at,
                ..status.clone()
            } != self.status;
        if changed {
            self.status = status;
            self.picture = picture;
        }
        let words = self.words_at(self.held.unwrap_or(at));
        let said = words != self.words;
        self.words = words;
        changed || said
    }
    fn toggle(&mut self) -> EventResponse {
        if !self.usable() {
            return EventResponse::IGNORED;
        }
        if self.running() {
            self.pause();
        } else {
            self.play();
        }
        ticking()
    }
    /// Moves by `by`, forwards or back.
    fn hop(&mut self, by: Duration, on: bool) -> EventResponse {
        let at = self.status.at;
        self.seek(if on {
            at.saturating_add(by)
        } else {
            at.saturating_sub(by)
        });
        ticking()
    }
    fn louder(&mut self, by: f32) -> EventResponse {
        let from = if self.muted { 0. } else { self.volume };
        self.set_volume(((from + by) * 20.).round() / 20.);
        EventResponse::HANDLED_REPAINT
    }
    fn mute(&mut self) -> EventResponse {
        if self.volume == 0. {
            self.volume = 0.5;
            self.muted = false;
        } else {
            self.muted = !self.muted;
        }
        self.tell_volume();
        EventResponse::HANDLED_REPAINT
    }
    fn set_rate(&mut self, rate: f32) -> EventResponse {
        self.rate = rate;
        self.playback.command(PlayerCommand::Rate(rate));
        ticking()
    }
    /// The next faster or slower speed.
    fn faster(&mut self, on: bool) -> EventResponse {
        let mut all = RATES;
        all.sort_by(f32::total_cmp);
        let now = all.iter().position(|r| *r == self.rate).unwrap_or(2);
        let next = if on { now + 1 } else { now.saturating_sub(1) };
        self.set_rate(all[next.min(all.len() - 1)])
    }
    fn full_screen(&mut self, full: bool) -> EventResponse {
        if !self.full_button {
            return EventResponse::IGNORED;
        }
        self.fill(full);
        self.events.push_back(MediaPlayerEvent::FullScreen(full));
        EventResponse::HANDLED_REPAINT
    }
    fn fill(&mut self, full: bool) {
        if full == self.full {
            return;
        }
        self.full = full;
        self.idle = 0.;
        let how = match self.status.size {
            _ if !full => 0,
            Some((w, h)) if h >= w => 2,
            _ => 1,
        };
        tell(Ask::Screen, how);
    }
    /// Whether the picture has the whole screen of a phone, with the controls over it.
    fn immersed(&self, ctx: &UiContext<'_>) -> bool {
        self.full && ctx.compact && self.has_picture()
    }
    /// Whether they went, since nobody needs them.
    fn bare(&self, ctx: &UiContext<'_>) -> bool {
        self.immersed(ctx) && self.running() && self.drag.is_none() && self.idle >= STAY_MS
    }
    /// The picture on all of the screen, and the controls at its lower edge.
    fn draw_whole(&self, doc: &mut Doc, all: Rect, ctx: &UiContext<'_>) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        doc.rect(all, 0., Some(Color::BLACK), None);
        if self.bare(ctx) {
            self.draw_stage(doc, all, all.height, ctx);
            doc.stop(Stop::new(SHOW, all, "Show controls"));
            return;
        }
        let safe = crate::overlay::safe_area();
        let inner = all.inset(crate::Insets {
            top: 0.,
            right: safe.right + s.s2,
            bottom: safe.bottom,
            left: safe.left + s.s2,
        });
        let high = self.below(inner.width, ctx);
        let y = (inner.bottom() - high).max(all.y);
        self.draw_stage(doc, all, y - all.y, ctx);
        let band = Rect::new(all.x, y, all.width, all.bottom() - y);
        doc.rect(band, 0., Some(t.palette.surface), None);
        let area = Rect::new(inner.x, y + s.s1, inner.width, high - s.s1 * 2.);
        self.controls(doc, area, ctx);
    }
    /// Follows the pointer along the line or the volume.
    fn drag_to(&mut self, x: f32) {
        let edge = self.edge;
        let part = |r: Rect| ((x - r.x - edge) / (r.width - edge * 2.).max(1.)).clamp(0., 1.);
        match self.drag {
            Some(Drag::Volume) => self.set_volume(part(self.level)),
            Some(Drag::Track) => {
                if let Some(length) = self.status.length {
                    let to = length.mul_f32(part(self.track)).min(length);
                    if self.held != Some(to) {
                        self.held = Some(to);
                        self.seek(to);
                    }
                }
            }
            None => {}
        }
    }
    fn let_go(&mut self) -> bool {
        let had = self.drag.take();
        self.held = None;
        if had == Some(Drag::Track) && std::mem::take(&mut self.resume) {
            self.play();
        }
        had.is_some()
    }
    fn keyed(&mut self, key: Key, shift: bool, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let on = self.shell.nav.focus_key(ctx, self.shell.id);
        let slides = matches!(on, Some(TRACK | VOLUME));
        Some(match key {
            Key::Character(' ') if slides || on.is_none() => self.toggle(),
            Key::Character('k' | 'K') => self.toggle(),
            Key::ArrowLeft | Key::ArrowRight if on == Some(VOLUME) => {
                self.louder(if key == Key::ArrowRight { 0.05 } else { -0.05 })
            }
            Key::ArrowLeft | Key::ArrowRight => self.hop(HOP, key == Key::ArrowRight),
            Key::ArrowUp => self.louder(0.05),
            Key::ArrowDown => self.louder(-0.05),
            Key::Character('j' | 'J') => self.hop(HOP * 2, false),
            Key::Character('l' | 'L') => self.hop(HOP * 2, true),
            Key::Home if on == Some(VOLUME) => self.louder(-1.),
            Key::End if on == Some(VOLUME) => self.louder(1.),
            Key::Home => {
                self.seek(Duration::ZERO);
                ticking()
            }
            Key::End => {
                self.seek(self.status.length?);
                ticking()
            }
            Key::Character('m' | 'M') => self.mute(),
            Key::Character('c' | 'C') if !self.captions.is_empty() => self.next_captions(),
            Key::Character('f' | 'F') if self.full_button => self.full_screen(!self.full),
            Key::Escape if self.full => self.full_screen(false),
            Key::Character('>') => self.faster(true),
            Key::Character('<') => self.faster(false),
            Key::Character('.') if shift => self.faster(true),
            Key::Character(',') if shift => self.faster(false),
            _ => return None,
        })
    }

    /// The picture, and what is said instead of one. The captions keep to the upper `clear` of it.
    fn draw_stage(&self, doc: &mut Doc, stage: Rect, clear: f32, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let m = metrics(ctx);
        let whole = self.immersed(ctx);
        if !whole {
            doc.rect(stage, t.radii.md, Some(t.palette.surface_sunken), None);
        }
        if let Some(image) = &self.picture {
            let (w, h) = self.status.size.unwrap_or((image.width(), image.height()));
            let place = inside(stage, w as f32, h as f32);
            let image = image.clone();
            let radii = if whole {
                CornerRadii::ZERO
            } else if place.width >= stage.width - 1. && place.height >= stage.height - 1. {
                CornerRadii::all(t.radii.md)
            } else {
                CornerRadii::ZERO
            };
            doc.draw(move |c: &mut Canvas<'_>, _| {
                c.draw_shared_image(&image, place, place, radii, 1.);
            });
        }
        let converted = self.converted();
        let kind = match &self.status.stage {
            PlayerStage::Failed(_) => String::new(),
            PlayerStage::Opening => match &converted {
                Some(words) => format!(", {}", words.to_lowercase()),
                None => ", opening".into(),
            },
            _ if self.waited > PATIENCE_MS => ", loading".into(),
            _ => String::new(),
        };
        let name = format!("Video: {}{kind}", self.title);
        doc.stop(Stop::new(PICTURE, stage, name).passive(AccessRole::Image));
        let spoken = Rect::new(stage.x, stage.y, stage.width, clear);
        self.draw_words(doc, spoken, ctx);
        let center = stage.center();
        let side = t.control_heights.touch.min(stage.height);
        let disc = Rect::new(center.x - side * 0.5, center.y - side * 0.5, side, side);
        match &self.status.stage {
            PlayerStage::Failed(why) => {
                let w = (stage.width - m.pad * 2.).min(t.spacing.s8 * 10.).max(0.);
                let h = super::agent::common::para_height(why, m.copy, w);
                let top = center.y - (m.icon + t.spacing.s2 + h) * 0.5;
                let icon = Rect::new(center.x - m.icon * 0.5, top, m.icon, m.icon);
                doc.icon(icon, IconName::AlertCircle, t.palette.danger);
                if text_width(why, m.copy) <= w {
                    let line = Rect::new(center.x - w * 0.5, icon.bottom() + t.spacing.s2, w, h);
                    doc.text_center(line, why, m.copy, t.palette.text);
                } else {
                    let x = center.x - w * 0.5;
                    doc.para(
                        x,
                        icon.bottom() + t.spacing.s2,
                        w,
                        why,
                        m.copy,
                        t.palette.text,
                    );
                }
            }
            PlayerStage::Opening | PlayerStage::Playing if self.waited > PATIENCE_MS => {
                self.disc(doc, disc, None, ctx);
                doc.status(center, ActivityState::Working);
                if let Some(words) = &converted {
                    let top = disc.bottom() + t.spacing.s2;
                    let line = Rect::new(stage.x, top, stage.width, m.row);
                    doc.text_center(line, words, m.copy, t.palette.muted);
                }
            }
            PlayerStage::Paused | PlayerStage::Ended if self.held.is_none() => {
                self.disc(doc, disc, Some(IconName::Play), ctx);
            }
            _ => {}
        }
    }
    /// How far a film is that is made ready first, once that takes a while.
    fn converted(&self) -> Option<String> {
        let percent = self.status.converted?;
        (self.waited > PATIENCE_MS).then(|| format!("Converting, {percent}%"))
    }
    /// The captions, below the middle, as large as the picture allows.
    fn draw_words(&self, doc: &mut Doc, stage: Rect, ctx: &UiContext<'_>) {
        let Some(words) = &self.words else { return };
        let t = ctx.theme;
        let s = t.spacing;
        let size = (stage.height * 0.05).clamp(metrics(ctx).copy, t.type_scale.display);
        let row = crate::font::line_height(size);
        let wide = stage.width - s.s4 * 2. - s.s2 * 2.;
        let words = crate::untrusted::display_text(words);
        let layout = wrapped(&words, size, wide.max(1.));
        // Too many lines for a small picture: the last ones matter.
        let room = ((stage.height - s.s2 * 2.) / row).max(0.) as usize;
        let skip = layout.lines.len().saturating_sub(room);
        let shown = layout.lines.len() - skip;
        let mut y = stage.bottom() - s.s2 - row * shown as f32;
        for line in &layout.lines[skip..] {
            let text = words[line.range.clone()].trim();
            let w = (text_width(text, size).ceil() + s.s2 * 2.).min(stage.width);
            let r = Rect::new(stage.center().x - w * 0.5, y, w, row);
            if !text.is_empty() {
                doc.rect(r, 0., Some(t.palette.surface), None);
                doc.text_center(r, text, size, t.palette.text);
            }
            y += row;
        }
    }
    /// A round place that can be read on any picture.
    fn disc(&self, doc: &mut Doc, r: Rect, icon: Option<IconName>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let edge = (t.border_width(), t.palette.border);
        doc.rect(r, r.height * 0.5, Some(t.palette.surface), Some(edge));
        if let Some(icon) = icon {
            let d = t.spacing.s4;
            let c = r.center();
            let ink = t.palette.text;
            let place = Rect::new(c.x - d * 0.5, c.y - d * 0.5, d, d);
            doc.draw(move |canvas, ctx| symbol(canvas, place, icon, ink, ctx));
        }
    }
    /// A line that is filled up to `part`, drawn as any slider.
    fn draw_line(&self, doc: &mut Doc, r: Rect, part: f32, key: u64, on: bool) {
        let held = self
            .drag
            .is_some_and(|d| (d == Drag::Track) == (key == TRACK));
        let hot = held || self.shell.nav.hover == Some(key);
        let part = part.clamp(0., 1.);
        doc.draw(move |c, ctx| slider::draw::<false>(c, ctx, r, part, [!on, hot, held]));
    }
    fn controls(&self, doc: &mut Doc, area: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let m = metrics(ctx);
        let (h, s) = (m.row, t.spacing);
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let usable = self.usable();
        // The line has a row of its own where a finger needs the room.
        let own_row = self.two_rows(area.width, ctx);
        let y = if own_row { area.y + h } else { area.y };
        let icon = |x: f32, key, icon, name: &str, short: &str| {
            Stop::new(key, Rect::new(x, y, h, h), name)
                .chrome(Chrome::Icon(icon))
                .shortcut(short)
        };
        let mut left = area.x;
        let mut right = area.right();
        let (sign, name) = if self.running() {
            (IconName::Pause, "Pause")
        } else if self.status.stage == PlayerStage::Ended {
            (IconName::Refresh, "Play again")
        } else {
            (IconName::Play, "Play")
        };
        doc.stop(icon(left, PLAY, sign, name, "Space").disabled(!usable));
        left += h + gap;

        let length = self.status.length;
        let now = clock(self.at(), length);
        let time = match length {
            Some(length) => format!("{now} / {}", clock(length, Some(length))),
            None => now,
        };
        // As wide as the widest time, so that nothing moves while it runs.
        let widest: String = time
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        let wide = text_width(&widest, m.label).ceil() + s.s1;
        doc.text(Rect::new(left, y, wide, h), &time, m.label, t.palette.muted);
        left += wide + gap;

        if self.full_button {
            right -= h;
            let (sign, name) = if self.full {
                (IconName::Minimize, "Leave full screen")
            } else {
                (IconName::Maximize, "Full screen")
            };
            doc.stop(icon(right, FULL, sign, name, "F"));
            right -= gap;
        }
        if !self.captions.is_empty() {
            right -= h;
            let shown = self.caption.and_then(|n| self.captions.get(n));
            let name = match shown {
                Some((name, _)) => format!("Captions, {name}"),
                None => "Captions, off".to_owned(),
            };
            let stop = icon(right, CAPTIONS, IconName::Captions, &name, "C");
            doc.stop(stop.semantics(Semantics::new(AccessRole::Button).pressed(shown.is_some())));
            if shown.is_some() {
                // A line says it without the color.
                let bar = Rect::new(right + s.s2, y + h - s.s1, h - s.s2 * 2., s.s0_5);
                doc.rect(bar, s.s0_5 * 0.5, Some(t.palette.accent), None);
            }
            right -= gap;
        }
        let rate = format!("{}×", self.rate);
        let rate_width = (text_width("1.25×", m.copy) + s.s2 * 2.).ceil().max(h);
        right -= rate_width;
        let r = Rect::new(right, y, rate_width, h);
        if usable {
            doc.stop(
                Stop::new(RATE, r, format!("Speed, {rate}"))
                    .labelled(rate)
                    .chrome(Chrome::Button(ButtonVariant::Ghost))
                    .shortcut(">"),
            );
        } else {
            doc.text_center(r, &rate, m.copy, t.palette.muted);
        }
        right -= gap;
        let silent = self.muted || self.volume == 0.;
        // Without this much for the line, the volume is left to the arrow keys and the system.
        let level = s.s8 * 2.;
        let room = right - left - h - gap - level;
        if room >= if own_row { 0. } else { s.s8 * 3. } {
            right -= level;
            let r = Rect::new(right, y, level, h);
            let part = if silent { 0. } else { self.volume };
            let inner = r.inset(crate::Insets::symmetric(slider::reach(ctx), 0.));
            self.draw_line(doc, inner, part, VOLUME, usable);
            let percent = (part * 100.).round();
            doc.stop(
                Stop::new(VOLUME, r, "Volume")
                    .semantics(
                        Semantics::new(AccessRole::Slider).with_value(AccessValue::Number {
                            now: f64::from(percent),
                            min: 0.,
                            max: 100.,
                            step: 5.,
                            text: Some(format!("{percent}%")),
                        }),
                    )
                    .disabled(!usable),
            );
            right -= gap;
        }
        // The narrowest phones leave it to the buttons at their side.
        if right - left >= h {
            right -= h;
            let (sign, name) = if silent {
                (IconName::VolumeOff, "Unmute")
            } else {
                (IconName::Volume, "Mute")
            };
            doc.stop(icon(right, MUTE, sign, name, "M").disabled(!usable));
            right -= gap;
        }

        let line = if own_row {
            Rect::new(area.x, area.y, area.width, h)
        } else {
            Rect::new(left, y, (right - left).max(0.), h)
        };
        let part = length.map_or(0., |length| {
            self.at().as_secs_f32() / length.as_secs_f32().max(f32::EPSILON)
        });
        let movable = usable && length.is_some();
        let inner = line.inset(crate::Insets::symmetric(slider::reach(ctx), 0.));
        self.draw_line(doc, inner, part, TRACK, movable);
        let length = length.unwrap_or_default();
        doc.stop(
            Stop::new(TRACK, line, "Position")
                .semantics(
                    Semantics::new(AccessRole::Slider).with_value(AccessValue::Number {
                        now: self.at().as_secs_f64().floor(),
                        min: 0.,
                        max: length.as_secs_f64().floor().max(1.),
                        step: HOP.as_secs_f64(),
                        text: Some(time.replace(" / ", " of ")),
                    }),
                )
                .disabled(!movable),
        );
    }
    /// Whether the line has a row of its own. A phone on its side has the width for one row, and
    /// needs the height for the film.
    fn two_rows(&self, width: f32, ctx: &UiContext<'_>) -> bool {
        let narrow = width < ctx.theme.spacing.s8 * 13.;
        narrow || (ctx.compact && !self.immersed(ctx))
    }
    /// Everything around the picture.
    fn below(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let h = ctx.control_height();
        let rows = if self.two_rows(width, ctx) { 2. } else { 1. };
        h * rows + ctx.theme.spacing.s1 * 2.
    }
    /// Above the controls of a sound.
    fn heading(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let m = metrics(ctx);
        match &self.status.stage {
            PlayerStage::Failed(why) => {
                let text = super::agent::common::para_height(why, m.copy, width);
                m.row + text + ctx.theme.spacing.s1
            }
            _ => m.row,
        }
    }
}

fn ticking() -> EventResponse {
    EventResponse {
        request_tick: true,
        ..EventResponse::HANDLED_REPAINT
    }
}
/// `4:07`, with hours when the whole has them.
fn clock(time: Duration, whole: Option<Duration>) -> String {
    let s = time.as_secs();
    if s.max(whole.map_or(0, |w| w.as_secs())) >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
/// The largest place for a picture of `w` by `h` in the middle of `r`.
fn inside(r: Rect, w: f32, h: f32) -> Rect {
    let scale = (r.width / w.max(1.)).min(r.height / h.max(1.));
    let (w, h) = (w * scale, h * scale);
    let c = r.center();
    Rect::new(c.x - w * 0.5, c.y - h * 0.5, w, h)
}

impl Model for MediaPlayer {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Media player"
    }
    fn semantics(&self) -> Semantics {
        let s = Semantics::new(AccessRole::Group).named(&self.title);
        // The gesture that goes back leaves the whole screen first.
        let s = if self.full {
            s.with_actions(&[AccessActionKind::Back])
        } else {
            s
        };
        match &self.status.stage {
            PlayerStage::Failed(why) => s.described(why),
            _ => s,
        }
    }
    fn build(&self, o: Point, width: f32, ctx: &UiContext<'_>) -> Doc {
        let top = if self.has_picture() {
            let (w, h) = self.status.size.unwrap_or((16, 9));
            // A film of a phone is not higher than it would be wide.
            let high = (width * h as f32 / w.max(1) as f32).min(width);
            // On a phone that lies on its side the picture and its controls fit the screen.
            match crate::overlay::window_viewport().filter(|_| ctx.compact) {
                Some(window) => {
                    let safe = crate::overlay::safe_area();
                    let room = window.height - safe.top - safe.bottom - self.below(width, ctx);
                    high.min(room.max(ctx.theme.control_heights.touch * 2.))
                }
                None => high,
            }
        } else {
            self.heading(width, ctx)
        };
        self.build_bounded(o, width, top + self.below(width, ctx), ctx)
    }
    fn build_bounded(&self, o: Point, width: f32, height: f32, ctx: &UiContext<'_>) -> Doc {
        let mut doc = Doc::new();
        if self.immersed(ctx) {
            self.draw_whole(&mut doc, Rect::new(o.x, o.y, width, height), ctx);
            doc.height = height;
            return doc;
        }
        let t = ctx.theme;
        let below = self.below(width, ctx);
        let top = (height - below).max(0.);
        let mut y = o.y;
        if self.has_picture() {
            // Too little room shows the controls alone.
            if top >= t.control_heights.touch {
                let stage = Rect::new(o.x, o.y, width, top);
                self.draw_stage(&mut doc, stage, top, ctx);
            }
            y += top;
        } else {
            let m = metrics(ctx);
            let row = Rect::new(o.x, o.y, width, m.row);
            doc.strong(
                row,
                &crate::untrusted::display_text(&self.title),
                m.copy,
                t.palette.text,
            );
            if let PlayerStage::Failed(why) = &self.status.stage {
                doc.para(o.x, row.bottom(), width, why, m.copy, t.palette.danger);
            }
            y += self.heading(width, ctx);
        }
        let s = t.spacing;
        let area = Rect::new(o.x, y + s.s1, width, below - s.s1 * 2.);
        self.controls(&mut doc, area, ctx);
        doc.height = y - o.y + below;
        doc
    }
    // A film on the whole screen is dark all around, also in a light app.
    fn dress(&self, ctx: &UiContext<'_>) -> Option<Theme> {
        (self.immersed(ctx) && ctx.theme.mode == ThemeMode::Light).then(|| Theme {
            mode: ThemeMode::Dark,
            palette: Theme::default_dark().palette,
            ..ctx.theme.clone()
        })
    }
    fn laid_out(&mut self, doc: &Doc) {
        let of = |key| doc.stops().find(|s| s.key == key).map(|s| s.rect);
        self.stage = of(PICTURE).unwrap_or(Rect::ZERO);
        self.track = of(TRACK).unwrap_or(Rect::ZERO);
        self.level = of(VOLUME).unwrap_or(Rect::ZERO);
        let top = self.track.y.max(self.stage.y);
        self.band = if self.track.is_empty() || !self.stage.contains_half_open(self.track.center())
        {
            Rect::ZERO
        } else {
            Rect::new(
                self.stage.x,
                top,
                self.stage.width,
                self.stage.bottom() - top,
            )
        };
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        match key {
            PLAY => self.toggle(),
            MUTE => self.mute(),
            RATE => {
                let now = RATES.iter().position(|r| *r == self.rate).unwrap_or(0);
                self.set_rate(RATES[(now + 1) % RATES.len()])
            }
            FULL => self.full_screen(!self.full),
            CAPTIONS => self.next_captions(),
            SHOW => {
                self.idle = 0.;
                self.shell.nav.focus_on(PLAY);
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn leave(&mut self, _: &UiContext<'_>) -> EventResponse {
        self.full_screen(false)
    }
    fn adjust(&mut self, key: u64, up: bool, _: &UiContext<'_>) -> EventResponse {
        match key {
            TRACK => self.hop(HOP, up),
            VOLUME => self.louder(if up { 0.05 } else { -0.05 }),
            RATE => self.faster(up),
            _ => EventResponse::IGNORED,
        }
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let bare = self.bare(ctx);
        if matches!(e, Event::PointerDown { .. } | Event::KeyDown { .. }) {
            self.idle = 0.;
        }
        match *e {
            // The first touch only brings the controls back.
            Event::PointerDown { .. } if bare => {
                self.shell.nav.focus_on(PLAY);
                Some(EventResponse {
                    request_focus: true,
                    ..ticking()
                })
            }
            // A touch beside them lets them go, and starts a film that stands still.
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.immersed(ctx)
                && self.running()
                && self.stage.contains_half_open(pos)
                && !self.band.contains_half_open(pos) =>
            {
                self.idle = STAY_MS;
                Some(ticking())
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.usable() => {
                self.edge = ctx.theme.spacing.s2;
                let on_picture =
                    self.stage.contains_half_open(pos) && !self.band.contains_half_open(pos);
                let (drag, key) = if on_picture {
                    self.shell.nav.focus_on(PLAY);
                    self.shell.nav.pressed = None;
                    let mut r = self.toggle();
                    r.request_focus = true;
                    return Some(r);
                } else if self.track.contains_half_open(pos) && self.status.length.is_some() {
                    (Drag::Track, TRACK)
                } else if self.level.contains_half_open(pos) {
                    (Drag::Volume, VOLUME)
                } else {
                    return None;
                };
                self.shell.nav.focus_on(key);
                self.drag = Some(drag);
                // It stands still while somebody looks for a place in it.
                if drag == Drag::Track && self.running() {
                    self.resume = true;
                    self.pause();
                }
                self.drag_to(pos.x);
                Some(EventResponse {
                    request_focus: true,
                    ..ticking()
                })
            }
            Event::PointerMove(pos) if self.drag.is_some() => {
                self.drag_to(pos.x);
                Some(ticking())
            }
            Event::PointerMove(pos) if self.usable() => {
                let mut r = self.shell.nav.handle(e, ctx, self.shell.id).0;
                if self.shell.nav.hover.is_some() || self.stage.contains_half_open(pos) {
                    r.cursor = Some(CursorIcon::Pointer);
                }
                Some(r)
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.drag.is_some() => {
                self.let_go();
                Some(ticking())
            }
            Event::MultiClick {
                pos,
                count: 2,
                button: MouseButton::Left,
                ..
            } if self.full_button && self.stage.contains_half_open(pos) => {
                Some(self.full_screen(!self.full))
            }
            Event::FocusLost => {
                self.let_go();
                None
            }
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.shell.id)
                    && !(modifiers.ctrl || modifiers.meta || modifiers.alt) =>
            {
                self.keyed(key, modifiers.shift, ctx)
            }
            _ => None,
        }
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        let scale = |v: f32| (v * ctx.scale_factor).round().max(1.) as u32;
        let shown = (scale(self.stage.width), scale(self.stage.height));
        if self.stage.width > 0. && shown != self.asked {
            self.asked = shown;
            self.playback
                .command(PlayerCommand::Shown(shown.0, shown.1));
        }
        let was = self.waited > PATIENCE_MS;
        let mut changed = self.refresh();
        let waits = self.status.waiting || self.status.stage == PlayerStage::Opening;
        self.waited = if waits { self.waited + dt_ms } else { 0. };
        let gone = self.bare(ctx);
        if self.running() {
            self.idle = (self.idle + dt_ms).min(STAY_MS);
        } else {
            self.idle = 0.;
        }
        changed |= gone != self.bare(ctx);
        changed |= was != (self.waited > PATIENCE_MS);
        EventResponse {
            needs_repaint: changed,
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, _: &UiContext<'_>) -> bool {
        matches!(
            self.status.stage,
            PlayerStage::Opening | PlayerStage::Playing
        ) || (self.status.waiting && self.usable())
    }
}
impl Drop for MediaPlayer {
    fn drop(&mut self) {
        self.fill(false);
    }
}
model_widget!(MediaPlayer);
