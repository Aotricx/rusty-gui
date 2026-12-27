use super::*;
use crate::input::CursorIcon;
use std::collections::VecDeque;

/// One piece of film, sound or words on a [`TimelineTrack`].
#[derive(Clone, Debug)]
pub struct TimelineClip {
    id: String,
    /// The id of the clip it was cut from.
    origin: Option<String>,
    name: String,
    start: f64,
    from: f64,
    length: f64,
    whole: f64,
    color: Option<usize>,
    pictures: Vec<Arc<ImageData>>,
    peaks: Arc<Vec<f32>>,
}
impl PartialEq for TimelineClip {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.name == o.name
            && [self.start, self.from, self.length, self.whole]
                == [o.start, o.from, o.length, o.whole]
    }
}
impl TimelineClip {
    /// A clip that begins at `start` seconds of the film and lasts `length` seconds. Its id is
    /// its own in the whole film.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, start: f64, length: f64) -> Self {
        let sane = |v: f64| if v.is_finite() { v.max(0.) } else { 0. };
        Self {
            id: id.into(),
            origin: None,
            name: name.into(),
            start: sane(start),
            from: 0.,
            length: sane(length),
            whole: f64::INFINITY,
            color: None,
            pictures: Vec::new(),
            peaks: Arc::new(Vec::new()),
        }
    }
    /// Which part of a recording it shows: it begins `from` seconds into one that lasts `whole`
    /// seconds. A clip without this is a still or a title and can be as long as anybody likes.
    #[must_use]
    pub fn with_source(mut self, from: f64, whole: f64) -> Self {
        if from.is_finite() && whole > 0. {
            self.whole = whole;
            self.from = from.clamp(0., whole);
            self.length = self.length.min(whole - self.from);
        }
        self
    }
    /// Pictures of the recording, evenly spread over all of it. One is enough for a still.
    #[must_use]
    pub fn with_pictures(mut self, pictures: impl IntoIterator<Item = Arc<ImageData>>) -> Self {
        self.pictures = pictures.into_iter().collect();
        self
    }
    /// How loud the recording is from 0 to 1, evenly spread over all of it, as
    /// [`media::peaks`](crate::media::peaks) gives it.
    #[must_use]
    pub fn with_peaks(mut self, peaks: impl Into<Arc<Vec<f32>>>) -> Self {
        self.peaks = peaks.into();
        self
    }
    /// A data color of the theme instead of that of its track.
    #[must_use]
    pub fn with_color(mut self, color: usize) -> Self {
        self.color = Some(color);
        self
    }
    /// The id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Where it begins in the film, in seconds.
    #[must_use]
    pub fn start(&self) -> f64 {
        self.start
    }
    /// Where it ends in the film, in seconds.
    #[must_use]
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
    /// How long it is, in seconds.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.length
    }
    /// How far into its recording it begins, in seconds.
    #[must_use]
    pub fn from(&self) -> f64 {
        self.from
    }
    /// The second of the recording that is shown at `position` of the film.
    #[must_use]
    pub fn source_at(&self, position: f64) -> Option<f64> {
        (position >= self.start && position < self.end())
            .then_some(self.from + position - self.start)
    }
    /// The id of the clip a person cut it from, or its own. It says which recording it shows.
    #[must_use]
    pub fn origin(&self) -> &str {
        self.origin.as_deref().unwrap_or(&self.id)
    }
    /// How loud it is at `position` of the film, from 0 to 1, as its peaks have it.
    #[must_use]
    pub fn peak_at(&self, position: f64) -> f32 {
        let whole = if self.whole.is_finite() {
            self.whole
        } else {
            self.length
        };
        let part = self.source_at(position).unwrap_or(0.) / whole.max(1e-6);
        let i = (part * self.peaks.len() as f64) as usize;
        let there = position >= self.start && position < self.end();
        self.peaks.get(i).copied().filter(|_| there).unwrap_or(0.)
    }
}

/// What lies on a [`TimelineTrack`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackKind {
    /// Film and photos, shown as small pictures.
    #[default]
    Picture,
    /// Sound, shown as how loud it is.
    Sound,
    /// Titles and other words.
    Words,
}
/// One line of a [`VideoTimeline`].
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineTrack {
    name: String,
    kind: TrackKind,
    clips: Vec<TimelineClip>,
    off: bool,
}
impl TimelineTrack {
    /// A track with its name.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        kind: TrackKind,
        clips: impl IntoIterator<Item = TimelineClip>,
    ) -> Self {
        let mut clips: Vec<_> = clips.into_iter().collect();
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        Self {
            name: name.into(),
            kind,
            clips,
            off: false,
        }
    }
    /// Hidden or silent.
    #[must_use]
    pub fn with_off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// What lies on it.
    #[must_use]
    pub fn kind(&self) -> TrackKind {
        self.kind
    }
    /// The clips from the first to the last.
    #[must_use]
    pub fn clips(&self) -> &[TimelineClip] {
        &self.clips
    }
    /// Whether it is hidden or silent.
    #[must_use]
    pub fn is_off(&self) -> bool {
        self.off
    }
    /// The clip at a second of the film.
    #[must_use]
    pub fn clip_at(&self, position: f64) -> Option<&TimelineClip> {
        self.clips.iter().find(|c| c.source_at(position).is_some())
    }
    fn high(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        match self.kind {
            TrackKind::Picture => s.s8 * 2.,
            TrackKind::Sound => s.s8 * 1.5,
            TrackKind::Words => ctx.control_height().max(s.s8),
        }
    }
    /// The free place of `length` that is nearest to `start`.
    fn free(&self, start: f64, length: f64, but: &str) -> Option<f64> {
        let mut best: Option<f64> = None;
        let mut from = 0.;
        let others = self.clips.iter().filter(|c| c.id != but);
        let ends = others
            .map(|c| (c.start, c.end()))
            .chain([(f64::INFINITY, 0.)]);
        for (a, b) in ends {
            if a - from >= length - 1e-6 {
                let at = start.clamp(from, (a - length).max(from));
                if best.is_none_or(|x: f64| (at - start).abs() < (x - start).abs()) {
                    best = Some(at);
                }
            }
            from = from.max(b);
        }
        best
    }
}

/// What a person did on a [`VideoTimeline`].
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineChange {
    /// Went to another second of the film.
    Sought(f64),
    /// Chose a clip, or none.
    Chosen(Option<String>),
    /// Moved, trimmed, split or removed something, switched a track, or went a step back or forth.
    /// `tracks()` has the new state.
    Edited,
}

/// The words of a [`VideoTimeline`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineWords {
    /// The name of the whole.
    pub name: String,
    /// The tools: back, again, split, remove, away, closer, all of it.
    pub tools: [String; 7],
    /// The line that is shown at the moment.
    pub position: String,
    /// The strip that moves the view.
    pub overview: String,
    /// The two ends of a clip. `{}` is its name.
    pub ends: [String; 2],
    /// What the button of a track does. `{}` is its name.
    pub switches: [String; 2],
    /// Where a clip lies: `{name}`, `{start}` and `{end}`.
    pub clip: String,
    /// Shown when there is nothing on any track.
    pub empty: String,
}
impl Default for TimelineWords {
    fn default() -> Self {
        Self {
            name: "Tracks of the film".into(),
            tools: [
                "Undo",
                "Redo",
                "Split at the line",
                "Remove clip",
                "Zoom out",
                "Zoom in",
                "Show all",
            ]
            .map(Into::into),
            position: "Position".into(),
            overview: "Part that is shown".into(),
            ends: ["Start of {}".into(), "End of {}".into()],
            switches: ["Show {}".into(), "Sound of {}".into()],
            clip: "{name}, {start} to {end}".into(),
            empty: "Nothing here yet".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Body,
    Start,
    End,
}
#[derive(Clone, Debug)]
struct Pull {
    hold: Hold,
    from: Point,
    moved: bool,
    before: Vec<TimelineTrack>,
    /// The clip as it was.
    clip: TimelineClip,
}

/// Film, sound and titles on tracks along a line of time: clips to move, trim and split, small
/// pictures, waves, and a line that follows what plays. It shows an hour as smoothly as a minute,
/// since only what is in view is drawn.
///
/// It decodes nothing and plays nothing. Give it the position while your player runs.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut film = VideoTimeline::new([
///     TimelineTrack::new("Film", TrackKind::Picture, [
///         TimelineClip::new("a", "Harbor", 0., 6.).with_source(2., 20.),
///         TimelineClip::new("b", "Mill", 6., 5.).with_source(0., 12.),
///     ]),
///     TimelineTrack::new("Music", TrackKind::Sound, [TimelineClip::new("m", "Low Tide", 0., 11.)]),
/// ]);
/// film.set_position(3.);
/// film.choose(Some("a"));
/// assert!(film.split());
/// assert_eq!(film.tracks()[0].clips().len(), 3);
/// assert!(film.undo());
/// ```
pub struct VideoTimeline {
    id: WidgetId,
    tracks: Vec<TimelineTrack>,
    steps: Steps<Vec<TimelineTrack>>,
    words: TimelineWords,
    position: f64,
    rate: f64,
    snaps: bool,
    chosen: Option<String>,
    playing: bool,
    view: Glide,
    controls: Controls,
    tools: Tools,
    pull: Option<Pull>,
    /// What was chosen before a press that may still become a scrolling page.
    was: Option<Option<String>>,
    /// The view when the strip below was taken, and where.
    carry: Option<(f64, f32)>,
    /// The place an edge snapped to.
    caught: Option<f64>,
    changes: VecDeque<TimelineChange>,
    ruler: Rect,
    lane: Rect,
    strip: Rect,
    rows: Vec<Rect>,
    /// The clips in view: track, clip, where.
    seen: Vec<(usize, usize, Rect)>,
}

const UNDO: usize = 0;
const REDO: usize = 1;
const SPLIT: usize = 2;
const REMOVE: usize = 3;
const AWAY: usize = 4;
const CLOSER: usize = 5;
const ALL: usize = 6;
const POSITION: usize = 10;
const OVERVIEW: usize = 11;
const START: usize = 12;
const END: usize = 13;
const TRACK: usize = 100;
const CLIP: usize = 10_000;

impl VideoTimeline {
    /// A timeline with its tracks, the topmost first.
    #[must_use]
    pub fn new(tracks: impl IntoIterator<Item = TimelineTrack>) -> Self {
        Self {
            id: WidgetId::next(),
            tracks: tracks.into_iter().collect(),
            steps: Steps::new(),
            words: TimelineWords::default(),
            position: 0.,
            rate: 25.,
            snaps: true,
            chosen: None,
            playing: false,
            view: Glide::new(400.),
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            was: None,
            carry: None,
            caught: None,
            changes: VecDeque::new(),
            ruler: Rect::ZERO,
            lane: Rect::ZERO,
            strip: Rect::ZERO,
            rows: Vec::new(),
            seen: Vec::new(),
        }
    }
    /// How many pictures a second has, 25 when nothing is said. Clips begin and end on one.
    #[must_use]
    pub fn with_rate(mut self, pictures: f64) -> Self {
        if pictures.is_finite() && pictures > 0. {
            self.rate = pictures;
        }
        self
    }
    /// Whether an edge catches on the edges of other clips and on the line. It does when nothing
    /// is said.
    #[must_use]
    pub fn with_snapping(mut self, on: bool) -> Self {
        self.snaps = on;
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: TimelineWords) -> Self {
        self.words = words;
        self
    }
    /// The tracks as they are now.
    #[must_use]
    pub fn tracks(&self) -> &[TimelineTrack] {
        &self.tracks
    }
    /// Other tracks, as of another film. There is nothing to take back then.
    pub fn set_tracks(&mut self, tracks: impl IntoIterator<Item = TimelineTrack>) {
        self.tracks = tracks.into_iter().collect();
        self.steps.clear();
        self.restored();
    }
    /// The pictures of a clip, when they arrive later.
    pub fn set_pictures(&mut self, id: &str, pictures: impl IntoIterator<Item = Arc<ImageData>>) {
        let pictures: Vec<_> = pictures.into_iter().collect();
        for clip in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            if clip.id == id {
                clip.pictures.clone_from(&pictures);
            }
        }
    }
    /// The clips in view that have no pictures yet, so that only those are made.
    #[must_use]
    pub fn missing_pictures(&self) -> Vec<&str> {
        let clip = |&(t, i, _): &(usize, usize, Rect)| {
            let track = self.tracks.get(t)?;
            let clip = track.clips.get(i)?;
            (track.kind == TrackKind::Picture && clip.pictures.is_empty())
                .then_some(clip.id.as_str())
        };
        self.seen.iter().filter_map(clip).collect()
    }
    /// How long the film is, up to the end of its last clip, in seconds.
    #[must_use]
    pub fn length(&self) -> f64 {
        let ends = self.tracks.iter().flat_map(|t| &t.clips);
        ends.map(TimelineClip::end).fold(0., f64::max)
    }
    /// The second that is shown.
    #[must_use]
    pub fn position(&self) -> f64 {
        self.position
    }
    /// Goes to a second, as the player does while it runs.
    pub fn set_position(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.position = seconds.clamp(0., self.length());
        }
    }
    /// While it plays the view goes along with the line.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }
    /// The clip that is chosen.
    #[must_use]
    pub fn chosen(&self) -> Option<&TimelineClip> {
        let id = self.chosen.as_deref()?;
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == id)
    }
    /// Chooses a clip by its id, or none.
    pub fn choose(&mut self, id: Option<&str>) {
        self.chosen = id.map(Into::into);
        if self.chosen().is_none() {
            self.chosen = None;
        }
    }
    /// The next thing a person did.
    pub fn take_change(&mut self) -> Option<TimelineChange> {
        self.changes.pop_front()
    }
    step_methods!(tracks);

    /// Cuts the chosen clip in two at the line. Without a chosen clip it cuts every clip there.
    /// Says no when nothing lies there.
    pub fn split(&mut self) -> bool {
        let at = self.frame_of(self.position);
        let (before, least) = (self.tracks.clone(), 1. / self.rate);
        let one = self
            .chosen()
            .is_some_and(|c| at > c.start + least * 0.5 && at < c.end() - least * 0.5);
        let ids: Vec<String> = self
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id.clone()))
            .collect();
        let mut taken: std::collections::HashSet<String> = ids.into_iter().collect();
        for track in &mut self.tracks {
            let there = track.clips.iter().position(|c| {
                at > c.start + least * 0.5
                    && at < c.end() - least * 0.5
                    && (!one || self.chosen.as_ref() == Some(&c.id))
            });
            let Some(i) = there else { continue };
            let mut second = track.clips[i].clone();
            let first = &mut track.clips[i];
            second.length = first.end() - at;
            first.length = at - first.start;
            second.from = first.from + first.length;
            second.start = at;
            let mut n = 2;
            let id = loop {
                let id = format!("{}-{n}", first.id);
                if taken.insert(id.clone()) {
                    break id;
                }
                n += 1;
            };
            second.origin.get_or_insert(first.id.clone());
            second.id = id;
            track.clips.insert(i + 1, second);
        }
        self.edited(before)
    }
    /// Removes the chosen clip. What comes after stays where it is.
    pub fn remove(&mut self) -> bool {
        let Some(id) = self.chosen.take() else {
            return false;
        };
        let before = self.tracks.clone();
        for track in &mut self.tracks {
            track.clips.retain(|c| c.id != id);
        }
        self.controls.set_focus(None);
        self.changes.push_back(TimelineChange::Chosen(None));
        self.edited(before)
    }
    fn edited(&mut self, before: Vec<TimelineTrack>) -> bool {
        let changed = self.steps.keep(before, &self.tracks);
        if changed {
            self.changes.push_back(TimelineChange::Edited);
        }
        changed
    }
    fn restored(&mut self) {
        if self.chosen().is_none() {
            self.chosen = None;
        }
        self.pull = None;
        self.position = self.position.min(self.length());
        self.changes.push_back(TimelineChange::Edited);
    }
    fn frame_of(&self, v: f64) -> f64 {
        (v * self.rate).round() / self.rate
    }
    /// The film and some room to put something behind it.
    fn whole(&self) -> f64 {
        let length = self.length();
        (length * 1.08).max(length + 2.).max(10.)
    }
    fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, track)| {
            let i = track.clips.iter().position(|c| c.id == id)?;
            Some((t, i))
        })
    }
    /// The clip of a control. Numbers of controls follow the clips, not their places.
    fn of_key(&self, key: usize) -> Option<(usize, usize)> {
        let mut n = key.checked_sub(CLIP)?;
        for (t, track) in self.tracks.iter().enumerate() {
            if n < track.clips.len() {
                return Some((t, n));
            }
            n -= track.clips.len();
        }
        None
    }
    fn key_of(&self, t: usize, i: usize) -> usize {
        CLIP + self.tracks[..t]
            .iter()
            .map(|t| t.clips.len())
            .sum::<usize>()
            + i
    }
    fn take(&mut self, t: usize, i: usize) {
        let id = self.tracks[t].clips[i].id.clone();
        if self.chosen.as_ref() != Some(&id) {
            self.chosen = Some(id.clone());
            self.changes.push_back(TimelineChange::Chosen(Some(id)));
        }
    }
    fn seek(&mut self, to: f64) {
        let to = self.frame_of(to).clamp(0., self.length());
        if to != self.position {
            self.position = to;
            self.changes
                .retain(|c| !matches!(c, TimelineChange::Sought(_)));
            self.changes.push_back(TimelineChange::Sought(to));
        }
    }
    /// The nearest edge within reach of one of `edges`, as how far they have to go for it.
    fn catch(&mut self, edges: &[f64], but: &str) -> f64 {
        self.caught = None;
        if !self.snaps {
            return 0.;
        }
        let near = 8. / self.view.now.px;
        let clips = self.tracks.iter().flat_map(|t| &t.clips);
        let marks = clips
            .filter(|c| c.id != but)
            .flat_map(|c| [c.start, c.end()])
            .chain([0., self.position]);
        let mut best: Option<(f64, f64)> = None;
        for mark in marks {
            for edge in edges {
                let d = mark - edge;
                if d.abs() < near && best.is_none_or(|b: (f64, f64)| d.abs() < b.0.abs()) {
                    best = Some((d, mark));
                }
            }
        }
        self.caught = best.map(|b| b.1);
        best.map_or(0., |b| b.0)
    }
    /// Puts the clip where a hand or a key wants it. `row` is the track under the pointer.
    fn place(&mut self, clip: &TimelineClip, start: f64, row: Option<usize>) {
        let Some((t, i)) = self.find(&clip.id) else {
            return;
        };
        let start = start + self.catch(&[start, start + clip.length], &clip.id);
        let start = self.frame_of(start.max(0.));
        let kind = self.tracks[t].kind;
        let to = row.filter(|r| self.tracks.get(*r).is_some_and(|x| x.kind == kind));
        let to = to.unwrap_or(t);
        let Some(at) = self.tracks[to].free(start, clip.length, &clip.id) else {
            return;
        };
        if self
            .caught
            .is_some_and(|m| (m - at).abs() > 1e-6 && (m - at - clip.length).abs() > 1e-6)
        {
            self.caught = None;
        }
        let mut moved = self.tracks[t].clips.remove(i);
        moved.start = at;
        let clips = &mut self.tracks[to].clips;
        let i = clips.partition_point(|c| c.start < at);
        clips.insert(i, moved);
    }
    /// Moves one end of the clip to `to`.
    fn trim(&mut self, clip: &TimelineClip, end: bool, to: f64) {
        let Some((t, i)) = self.find(&clip.id) else {
            return;
        };
        let to = to + self.catch(&[to], &clip.id);
        let to = self.frame_of(to);
        let least = 1. / self.rate;
        let clips = &mut self.tracks[t].clips;
        let before = i.checked_sub(1).map_or(0., |b| clips[b].end());
        let after = clips.get(i + 1).map_or(f64::INFINITY, |c| c.start);
        let now = &mut clips[i];
        if end {
            let last = after.min(clip.start + clip.whole - clip.from);
            now.length = to.clamp(clip.start + least, last.max(clip.start + least)) - clip.start;
        } else {
            let first = before.max(if clip.whole.is_finite() {
                clip.start - clip.from
            } else {
                0.
            });
            let at = to.clamp(first, clip.end() - least);
            now.length = clip.end() - at;
            now.from = if clip.whole.is_finite() {
                clip.from + at - clip.start
            } else {
                0.
            };
            now.start = at;
        }
    }
    fn drag(&mut self, hold: Hold, at: Point) {
        let Some(clip) = self.chosen().cloned() else {
            return;
        };
        if self.pull.as_ref().is_none_or(|p| p.hold != hold) {
            self.pull = Some(Pull {
                hold,
                from: at,
                moved: false,
                before: self.tracks.clone(),
                clip,
            });
            return;
        }
        let Some(mut pull) = self.pull.take() else {
            return;
        };
        let far = (at.x - pull.from.x).hypot(at.y - pull.from.y);
        pull.moved |= far >= 4.;
        if pull.moved {
            let by = f64::from(at.x - pull.from.x) / self.view.now.px;
            match hold {
                Hold::Body => {
                    let row = self
                        .rows
                        .iter()
                        .position(|r| at.y >= r.y && at.y < r.bottom());
                    self.place(&pull.clip, pull.clip.start + by, row);
                }
                Hold::Start => self.trim(&pull.clip, false, pull.clip.start + by),
                Hold::End => self.trim(&pull.clip, true, pull.clip.end() + by),
            }
        }
        self.pull = Some(pull);
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (lane, whole) = (self.lane, self.whole());
        match act {
            Act::Press(UNDO) => {
                self.undo();
            }
            Act::Press(REDO) => {
                self.redo();
            }
            Act::Press(SPLIT) => {
                self.split();
            }
            Act::Press(REMOVE) => {
                self.remove();
            }
            Act::Press(key @ (AWAY | CLOSER)) => {
                let by = if key == CLOSER { 2. } else { 0.5 };
                let x = self.view.goal().x(lane, self.position);
                let x = if (lane.x..=lane.right()).contains(&x) {
                    x
                } else {
                    lane.center().x
                };
                self.view.zoom(by, x, (lane, whole), Some(t));
            }
            Act::Press(ALL) => self.view.go(Span::all(lane, whole), lane, whole, t),
            Act::Press(key) if (TRACK..CLIP).contains(&key) => {
                let before = self.tracks.clone();
                if let Some(track) = self.tracks.get_mut(key - TRACK) {
                    track.off = !track.off;
                }
                self.edited(before);
            }
            Act::Drag(POSITION, at) => {
                self.seek(self.view.now.value(lane, at.x));
            }
            Act::Step(POSITION, by) => {
                let by = if by.abs() > 1. {
                    by.signum()
                } else {
                    by / self.rate
                };
                self.seek(self.position + by);
                self.view.show(self.position, lane, whole, t);
            }
            Act::End(POSITION, last) => {
                self.seek(if last { self.length() } else { 0. });
                self.view.show(self.position, lane, whole, t);
            }
            Act::Set(POSITION, v) => {
                self.seek(v);
                self.view.show(self.position, lane, whole, t);
            }
            Act::Drag(OVERVIEW, at) => {
                let (from, x) = *self.carry.get_or_insert((self.view.now.at, at.x));
                let by = f64::from(at.x - x) / f64::from(self.strip.width.max(1.)) * whole;
                self.view.way = None;
                self.view.now.at = from + by;
                self.view.settle(lane, whole);
            }
            Act::Drop(OVERVIEW) => self.carry = None,
            Act::Undo(OVERVIEW) => {
                if let Some((from, _)) = self.carry.take() {
                    self.view.now.at = from;
                }
            }
            Act::Step(OVERVIEW, by) => {
                let goal = self.view.goal();
                let page = f64::from(lane.width) / goal.px;
                let at = goal.at + page * 0.25 * by.clamp(-3., 3.);
                self.view.go(Span { at, ..goal }, lane, whole, t);
            }
            Act::End(OVERVIEW, last) => {
                let goal = self.view.goal();
                let at = if last { whole } else { 0. };
                self.view.go(Span { at, ..goal }, lane, whole, t);
            }
            Act::Set(OVERVIEW, v) => {
                let goal = self.view.goal();
                self.view.go(Span { at: v, ..goal }, lane, whole, t);
            }
            Act::Drag(START, at) => self.drag(Hold::Start, at),
            Act::Drag(END, at) => self.drag(Hold::End, at),
            Act::Drag(key, at) => {
                if self.pull.is_none() {
                    if let Some((t, i)) = self.of_key(key) {
                        let id = self.tracks[t].clips[i].id.clone();
                        self.was = Some(self.chosen.replace(id));
                    }
                }
                self.drag(Hold::Body, at);
            }
            Act::Drop(_) => {
                self.caught = None;
                if self.was.take().is_some_and(|was| was != self.chosen) {
                    let chosen = TimelineChange::Chosen(self.chosen.clone());
                    self.changes.push_back(chosen);
                }
                if let Some(pull) = self.pull.take() {
                    self.edited(pull.before);
                    self.refocus();
                }
            }
            Act::Undo(_) => {
                self.caught = None;
                if let Some(pull) = self.pull.take() {
                    self.tracks = pull.before;
                    self.refocus();
                }
                if let Some(was) = self.was.take() {
                    self.chosen = was;
                }
            }
            Act::Step(key @ (START | END), by) => {
                self.nudge(if key == START { Hold::Start } else { Hold::End }, by)
            }
            Act::Step(_, by) => self.nudge(Hold::Body, by),
            Act::Set(key, v) => {
                let before = self.tracks.clone();
                if key >= CLIP {
                    if let Some((t, i)) = self.of_key(key) {
                        self.take(t, i);
                    }
                }
                if let Some(clip) = self.chosen().cloned() {
                    match key {
                        START => self.trim(&clip, false, v),
                        END => self.trim(&clip, true, v),
                        _ => self.place(&clip, v, None),
                    }
                }
                self.caught = None;
                self.edited(before);
                self.refocus();
            }
            _ => {}
        }
    }
    /// The keyboard stays on the clip when its place among the others changed.
    fn refocus(&mut self) {
        let on = self.controls.focused().is_some_and(|k| k >= CLIP);
        if on {
            let key = self.chosen.as_deref().and_then(|id| self.find(id));
            self.controls.set_focus(key.map(|(t, i)| self.key_of(t, i)));
        }
    }
    /// Moves the clip or one of its ends by pictures, or by seconds for a large step.
    fn nudge(&mut self, hold: Hold, by: f64) {
        let by = if by.abs() > 1. {
            by.signum()
        } else {
            by / self.rate
        };
        let Some(clip) = self.chosen().cloned() else {
            return;
        };
        let (before, snaps) = (
            self.tracks.clone(),
            std::mem::replace(&mut self.snaps, false),
        );
        match hold {
            Hold::Body => self.place(&clip, clip.start + by, None),
            Hold::Start => self.trim(&clip, false, clip.start + by),
            Hold::End => self.trim(&clip, true, clip.end() + by),
        }
        self.snaps = snaps;
        self.edited(before);
        self.refocus();
    }
    /// What the keys do on a clip and on the whole.
    fn key(&mut self, e: &Event, ctx: &UiContext<'_>) -> bool {
        let Event::KeyDown { key, modifiers, .. } = *e else {
            return false;
        };
        if !ctx.is_focused(self.id) {
            return false;
        }
        if let Some(back) = undo_key(e) {
            return if back { self.undo() } else { self.redo() };
        }
        if modifiers.primary() || modifiers.ctrl || modifiers.meta {
            return false;
        }
        match key {
            Key::Character('s' | 'S') => return self.split(),
            Key::Delete | Key::Backspace => return self.remove(),
            Key::Character('+' | '=') => {
                self.act(Act::Press(CLOSER), ctx);
                return true;
            }
            Key::Character('-') => {
                self.act(Act::Press(AWAY), ctx);
                return true;
            }
            _ => {}
        }
        let Some((t, i)) = self
            .controls
            .focused()
            .and_then(|k| self.of_key(k))
            .filter(|_| self.controls.focused().is_some_and(|k| k >= CLIP))
        else {
            return false;
        };
        let Some((dx, dy)) = arrow(key) else {
            if matches!(key, Key::Enter | Key::Character(' ')) {
                self.take(t, i);
                return true;
            }
            return false;
        };
        if modifiers.shift || modifiers.alt {
            self.take(t, i);
            if dx != 0. {
                self.nudge(if modifiers.alt { Hold::End } else { Hold::Body }, dx);
            } else if let Some(clip) = self.chosen().cloned() {
                let before = self.tracks.clone();
                let row = t.checked_add_signed(dy as isize);
                self.place(&clip, clip.start, row);
                self.caught = None;
                self.edited(before);
                self.refocus();
            }
            return true;
        }
        let next = if dx != 0. {
            i.checked_add_signed(dx as isize)
                .filter(|i| *i < self.tracks[t].clips.len())
                .map(|i| (t, i))
        } else {
            // The clip above or below that is nearest.
            let middle = self.tracks[t].clips[i].start;
            let mut row = t as isize + dy as isize;
            loop {
                let Some(track) = usize::try_from(row).ok().and_then(|r| self.tracks.get(r)) else {
                    break None;
                };
                let near = |c: &TimelineClip| {
                    if middle < c.start {
                        c.start - middle
                    } else {
                        (middle - c.end()).max(0.)
                    }
                };
                let best = (0..track.clips.len())
                    .min_by(|a, b| near(&track.clips[*a]).total_cmp(&near(&track.clips[*b])));
                if let Some(i) = best {
                    break Some((row as usize, i));
                }
                row += dy as isize;
            }
        };
        if let Some((t, i)) = next {
            self.take(t, i);
            self.controls.set_focus(Some(self.key_of(t, i)));
            let clip = &self.tracks[t].clips[i];
            let v = clip.start
                + clip
                    .length
                    .min(f64::from(self.lane.width) / self.view.goal().px)
                    * 0.5;
            self.view.show(v, self.lane, self.whole(), ctx.theme);
        }
        true
    }
    fn head_width(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if wide < s.s8 * 18. {
            target(ctx) + s.s1
        } else {
            s.s8 * 4.
        }
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words.tools;
        let least = 0.5 / self.rate;
        let at = self.position;
        let cut = self.tracks.iter().flat_map(|t| &t.clips);
        let cut = cut
            .into_iter()
            .any(|c| at > c.start + least && at < c.end() - least);
        vec![
            Tool::new(UNDO, Glyph::Icon(IconName::Undo), &w[0], self.can_undo()),
            Tool::new(REDO, Glyph::Icon(IconName::Redo), &w[1], self.can_redo()),
            Tool::new(SPLIT, SCISSORS, &w[2], cut).apart(),
            Tool::new(
                REMOVE,
                Glyph::Icon(IconName::Trash),
                &w[3],
                self.chosen.is_some(),
            ),
            Tool::new(AWAY, ZOOM_OUT, &w[4], true).apart(),
            Tool::new(CLOSER, ZOOM_IN, &w[5], true),
            Tool::new(ALL, FIT, &w[6], true),
        ]
    }
    fn ruler_high(ctx: &UiContext<'_>) -> f32 {
        target(ctx).max(ctx.theme.spacing.s8)
    }
    fn paint_ruler(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        const STEPS: [f64; 17] = [
            0.1, 0.2, 0.5, 1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 900., 1800., 3600.,
            7200.,
        ];
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.ruler;
        let view = self.view.now;
        let size = t.type_scale.label;
        let fine = view.px * 0.5 > f64::from(s.s8 * 2.);
        let widest = clock(view.end(r), fine);
        let words = font::measure_text(&widest, size, FontWeight::Regular).width;
        let step = mark_step(f64::from(words + s.s6) / view.px, &STEPS);
        c.push_clip(r);
        let small = step / 5.;
        let first = (view.at / small).floor() as i64;
        let base = r.bottom();
        for n in first.. {
            let v = n as f64 * small;
            let x = view.x(r, v);
            if x > r.right() {
                break;
            }
            let big = n.rem_euclid(5) == 0;
            let high = if big { s.s2 } else { s.s1 };
            let ink = if big { p.border_strong } else { p.border };
            let x = x.round() + 0.5;
            c.draw_line(Point::new(x, base - high), Point::new(x, base), 1., ink);
            if big {
                let at = Rect::new(x + s.s1, r.y, words + s.s2, r.height - s.s2);
                let label = clock(v, step < 1.);
                // The flag of the playhead covers what is under it.
                let own = font::measure_text(&label, size, FontWeight::Regular).width;
                let flag = self.flag(ctx);
                if at.x < flag.right() && at.x + own > flag.x {
                    continue;
                }
                if at.right() <= r.right() + s.s2 {
                    line_label(c, at, &label, size, FontWeight::Regular, p.muted, false);
                }
            }
        }
        c.pop_clip();
    }
    fn paint_clip(&self, c: &mut Canvas<'_>, (n, i, r): (usize, usize, Rect), ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let track = &self.tracks[n];
        let clip = &track.clips[i];
        let on = self.chosen.as_ref() == Some(&clip.id);
        let look = self.controls.look(self.id, self.key_of(n, i), ctx);
        let round = CornerRadii::all(t.radii.sm.min(r.width * 0.5));
        let own = clip.color.unwrap_or(match track.kind {
            TrackKind::Picture => 0,
            TrackKind::Sound => 2,
            TrackKind::Words => 4,
        });
        let color = data_color(t, own);
        let k = match (track.off, look.hover) {
            (true, _) => 0.93,
            (_, true) => 0.68,
            _ => 0.74,
        };
        let fill = color.mix(p.surface, k);
        c.fill_rounded_rect(r, round, fill);
        let Some(shown) = r.intersection(&self.lane) else {
            return;
        };
        let inner = r.inset(Insets::all(1.));
        c.push_clip(shown);
        let size = t.type_scale.label;
        let line = font::line_height(size);
        let named = r.width > s.s8;
        match track.kind {
            TrackKind::Picture => {
                if let Some(first) = clip.pictures.first() {
                    let high = inner.height;
                    let aspect = first.width() as f32 / first.height().max(1) as f32;
                    let tile = (high * aspect).max(s.s4);
                    let from = ((shown.x - inner.x) / tile).floor().max(0.) as usize;
                    for n in from.. {
                        let x = inner.x + n as f32 * tile;
                        if x >= shown.right().min(inner.right()) {
                            break;
                        }
                        let into = clip.from + f64::from(x - inner.x) / self.view.now.px;
                        let k = if clip.whole.is_finite() {
                            into / clip.whole.max(1e-6)
                        } else {
                            0.
                        };
                        let at = (k * clip.pictures.len() as f64) as usize;
                        let picture = &clip.pictures[at.min(clip.pictures.len() - 1)];
                        let cell = Rect::new(x, inner.y, tile, high);
                        let Some(cell) = cell.intersection(&inner) else {
                            continue;
                        };
                        let whole = Rect::new(x, inner.y, tile, high);
                        let mut corners = CornerRadii::ZERO;
                        if n == 0 {
                            let k = round.inner(1.);
                            corners.top_left = k.top_left;
                            corners.bottom_left = k.bottom_left;
                        }
                        let faint = if track.off { 0.35 } else { 1. };
                        c.draw_shared_image(picture, whole, cell, corners, faint);
                    }
                }
            }
            TrackKind::Sound => {
                let top = if named { line } else { 0. };
                let room = Rect::new(inner.x, inner.y + top, inner.width, inner.height - top);
                let ink = color.mix(p.surface, if track.off { 0.7 } else { 0.12 });
                self.paint_wave(c, clip, room, shown, ink);
            }
            TrackKind::Words => {}
        }
        if named {
            let words = &clip.name;
            // The name stays in view while a long clip goes on to the left.
            let handle = if on && Self::holds_ends(r, ctx) {
                s.s3
            } else {
                0.
            };
            let x = (r.x + handle).max(self.lane.x) + s.s1_5;
            let wide = font::measure_text(words, size, FontWeight::Medium)
                .width
                .ceil()
                + 1.;
            let room = (r.right() - handle - x - s.s1).max(0.);
            let y = if track.kind == TrackKind::Words {
                r.center().y - line * 0.5
            } else {
                r.y + s.s0_5
            };
            let at = Rect::new(x, y, wide.min(room), line);
            if track.kind == TrackKind::Picture && !clip.pictures.is_empty() {
                let back = Rect::new(at.x - s.s1, at.y, at.width + s.s2, at.height);
                c.fill_rounded_rect(
                    back,
                    CornerRadii::all(t.radii.xs),
                    p.surface.with_alpha(0.86),
                );
            }
            let ink = if track.off { p.muted } else { p.text };
            line_label(c, at, words, size, FontWeight::Medium, ink, false);
        }
        c.pop_clip();
        c.push_clip(self.lane.inflate(t.focus_offset + t.focus_width));
        let edge = if on {
            p.accent
        } else {
            color.mix(p.surface, 0.35)
        };
        let width = if on { t.focus_width } else { t.border_width() };
        c.stroke_rounded_rect(r, round, width, edge);
        ring(c, r, round, look, t);
        c.pop_clip();
    }
    fn paint_wave(
        &self,
        c: &mut Canvas<'_>,
        clip: &TimelineClip,
        r: Rect,
        shown: Rect,
        ink: Color,
    ) {
        let (n, mid) = (clip.peaks.len(), r.center().y);
        let whole = if clip.whole.is_finite() {
            clip.whole
        } else {
            clip.length
        };
        let (a, b) = (shown.x.max(r.x), shown.right().min(r.right()));
        if n == 0 || b <= a {
            c.draw_line(Point::new(a, mid), Point::new(b.max(a), mid), 1., ink);
            return;
        }
        let at = |x: f32| {
            let v = clip.from + f64::from(x - r.x) / self.view.now.px;
            v / whole.max(1e-6) * n as f64
        };
        const STEP: f32 = 2.;
        let count = ((b - a) / STEP).ceil() as usize;
        let mut top = Vec::with_capacity(count * 2 + 2);
        // The same bars wherever the view begins, so that the wave does not flicker on its way.
        let first = ((a - r.x) / STEP).floor();
        for i in 0..=count {
            let x = r.x + (first + i as f32) * STEP;
            let (from, to) = (at(x).max(0.) as usize, at(x + STEP).max(0.).ceil() as usize);
            let to = to.clamp(from + 1, n.max(from + 1));
            let loud = clip.peaks.get(from.min(n)..to.min(n)).unwrap_or(&[]);
            let loud = loud.iter().copied().fold(0_f32, f32::max).clamp(0., 1.);
            top.push(Point::new(x, (loud * r.height * 0.46).max(0.5)));
        }
        let lower = top.iter().rev().map(|p| Point::new(p.x, mid + p.y));
        let all: Vec<_> = top
            .iter()
            .map(|p| Point::new(p.x, mid - p.y))
            .chain(lower)
            .collect();
        c.fill_polygon(&all, ink);
    }
    fn paint_ends(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let Some(&(_, _, r)) = self
            .seen
            .iter()
            .find(|(t, i, _)| Some(&self.tracks[*t].clips[*i].id) == self.chosen.as_ref())
        else {
            return;
        };
        for (key, x) in [(START, r.x), (END, r.right())] {
            if !self.controls.has(key) {
                continue;
            }
            let look = self.controls.look(self.id, key, ctx);
            let wide = s.s3;
            let inside = Self::holds_ends(r, ctx);
            let x = match (key == START, inside) {
                (true, true) => x,
                (false, true) => x - wide,
                (true, false) => x - wide + 1.,
                (false, false) => x - 1.,
            };
            let at = Rect::new(x, r.y, wide, r.height);
            let k = t.radii.sm;
            let mut round = CornerRadii::ZERO;
            if key == START {
                (round.top_left, round.bottom_left) = (k, k);
            } else {
                (round.top_right, round.bottom_right) = (k, k);
            }
            let fill = if look.hover || look.press {
                p.accent.mix(p.surface, 0.15)
            } else {
                p.accent
            };
            c.fill_rounded_rect(at, round, fill);
            let o = at.center();
            let high = (r.height * 0.18).min(s.s3);
            let (a, b) = (Point::new(o.x, o.y - high), Point::new(o.x, o.y + high));
            c.draw_line(a, b, s.s0_5, p.accent_text);
            ring(c, at, round, look, t);
        }
    }
    /// Whether the clip is long enough to carry the two handles itself.
    fn holds_ends(r: Rect, ctx: &UiContext<'_>) -> bool {
        r.width > ctx.theme.spacing.s8 * 1.5
    }
    fn paint_line(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let bottom = self.lane.bottom();
        if let Some(v) = self.caught {
            let x = self.view.now.x(self.lane, v);
            if x >= self.lane.x && x <= self.lane.right() {
                let (a, b) = (Point::new(x, self.lane.y), Point::new(x, bottom));
                c.draw_line(a, b, 1., p.accent_ink);
            }
        }
        let x = self.view.now.x(self.lane, self.position);
        if x < self.lane.x - 0.5 || x > self.lane.right() + 0.5 {
            return;
        }
        let look = self.controls.look(self.id, POSITION, ctx);
        // The words of the time stand on a flag at the line.
        let fine = clock(self.position, true);
        let size = t.type_scale.label;
        let flag = self.flag(ctx);
        let high = flag.height;
        let (a, b) = (Point::new(x, flag.bottom() - 1.), Point::new(x, bottom));
        c.draw_line(a, b, s.s0_5 * 1.5, p.surface);
        c.draw_line(a, b, s.s0_5 * 0.75, p.text);
        let round = CornerRadii::all(t.radii.control().min(high * 0.5));
        c.fill_rounded_rect(flag, round, p.text);
        line_label(c, flag, &fine, size, FontWeight::SemiBold, p.bg, true);
        ring(c, flag, round, look, t);
    }
    /// Where the flag with the time stands. Empty when the playhead is not in sight.
    fn flag(&self, ctx: &UiContext<'_>) -> Rect {
        let (size, s) = (ctx.theme.type_scale.label, ctx.theme.spacing);
        let x = self.view.now.x(self.lane, self.position);
        if x < self.lane.x - 0.5 || x > self.lane.right() + 0.5 {
            return Rect::ZERO;
        }
        let fine = clock(self.position, true);
        let wide = font::measure_text(&fine, size, FontWeight::SemiBold)
            .width
            .ceil()
            + s.s2 * 2.;
        let high = font::line_height(size) + s.s0_5;
        let left = (x - wide * 0.5).clamp(self.lane.x, (self.lane.right() - wide).max(self.lane.x));
        Rect::new(left, self.ruler.y + s.s0_5, wide, high)
    }
    fn paint_overview(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.strip;
        let whole = self.whole();
        let all = Span::all(r, whole);
        let bar = Rect::new(r.x, r.center().y - s.s1_5, r.width, s.s3);
        let round = CornerRadii::all(t.radii.xs);
        c.fill_rounded_rect(bar, round, p.surface_sunken);
        let rows = self.tracks.len().max(1) as f32;
        let high = ((bar.height - s.s1) / rows).max(1.);
        for (n, track) in self.tracks.iter().enumerate() {
            let y = bar.y + s.s0_5 + n as f32 * high;
            let ink = p.muted.mix(p.surface, if track.off { 0.75 } else { 0.35 });
            // Clips that touch at this size are one bar.
            let mut run: Option<(f32, f32)> = None;
            let put = |c: &mut Canvas<'_>, (a, b): (f32, f32)| {
                let w = (b - a).max(1.);
                c.fill_rect(Rect::new(a, y, w, (high - 1.).max(1.)), ink);
            };
            for clip in &track.clips {
                let (a, b) = (all.x(r, clip.start), all.x(r, clip.end()));
                run = match run {
                    Some((x, y)) if a - y < 1. => Some((x, b.max(y))),
                    other => {
                        if let Some(done) = other {
                            put(c, done);
                        }
                        Some((a, b))
                    }
                };
            }
            if let Some(done) = run {
                put(c, done);
            }
        }
        let look = self.controls.look(self.id, OVERVIEW, ctx);
        let view = self.view.now;
        let (a, b) = (all.x(r, view.at), all.x(r, view.end(self.lane)));
        let window = Rect::new(
            a,
            bar.y - 1.,
            (b.min(r.right()) - a).max(s.s2),
            bar.height + 2.,
        );
        let tint = if look.hover || look.press { 0.2 } else { 0.12 };
        c.fill_rounded_rect(window, round, p.text.with_alpha(tint));
        c.stroke_rounded_rect(window, round, t.border_width().max(1.), p.border_strong);
        ring(c, window, round, look, t);
        let x = all.x(r, self.position);
        c.fill_rect(
            Rect::new(x - 0.75, bar.y - 1., 1.5, bar.height + 2.),
            p.text,
        );
    }
}
impl Widget for VideoTimeline {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 40.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        let rows: f32 = self.tracks.iter().map(|t| t.high(ctx) + s.s1).sum();
        let rows = rows.max(s.s8 * 2.);
        let high = tools + s.s2 + Self::ruler_high(ctx) + s.s1 + rows + s.s1 + target(ctx);
        c.constrain(Size::new(wide, high.ceil()))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let list = self.tool_list();
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let head = self.head_width(r.width, ctx);
        let left = r.x + head;
        let wide = (r.right() - left).max(1.);
        self.ruler = Rect::new(left, tools.bottom() + s.s2, wide, Self::ruler_high(ctx));
        let top = self.ruler.bottom() + s.s1;
        self.rows.clear();
        let mut y = top;
        for track in &self.tracks {
            self.rows.push(Rect::new(left, y, wide, track.high(ctx)));
            y += track.high(ctx) + s.s1;
        }
        y = y.max(top + s.s8 * 2.);
        self.lane = Rect::new(left, top, wide, y - s.s1 - top);
        self.strip = Rect::new(left, y, wide, target(ctx));
        let (lane, whole) = (self.lane, self.whole());
        self.view.settle(lane, whole);
        if self.playing && self.pull.is_none() && self.carry.is_none() && !self.view.active() {
            let x = self.view.now.x(lane, self.position);
            if x > lane.right() - s.s4 || x < lane.x {
                let at = self.position - f64::from(lane.width * 0.1) / self.view.now.px;
                let to = Span {
                    at,
                    ..self.view.now
                };
                self.view.go(to, lane, whole, ctx.theme);
            }
        }
        let view = self.view.now;
        let length = self.length();
        let deed = Deed::Turn(
            [self.position, 0., length, 1. / self.rate],
            clock(self.position, true),
        );
        if length > 0. {
            let words = self.words.position.as_str();
            self.controls.add(POSITION, self.ruler, words, deed, true);
            self.controls.grip(self.ruler);
        }
        for (n, track) in self.tracks.iter().enumerate() {
            let side = target(ctx);
            let row = self.rows[n];
            let at = Rect::new(r.x, row.center().y - side * 0.5, side, side);
            let words = &self.words.switches[usize::from(track.kind == TrackKind::Sound)];
            let name = words.replace("{}", &track.name);
            self.controls
                .add(TRACK + n, at, name, Deed::Toggle(!track.off), true);
        }
        self.seen.clear();
        let (first, last) = (view.at, view.end(lane));
        let mut key = CLIP;
        for (n, track) in self.tracks.iter().enumerate() {
            for (i, clip) in track.clips.iter().enumerate() {
                let own = Some(&clip.id) == self.chosen.as_ref();
                if clip.end() < first || clip.start > last {
                    continue;
                }
                let (a, b) = (view.x(lane, clip.start), view.x(lane, clip.end()));
                let row = self.rows[n];
                // A hair between two clips that touch.
                let at = Rect::new(a, row.y, (b - a - 1.).max(1.), row.height);
                self.seen.push((n, i, at));
                if own {
                    // Most of the zone lies outside, so that a short clip can still be moved.
                    let least = target(ctx);
                    let out = least - s.s3;
                    let ends = [
                        (START, 0, at.x - out, clip.start),
                        (END, 1, at.right() - s.s3, clip.end()),
                    ];
                    for (key, word, x, v) in ends {
                        let zone = Rect::new(x, at.y, least, at.height.max(least));
                        let Some(zone) = zone.intersection(&lane) else {
                            continue;
                        };
                        if zone.width < least - 0.5 {
                            continue;
                        }
                        let name = self.words.ends[word].replace("{}", &clip.name);
                        let deed = Deed::Turn([v, 0., whole, 1. / self.rate], clock(v, true));
                        self.controls.add(key, zone, name, deed, true);
                        self.controls.grip(zone);
                    }
                }
            }
        }
        for &(n, i, at) in &self.seen {
            let clip = &self.tracks[n].clips[i];
            let own = Some(&clip.id) == self.chosen.as_ref();
            // What is no wider than a line cannot be pressed. It can after a closer look.
            let Some(shown) = at.intersection(&lane) else {
                continue;
            };
            if shown.width < s.s1 && !own {
                continue;
            }
            key = key.max(CLIP);
            let zone = reach(shown, target(ctx));
            let zone = kept(zone, lane);
            let name = self
                .words
                .clip
                .replace("{name}", &clip.name)
                .replace("{start}", &clock(clip.start, true))
                .replace("{end}", &clock(clip.end(), true));
            let deed = Deed::Turn(
                [clip.start, 0., whole, 1. / self.rate],
                clock(clip.start, true),
            );
            let key = CLIP
                + self.tracks[..n]
                    .iter()
                    .map(|t| t.clips.len())
                    .sum::<usize>()
                + i;
            self.controls.add(key, zone, name, deed, true);
            self.controls.exact(shown);
            self.controls.among(own);
            if own {
                self.controls.grip(zone);
            }
        }
        let shown = f64::from(lane.width) / view.px;
        let text = format!(
            "{} – {}",
            clock(view.at, false),
            clock(view.end(lane), false)
        );
        let deed = Deed::Turn([view.at, 0., (whole - shown).max(0.), shown * 0.25], text);
        if whole - shown > 1e-6 {
            let words = self.words.overview.as_str();
            self.controls.add(OVERVIEW, self.strip, words, deed, true);
            self.controls.grip(self.strip);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        self.paint_ruler(c, ctx);
        let round = CornerRadii::all(t.radii.sm);
        for (n, track) in self.tracks.iter().enumerate() {
            let Some(&row) = self.rows.get(n) else {
                continue;
            };
            c.fill_rounded_rect(row, round, p.surface_sunken);
            let look = self.controls.look(self.id, TRACK + n, ctx);
            let at = self.controls.rect(TRACK + n);
            let icon = match (track.kind, track.off) {
                (TrackKind::Sound, false) => IconName::Volume,
                (TrackKind::Sound, true) => IconName::VolumeOff,
                (_, false) => IconName::Eye,
                (_, true) => IconName::EyeOff,
            };
            let mut tool = Tool::new(TRACK + n, Glyph::Icon(icon), "", true);
            tool.enabled = true;
            tool_face(c, at, &tool, look, t);
            let x = at.right() + s.s1;
            let words = Rect::new(x, row.y, (row.x - x - s.s2).max(0.), row.height);
            if words.width > s.s8 {
                let ink = if track.off { p.muted } else { p.text };
                let size = t.type_scale.copy;
                line_label(c, words, &track.name, size, FontWeight::Medium, ink, false);
            }
        }
        if self.length() <= 0. {
            let (size, ink) = (t.type_scale.copy, p.muted);
            line_label(
                c,
                self.lane,
                &self.words.empty,
                size,
                FontWeight::Regular,
                ink,
                true,
            );
        }
        c.push_clip(self.lane.inflate(s.s1));
        for &seen in &self.seen {
            self.paint_clip(c, seen, ctx);
        }
        self.paint_ends(c, ctx);
        c.pop_clip();
        self.paint_line(c, ctx);
        self.paint_overview(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.view.active()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let (lane, whole) = (self.lane, self.whole());
        let inside = |p: Point| {
            let all = Rect::new(
                lane.x,
                self.ruler.y,
                lane.width,
                self.strip.bottom() - self.ruler.y,
            );
            all.contains_half_open(p)
        };
        let mut response = match *e {
            Event::Tick { .. } => EventResponse {
                needs_repaint: self.view.tick(e, ctx.theme),
                ..EventResponse::IGNORED
            },
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if inside(pos) => {
                if modifiers.primary() || modifiers.ctrl {
                    let by = (-f64::from(delta_y) * 0.01).exp2();
                    self.view.zoom(by, pos.x, (lane, whole), None);
                    DONE
                } else {
                    let dx = if modifiers.shift && delta_x == 0. {
                        delta_y
                    } else {
                        delta_x
                    };
                    let sideways = dx != 0. && (modifiers.shift || delta_x.abs() > delta_y.abs());
                    if sideways && self.view.pan(dx, lane, whole) {
                        DONE
                    } else {
                        EventResponse::IGNORED
                    }
                }
            }
            Event::Magnify { pos, delta } if inside(pos) => {
                let by = f64::from((1. + delta).max(0.1));
                self.view.zoom(by, pos.x, (lane, whole), None);
                DONE
            }
            Event::KeyDown { .. } if self.key(e, ctx) => DONE,
            _ => {
                let (mut response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                if let Event::PointerMove(pos) = *e {
                    let on = |key| self.controls.at(pos) == Some(key);
                    let end = self.pull.as_ref().map(|p| p.hold);
                    if matches!(end, Some(Hold::Start | Hold::End))
                        || end.is_none() && (on(START) || on(END))
                    {
                        response.cursor = Some(CursorIcon::ResizeEW);
                    } else if self.pull.as_ref().is_some_and(|p| p.moved) {
                        response.cursor = Some(CursorIcon::Grabbing);
                    }
                }
                // A press beside every clip chooses none.
                if let Event::PointerUp { pos, .. } = *e {
                    let free = !response.handled && lane.contains_half_open(pos);
                    if free && self.chosen.take().is_some() {
                        self.changes.push_back(TimelineChange::Chosen(None));
                        response = DONE;
                    }
                }
                response
            }
        };
        response.request_tick |= self.wants_tick();
        response
    }
    craft_access!();
}
