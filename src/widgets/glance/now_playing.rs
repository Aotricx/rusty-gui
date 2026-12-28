//! What plays: the record comes out of its cover and turns, and slides back in when it waits.
use super::home_parts::{
    Act, Controls, Deed, Look, Sign, along, band, card_access, card_methods, draw_sign, ink_on,
    light, of_hue, on_ring, paper, sign_disc, text, tick,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{
    AccessAction, font,
    media::{PlayerStage, PlayerStatus},
    prelude::*,
    scene::ImageData,
    theme_presets::data_color,
    widgets::voice::{clock, peak_bars},
};
use std::f32::consts::TAU;
use std::{sync::Arc, time::Duration};

/// A piece of music, a broadcast or a book that is read aloud.
#[derive(Clone, Debug, Default)]
pub struct PlayingTrack {
    title: String,
    artist: String,
    album: String,
    length: Option<Duration>,
    peaks: Vec<f32>,
    cover: Option<Arc<ImageData>>,
    /// The hue of the cover, and how colorful it is.
    hue: Option<(f32, f32)>,
}
impl PlayingTrack {
    /// What it is called and who made it.
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            artist: artist.into(),
            ..Self::default()
        }
    }
    /// What it is a part of. Tracks of one album have the same drawn cover.
    #[must_use]
    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = album.into();
        self
    }
    /// How long it is. Leave it out for a broadcast.
    #[must_use]
    pub fn with_length(mut self, length: Duration) -> Self {
        self.length = Some(length).filter(|l| !l.is_zero());
        self
    }
    /// How loud it is from the beginning to the end, from 0 to 1, see
    /// [`peaks`](crate::media::peaks). Without this the card draws a plain line.
    #[must_use]
    pub fn with_peaks(mut self, peaks: impl IntoIterator<Item = f32>) -> Self {
        let loud = |v: f32| if v.is_finite() { v.clamp(0., 1.) } else { 0. };
        self.peaks = peaks.into_iter().map(loud).collect();
        self
    }
    /// The picture on its cover. The card takes its color from it. Without this it draws a cover
    /// of its own.
    #[must_use]
    pub fn with_cover(mut self, cover: Arc<ImageData>) -> Self {
        self.hue = main_hue(&cover);
        self.cover = Some(cover).filter(|c| !c.is_empty());
        self
    }
    /// The same number for all of an album.
    fn seed(&self) -> u32 {
        let of = if self.album.is_empty() {
            &self.title
        } else {
            &self.album
        };
        let bytes = self.artist.bytes().chain(of.bytes());
        bytes.fold(0x811c_9dc5, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        })
    }
}
/// The hue most of the colorful part of a picture has, and how colorful that is.
fn main_hue(image: &ImageData) -> Option<(f32, f32)> {
    let pixels = image.rgba();
    let step = (pixels.len() / 4 / 1024).max(1);
    let (mut x, mut y, mut all, mut count) = (0., 0., 0., 0.);
    for p in pixels.chunks_exact(4).step_by(step) {
        let c = Color::rgb(p[0], p[1], p[2]).to_oklch();
        // The colorful ones count more.
        let weight = c.c * f32::from(p[3]) / 255.;
        let (sin, cos) = c.h.to_radians().sin_cos();
        x += cos * weight;
        y += sin * weight;
        all += weight;
        count += 1.;
    }
    (count > 0.).then(|| {
        let chroma: f32 = all / count;
        (y.atan2(x).to_degrees(), chroma)
    })
}

/// What a person wants from the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayChange {
    /// Play, or wait.
    Playing(bool),
    /// The track before, or the beginning of this one.
    Previous,
    /// The next track.
    Next,
    /// Go on from here.
    Seek(Duration),
    /// Keep it as a favorite, or do not.
    Liked(bool),
}

/// The words on a [`NowPlaying`]. Most of them are only heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayWords {
    /// Names of the button: while it waits, and while it plays.
    pub button: [String; 2],
    /// Names of the buttons for the track before and the next one.
    pub skip: [String; 2],
    /// Name of the line that shows how far it is.
    pub position: String,
    /// Name of the button for a favorite.
    pub like: String,
    /// Stands in the place of the length when there is none.
    pub endless: String,
}
impl Default for PlayWords {
    fn default() -> Self {
        Self {
            button: ["Play", "Pause"].map(Into::into),
            skip: ["Previous", "Next"].map(Into::into),
            position: "Position".into(),
            like: "Favorite".into(),
            endless: "Live".into(),
        }
    }
}

/// What plays right now, in three sizes.
///
/// The record comes out of its cover and turns while it plays, and slides back in while it waits.
/// It plays nothing itself. Tell it where the player is with [`Self::follow`] or
/// [`Self::set_position`]. Between two reports it counts the seconds by itself.
///
/// ```
/// use rusty_gui::{NowPlaying, PlayChange, PlayingTrack};
/// use std::time::Duration;
/// let track = PlayingTrack::new("Low Tide", "Paper Harbour").with_length(Duration::from_secs(235));
/// let mut card = NowPlaying::new(track).with_playing(true);
/// card.set_position(Duration::from_secs(90));
/// assert_eq!(card.position().as_secs(), 90);
/// assert_eq!(card.take_change(), None::<PlayChange>);
/// ```
#[derive(Debug)]
pub struct NowPlaying {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    track: PlayingTrack,
    playing: bool,
    position: Duration,
    /// Where the hand holds the position.
    hand: Option<Duration>,
    liked: Option<bool>,
    words: PlayWords,
    change: Option<PlayChange>,
    /// How far the record is out of its cover.
    out: Animated<f32>,
    spin: f32,
    waited: f32,
    lively: bool,
    shown: bool,
    places: Places,
}
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    /// How many lines the title has in Small and Medium.
    lines: usize,
    wave: Rect,
    times: Rect,
}
const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const PLAY: usize = 3;
const PREVIOUS: usize = 4;
const NEXT: usize = 5;
const LIKE: usize = 6;
const POSITION: usize = 7;
/// Milliseconds between two pictures while only the record turns.
const FRAME: f32 = 50.;
/// Seconds of one step with an arrow key.
const STEP: f64 = 5.;

impl NowPlaying {
    /// A card for `track`, which waits.
    pub fn new(track: PlayingTrack) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            track,
            playing: false,
            position: Duration::ZERO,
            hand: None,
            liked: None,
            words: PlayWords::default(),
            change: None,
            out: Animated::new(0., Pace::Slow, Easing::EaseInOutCubic),
            spin: 0.,
            waited: 0.,
            lively: true,
            shown: false,
            places: Places::default(),
        }
    }
    /// Whether it plays.
    #[must_use]
    pub fn with_playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }
    /// How far it is.
    #[must_use]
    pub fn with_position(mut self, at: Duration) -> Self {
        self.set_position(at);
        self
    }
    /// Adds a button for favorites, and whether this is one.
    #[must_use]
    pub fn with_liked(mut self, liked: bool) -> Self {
        self.liked = Some(liked);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: PlayWords) -> Self {
        self.words = words;
        self
    }
    /// Whether it plays.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// How far it is.
    #[must_use]
    pub fn position(&self) -> Duration {
        self.position
    }
    /// Shows another track, from its beginning.
    pub fn set_track(&mut self, track: PlayingTrack) {
        self.track = track;
        self.position = Duration::ZERO;
        self.hand = None;
        // A new record comes out of a new cover.
        self.out.snap_to(0.);
    }
    /// Says whether it plays.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }
    /// Says how far it is.
    pub fn set_position(&mut self, at: Duration) {
        self.position = self.fit(at);
    }
    /// Takes place, length and movement from a [`Player`](crate::media::Player).
    pub fn follow(&mut self, status: &PlayerStatus) {
        if status.length.is_some() {
            self.track.length = status.length.filter(|l| !l.is_zero());
        }
        self.set_position(status.at);
        self.playing = status.stage == PlayerStage::Playing;
    }
    /// Says whether it is a favorite.
    pub fn set_liked(&mut self, liked: bool) {
        self.liked = Some(liked);
    }
    /// What a person asked for since the last call.
    pub fn take_change(&mut self) -> Option<PlayChange> {
        self.change.take()
    }
    card_methods!();

    fn fit(&self, at: Duration) -> Duration {
        self.track.length.map_or(at, |all| at.min(all))
    }
    /// Whether time goes by on the card.
    fn runs(&self) -> bool {
        self.playing && self.card.state().is_live()
    }
    /// What is shown: where the hand is, or where the music is.
    fn at(&self) -> Duration {
        self.hand.unwrap_or(self.position)
    }
    fn part(&self) -> f32 {
        let part = |all: Duration| self.at().as_secs_f32() / all.as_secs_f32();
        self.track.length.map_or(0., part)
    }
    fn act(&mut self, act: Act) {
        let seek = |me: &mut Self, to: f64| {
            me.position = me.fit(Duration::try_from_secs_f64(to.max(0.)).unwrap_or(Duration::MAX));
            me.change = Some(PlayChange::Seek(me.position));
        };
        let all = self.track.length.unwrap_or_default().as_secs_f64();
        let now = self.position.as_secs_f64();
        match act {
            Act::Press(PLAY) => {
                self.playing = !self.playing;
                self.change = Some(PlayChange::Playing(self.playing));
            }
            Act::Press(PREVIOUS) => self.change = Some(PlayChange::Previous),
            Act::Press(NEXT) => self.change = Some(PlayChange::Next),
            Act::Press(LIKE) => {
                let liked = !self.liked.unwrap_or(false);
                self.liked = Some(liked);
                self.change = Some(PlayChange::Liked(liked));
            }
            Act::Drag(_, pos) => {
                let to = along(self.places.wave, pos.x) * all;
                self.hand = Duration::try_from_secs_f64(to).ok();
            }
            Act::Drop(POSITION) => {
                if let Some(to) = self.hand.take() {
                    seek(self, to.as_secs_f64());
                }
            }
            Act::Undo(_) => self.hand = None,
            Act::Step(_, n) => seek(self, now + n * STEP),
            Act::End(_, last) => seek(self, if last { all } else { 0. }),
            Act::Set(_, v) => seek(self, v),
            Act::Press(_) | Act::Drop(_) => {}
        }
    }
    fn aim(&self) -> f32 {
        f32::from(self.playing && self.card.state().has_value())
    }
    /// Who made it, and what it is a part of.
    fn detail(&self) -> String {
        let (artist, album) = (&self.track.artist, &self.track.album);
        if album.is_empty() || self.card.size() != GlanceSize::Large {
            artist.clone()
        } else {
            format!("{artist}  ·  {album}")
        }
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = String::new();
        let state = self.card.state();
        if state.has_value() {
            let parts = [&self.track.title, &self.track.artist, &self.track.album];
            let parts: Vec<_> = parts.iter().filter(|s| !s.is_empty()).collect();
            for part in parts {
                out += if out.is_empty() { "" } else { ", " };
                out += part;
            }
        }
        if let Some(words) = state.words() {
            out += if out.is_empty() { "" } else { ", " };
            out += words;
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    /// The color of the cover, strong enough for a shape on the card.
    fn color(&self, t: &Theme) -> Color {
        let color = match (&self.track.cover, self.track.hue) {
            // A picture without color.
            (Some(_), Some((_, chroma))) if chroma < 0.02 => t.palette.text,
            (Some(_), Some((hue, chroma))) => of_hue(t, hue, 0.6, (chroma * 2.).clamp(0.09, 0.17)),
            _ => art_colors(self.track.seed(), t)[0],
        };
        self.card.state().tint(color, t)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), self.card.content(t));
        let (disc, touch) = (t.control_heights.md, ctx.control_height());
        let room = ((touch - disc) * 0.5).max(0.);
        let mut places = Places::default();
        let middle =
            |x: f32, y: f32, side: f32| Rect::new(x - side * 0.5, y - side * 0.5, side, side);
        let mut buttons: Vec<(usize, Rect)> = Vec::new();
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
                let y = inner.bottom() - first - s.s0_5 - second;
                let wide = inner.width - disc - s.s2;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                // A long title takes both lines, unless the second has to tell the state.
                let state = self.card.state();
                let long =
                    state.is_live() && title_lines(&self.track.title, a.copy_lg, wide).len() > 1;
                if long {
                    places.lines = 2;
                    title = Rect::new(inner.x, y, wide, inner.bottom() - y);
                } else {
                    title = Rect::new(inner.x, y, wide, first);
                }
                detail = Rect::new(inner.x, inner.bottom() - second, wide, second);
                let at = (y + inner.bottom()) * 0.5;
                buttons.push((PLAY, middle(inner.right() - disc * 0.5, at, disc)));
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.42).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                let wide = picture.x - s.s3 - inner.x;
                let first = font::line_height(a.heading);
                places.lines = title_lines(&self.track.title, a.heading, wide).len();
                let high = first * places.lines as f32;
                title = Rect::new(inner.x, inner.y, wide, high);
                let second = font::line_height(a.copy);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, wide, second);
                let y = inner.bottom() - disc * 0.5;
                // On a phone there is room for two.
                let keys: &[usize] = if ctx.compact {
                    &[PLAY, NEXT]
                } else {
                    &[PREVIOUS, PLAY, NEXT]
                };
                let gap = (wide - disc * 3.) * 0.5;
                let step = disc
                    + gap.clamp(s.s1, s.s3).max(if ctx.compact {
                        touch - disc + s.touch_gap
                    } else {
                        0.
                    });
                buttons.extend(keys.iter().enumerate().map(|(i, key)| {
                    (
                        *key,
                        middle(inner.x + disc * 0.5 + step * i as f32, y, disc),
                    )
                }));
            }
            GlanceSize::Large => {
                let big = t.control_heights.touch.max(disc);
                let y = inner.bottom() - big * 0.5;
                let step = big * 0.5 + s.s5 + touch * 0.5;
                let x = inner.center().x;
                buttons.push((PREVIOUS, middle(x - step, y, disc)));
                buttons.push((PLAY, middle(x, y, big)));
                buttons.push((NEXT, middle(x + step, y, disc)));
                let mut bottom = inner.bottom() - big - s.s2;
                if self.track.length.is_some() {
                    places.wave = Rect::new(inner.x, bottom - touch, inner.width, touch);
                    bottom = places.wave.y;
                }
                let high = font::line_height(a.label);
                let y = inner.bottom() - big
                    + if self.track.length.is_some() {
                        0.
                    } else {
                        (big - high) * 0.5
                    };
                places.times = Rect::new(inner.x, y, inner.width, high);
                let (first, second) = (font::line_height(a.heading), font::line_height(a.copy));
                let y = bottom - s.s2 - first - s.s0_5 - second;
                let like = self.liked.map_or(0., |_| disc + s.s3);
                title = Rect::new(inner.x, y, inner.width - like, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, title.width, second);
                if self.liked.is_some() {
                    let at = (title.y + detail.bottom()) * 0.5;
                    buttons.push((LIKE, middle(inner.right() - disc * 0.5, at, disc)));
                }
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.places = places;
        let can = self.usable();
        self.controls.start();
        let words = &self.words;
        // Tab goes the way the eye goes.
        for key in [LIKE, POSITION, PREVIOUS, PLAY, NEXT] {
            if key == POSITION {
                if let Some(all) = self.track.length {
                    let now = self.hand.unwrap_or(self.position);
                    let said = format!("{} / {}", clock(now), clock(all));
                    let deed = Deed::Turn([now.as_secs_f64(), 0., all.as_secs_f64(), STEP], said);
                    self.controls
                        .add(POSITION, places.wave, &words.position, deed, can);
                }
                continue;
            }
            let Some((_, place)) = buttons.iter().find(|(k, _)| *k == key) else {
                continue;
            };
            self.card.part(key, *place, ctx);
            let (name, deed) = match key {
                LIKE => (&words.like, Deed::Toggle(self.liked == Some(true))),
                PREVIOUS => (&words.skip[0], Deed::Press),
                NEXT => (&words.skip[1], Deed::Press),
                _ => (&words.button[usize::from(self.playing)], Deed::Press),
            };
            let grow = if place.height > disc { 0. } else { room };
            self.controls.add(key, place.inflate(grow), name, deed, can);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let state = self.card.state();
        let small = self.card.size() == GlanceSize::Small;
        let seed = self.track.seed();
        let color = self.color(t);
        let known = state.has_value();
        // The room takes the colors of the cover.
        let wall = n.step(if dark { 2 } else { 3 });
        c.fill_rect(r, wall);
        let u = r.height;
        if known {
            let second = match self.track.hue {
                Some((hue, chroma)) => of_hue(t, hue + 40., 0.66, chroma.clamp(0.04, 0.15)),
                None => art_colors(seed, t)[1],
            };
            let second = state.tint(second, t);
            let glow = |c: &mut Canvas<'_>, x: f32, y: f32, reach: f32, color, strength| {
                let at = Point::new(r.x + r.width * x, r.y + u * y);
                light(
                    c,
                    r,
                    0.,
                    at,
                    Point::new(u * reach, u * reach),
                    color,
                    strength,
                );
            };
            let strong = if dark { 0.62 } else { 0.7 };
            glow(c, 0.05, 0.1, 1.5, color, strong);
            glow(c, 0.95, 1., 1.5, second, strong);
            glow(c, 0.7, 0., 1., color, strong * 0.6);
        }
        let out = if t.motion.reduced {
            self.aim()
        } else {
            self.out.value()
        };
        // In Medium the arm needs room beside the record.
        let side = (u * if small { 0.78 } else { 0.76 }).min(r.width * 0.54);
        let radius = side * 0.47;
        // Cover, record and arm stand in the middle together.
        let whole = side + radius * out * if small { 1.1 } else { 1.3 };
        let cover = Rect::new(
            r.center().x - whole * 0.5,
            r.y + (u - side) * 0.5,
            side,
            side,
        );
        let round = CornerRadii::all(t.radii.sm);
        if known {
            let from = cover.right() - radius - side * 0.03;
            let o = Point::new(from + (radius * 1.1 + side * 0.03) * out, cover.center().y);
            if out > 0.01 {
                self.paint_record(c, o, radius, t);
            }
            if !small {
                self.paint_arm(c, o, radius, out, t);
            }
        }
        c.draw_elevation_shadow(cover, round, 3, t.mode);
        if !known {
            c.fill_rounded_rect(cover, round, n.step(if dark { 4 } else { 1 }));
            let sign = side * 0.36;
            let place = Rect::new(
                cover.center().x - sign * 0.5,
                cover.center().y - sign * 0.5,
                sign,
                sign,
            );
            draw_sign(c, place, Sign::Note, sign * 0.07, t.palette.muted);
            return;
        }
        match &self.track.cover {
            Some(image) => {
                c.fill_rounded_rect(cover, round, wall);
                c.draw_shared_image(
                    image,
                    fill(image, cover),
                    cover,
                    round,
                    if state.is_live() { 1. } else { 0.5 },
                );
            }
            None => paint_art(c, cover, round, seed, |color| state.tint(color, t), t),
        }
        // The edge of the cardboard catches light.
        c.stroke_rounded_rect(
            cover,
            round,
            t.border_width(),
            Color::WHITE.with_alpha(0.16),
        );
    }
    fn paint_record(&self, c: &mut Canvas<'_>, o: Point, radius: f32, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let (black, white) = (n.step(if dark { 1 } else { 12 }), paper(t));
        let drop = radius * 0.05;
        c.fill_circle(
            Point::new(o.x + drop * 0.4, o.y + drop),
            radius * 1.01,
            black.with_alpha(0.3),
        );
        c.fill_circle(o, radius, black);
        let circle = |c: &mut Canvas<'_>, far: f32, wide: f32, color: Color| {
            let place = Rect::new(o.x - far, o.y - far, far * 2., far * 2.);
            c.stroke_rounded_rect(place, CornerRadii::all(far), wide, color);
        };
        circle(c, radius, 1., black.mix(white, 0.3));
        // The light stays where it is while the record turns.
        for (wide, strength) in [(0.075, 0.05), (0.05, 0.06), (0.024, 0.08)] {
            for turn in [0.14, 0.64] {
                let mut points = vec![o];
                let step = |i: i32| turn + wide * i as f32 / 6.;
                points.extend((-6..=6).map(|i| on_ring(o, radius * 0.985, step(i))));
                c.fill_polygon(&points, white.with_alpha(strength));
            }
        }
        for at in [0.9, 0.8, 0.7, 0.6, 0.5] {
            circle(c, radius * at, 0.75, black.mix(white, 0.14).with_alpha(0.8));
        }
        let state = self.card.state();
        let [first, second] = if self.track.cover.is_some() {
            let first = self.color(t);
            [first, first.mix(white, 0.4)]
        } else {
            art_colors(self.track.seed(), t).map(|color| state.tint(color, t))
        };
        let label = radius * 0.36;
        c.fill_circle(o, label, first);
        // Half of the label is of another color, so that one sees it turn.
        let half: Vec<_> = (0..=24)
            .map(|i| on_ring(o, label, self.spin + i as f32 / 48.))
            .collect();
        c.fill_polygon(&half, second);
        c.fill_circle(o, radius * 0.05, black);
    }
    /// The needle stands where the music is: outside at the beginning, inside at the end.
    fn paint_arm(&self, c: &mut Canvas<'_>, o: Point, radius: f32, out: f32, t: &Theme) {
        if out < 0.4 {
            return;
        }
        let there = ((out - 0.4) / 0.6).clamp(0., 1.);
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let pivot = Point::new(o.x + radius * 1.12, o.y - radius * 0.98);
        let long = radius * 1.5;
        // How far the needle is from the middle of the record.
        let groove = 0.92 - 0.46 * self.part();
        let near = radius * (1.12 + (groove - 1.12) * there);
        let (dx, dy) = (o.x - pivot.x, o.y - pivot.y);
        let far = dx.hypot(dy);
        let cos = ((long * long + far * far - near * near) / (2. * long * far)).clamp(-1., 1.);
        let angle = dy.atan2(dx) - cos.acos();
        let end = |l: f32| Point::new(pivot.x + angle.cos() * l, pivot.y + angle.sin() * l);
        let steel = n.step(if dark { 11 } else { 1 }).with_alpha(there);
        let shade = n.step(if dark { 1 } else { 12 }).with_alpha(0.28 * there);
        let wide = (radius * 0.055).max(1.5);
        let drop = radius * 0.05;
        let low = |p: Point| Point::new(p.x + drop * 0.5, p.y + drop);
        c.draw_line(low(pivot), low(end(long)), wide, shade);
        c.draw_line(end(-radius * 0.22), end(long), wide, steel);
        c.draw_line(end(long * 0.86), end(long), wide * 2.4, steel);
        c.fill_circle(low(pivot), radius * 0.13, shade);
        c.fill_circle(pivot, radius * 0.13, steel);
        c.fill_circle(
            pivot,
            radius * 0.055,
            steel
                .mix(n.step(if dark { 1 } else { 12 }), 0.5)
                .with_alpha(there),
        );
    }

    fn paint_words(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        let size = match self.card.size() {
            GlanceSize::Small if self.places.lines > 1 => a.copy,
            GlanceSize::Small => a.copy_lg,
            _ => a.heading,
        };
        let (place, bold) = (self.card.drawn(TITLE), FontWeight::SemiBold);
        let ink = state.ink(t);
        if !state.has_value() {
            text(c, t, place, "–", (size, bold), ink, 0.);
        } else if self.places.lines > 1 {
            let high = place.height / self.places.lines as f32;
            let lines = title_lines(&self.track.title, size, place.width);
            for (i, line) in lines.iter().enumerate() {
                let row = Rect::new(place.x, place.y + high * i as f32, place.width, high);
                text(c, t, row, line, (size, bold), ink, 0.);
            }
        } else {
            text(c, t, place, &self.track.title, (size, bold), ink, 0.);
        }
        let small = self.card.size() == GlanceSize::Small;
        let size = if small { a.meta } else { a.copy };
        if small && self.places.lines > 1 {
            return;
        }
        let detail = crate::untrusted::display_text(&self.detail()).into_owned();
        self.card
            .paint_detail(c, self.card.drawn(DETAIL), &detail, size, p.muted, t);
    }
    fn paint_wave(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.places.wave;
        let times = self.places.times;
        if times.is_empty() || !self.card.state().has_value() {
            return;
        }
        let label = (t.type_scale.label, FontWeight::Medium);
        let muted = p.muted.with_alpha(seen);
        let end = self.track.length.map(clock);
        let now = clock(self.at());
        let held = if self.hand.is_some() { p.text } else { p.muted };
        text(c, t, times, &now, label, held.with_alpha(seen), 0.);
        text(
            c,
            t,
            times,
            end.as_ref().unwrap_or(&self.words.endless),
            label,
            muted,
            1.,
        );
        if r.is_empty() {
            return;
        }
        let look = self.controls.look(self.id, POSITION, ctx);
        let color = self.color(t);
        let rest = p.surface.mix(
            p.text,
            if t.mode == ThemeMode::Dark {
                0.24
            } else {
                0.18
            },
        );
        let x = r.x + r.width * self.part();
        let high = t.control_heights.md.min(r.height) - s.s1;
        let middle = r.center().y;
        // Bars where the loudness is known, and a plain line where it is not.
        let plain = self.track.peaks.is_empty();
        let bars: Vec<Rect> = if plain {
            vec![Rect::new(r.x, middle - s.s0_5, r.width, s.s1)]
        } else {
            let row = Rect::new(r.x, middle - high * 0.5, r.width, high);
            peak_bars(row, &self.track.peaks).collect()
        };
        for (from, to, color) in [(r.x, x, color), (x, r.right(), rest)] {
            c.push_clip(Rect::new(from, r.y, (to - from).max(0.), r.height));
            for bar in bars.iter().filter(|b| b.right() > from && b.x < to) {
                let round = CornerRadii::all(bar.width.min(bar.height) * 0.5);
                c.fill_rounded_rect(*bar, round, color.with_alpha(seen));
            }
            c.pop_clip();
        }
        // The handle comes to who reaches for it, and stays where there is only a line.
        if look.hover || look.focus || self.hand.is_some() || plain {
            let wide = s.s0_5 * 1.5;
            let tall = if plain { s.s3 } else { high + s.s1 };
            let x = x.clamp(r.x + wide * 0.5, r.right() - wide * 0.5);
            let line = Rect::new(x - wide * 0.5, middle - tall * 0.5, wide, tall);
            let round = CornerRadii::all(wide * 0.5);
            c.fill_rounded_rect(line.inflate(s.s0_5), CornerRadii::all(wide), p.surface);
            c.fill_rounded_rect(line, round, p.text.with_alpha(seen));
        }
        if look.focus {
            let round = CornerRadii::all(t.radii.sm);
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn paint_buttons(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let p = &t.palette;
        let color = self.color(t);
        for (key, sign) in [
            (PREVIOUS, Sign::Previous),
            (NEXT, Sign::Next),
            (
                LIKE,
                if self.liked == Some(true) {
                    Sign::HeartFull
                } else {
                    Sign::Heart
                },
            ),
        ] {
            if !self.controls.has(key) {
                continue;
            }
            let r = self.card.drawn(key);
            let look = self.controls.look(self.id, key, ctx);
            let ink = match (self.controls.enabled(key), sign) {
                (false, _) => p.muted.mix(p.surface, 0.4),
                (_, Sign::HeartFull) => color,
                _ => p.text,
            };
            plain_button(c, r, look, t);
            let side = t.spacing.s5;
            let place = Rect::new(
                r.center().x - side * 0.5,
                r.center().y - side * 0.5,
                side,
                side,
            );
            draw_sign(c, place, sign, t.input_border_width(), ink.with_alpha(seen));
        }
        let r = self.card.drawn(PLAY);
        let look = self.controls.look(self.id, PLAY, ctx);
        let can = self.controls.enabled(PLAY);
        let tone = (can && self.card.state().has_value()).then_some(color);
        let sign = if self.playing {
            Sign::Pause
        } else {
            Sign::Play
        };
        // Small and Medium show around the button how far it is.
        let ringed = self.card.size() != GlanceSize::Large && self.track.length.is_some();
        if ringed && tone.is_some() {
            let wide = t.spacing.s0_5 * 1.25;
            let radius = r.width * 0.5 - wide * 0.5;
            let inside = r.inflate(-(wide + t.spacing.s0_5));
            let pale = p.surface.mix(color, 0.28);
            c.fill_circle(r.center(), r.width * 0.5, p.surface);
            band(c, r.center(), radius, wide, [0., 1.], pale);
            band(c, r.center(), radius, wide, [0., self.part()], color);
            let hot = if look.hover {
                color.mix(ink_on(color, t), 0.12)
            } else {
                color
            };
            c.fill_circle(inside.center(), inside.width * 0.5, hot);
            if look.focus {
                let round = CornerRadii::all(r.width * 0.5);
                c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
            }
            let side = t.spacing.s3 + t.spacing.s0_5;
            let place = Rect::new(
                r.center().x - side * 0.5,
                r.center().y - side * 0.5,
                side,
                side,
            );
            draw_sign(c, place, sign, 1., ink_on(color, t));
        } else {
            sign_disc(c, r, look, tone, can, t, |c, place, ink| {
                let grow = if r.width > t.control_heights.md {
                    t.spacing.s0_5
                } else {
                    0.
                };
                draw_sign(c, place.inflate(grow), sign, 1., ink);
            });
        }
    }
}
/// A button that is only its sign until the pointer comes.
fn plain_button(c: &mut Canvas<'_>, r: Rect, look: Look, t: &Theme) {
    let p = &t.palette;
    let round = CornerRadii::all(r.height * 0.5);
    if look.press || look.hover {
        let fill = if look.press { p.press } else { p.hover };
        c.fill_rounded_rect(r, round, fill);
    }
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
}
/// The title in one line or two. What does not fit is cut at the end of the last.
fn title_lines(title: &str, size: f32, width: f32) -> Vec<String> {
    let title = crate::untrusted::display_text(title);
    let wide = |s: &str| {
        font::measure_text(s, size, FontWeight::SemiBold)
            .width
            .ceil()
    };
    if wide(&title) <= width {
        return vec![title.into_owned()];
    }
    let mut first = String::new();
    let mut words = title.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        let more = if first.is_empty() {
            (*word).to_owned()
        } else {
            format!("{first} {word}")
        };
        if wide(&more) > width {
            break;
        }
        first = more;
        words.next();
    }
    let rest: Vec<_> = words.collect();
    if first.is_empty() || rest.is_empty() {
        return vec![title.into_owned()];
    }
    vec![first, rest.join(" ")]
}
/// Where a picture has to be so that it fills `r` and nothing of it is bent.
fn fill(image: &ImageData, r: Rect) -> Rect {
    let (w, h) = (image.width().max(1) as f32, image.height().max(1) as f32);
    let scale = (r.width / w).max(r.height / h);
    let (w, h) = (w * scale, h * scale);
    Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h)
}

/// The two colors of a drawn cover.
fn art_colors(seed: u32, t: &Theme) -> [Color; 2] {
    const PAIRS: [[usize; 2]; 6] = [[7, 1], [6, 4], [0, 2], [4, 1], [0, 4], [2, 3]];
    let hue = |i: usize| data_color(t, i).to_oklch().h;
    let [a, b] = PAIRS[(seed >> 8) as usize % PAIRS.len()];
    [of_hue(t, hue(a), 0.62, 0.18), of_hue(t, hue(b), 0.7, 0.16)]
}
/// A cover for a track without a picture, always the same for one album.
fn paint_art(
    c: &mut Canvas<'_>,
    r: Rect,
    round: CornerRadii,
    seed: u32,
    tint: impl Fn(Color) -> Color,
    t: &Theme,
) {
    let [a, b] = art_colors(seed, t);
    let u = r.width;
    let own = |i: usize, light: f32, chroma: f32| {
        let hue = data_color(t, i).to_oklch().h;
        Color::from_oklch(crate::color::Oklch::new(light, chroma, hue))
    };
    let (night, cream) = (
        own(0, 0.27, 0.08).mix(own(6, 0.27, 0.08), 0.6),
        own(3, 0.94, 0.045),
    );
    let at = |x: f32, y: f32| Point::new(r.x + u * x, r.y + u * y);
    // Everything is cut by the round corners: first the ground, then shapes inside.
    let clip = |c: &mut Canvas<'_>, draw: &dyn Fn(&mut Canvas<'_>)| {
        c.push_clip(r);
        draw(c);
        c.pop_clip();
    };
    match seed % 3 {
        // A sun over the sea.
        0 => {
            c.fill_rounded_rect(r, round, tint(a));
            clip(c, &|c| {
                for i in 0..5 {
                    let k = i as f32 / 5.;
                    let band = Rect::new(r.x, r.y + u * k * 0.62, u, u * 0.125);
                    if i > 0 {
                        c.fill_rect(band, tint(a.mix(b, k)));
                    }
                }
                c.fill_circle(at(0.5, 0.56), u * 0.27, tint(cream));
                for i in 0..4 {
                    let y = 0.6 + i as f32 * 0.1;
                    let wave = |x: f32| (x * TAU * 1.5 + i as f32 * 1.9).sin() * 0.022;
                    let mut points: Vec<_> = (0..=32)
                        .map(|k| k as f32 / 32.)
                        .map(|x| at(x, y + wave(x)))
                        .collect();
                    points.extend([at(1., 0.97), at(0., 0.97)]);
                    let deep = (i + 1) as f32 / 4.;
                    c.fill_polygon(&points, tint(a.mix(night, 0.3 + deep * 0.7)));
                }
            });
            let foot = Rect::new(r.x, r.y + u * 0.88, u, u * 0.12);
            let low = CornerRadii {
                top_left: 0.,
                top_right: 0.,
                ..round
            };
            c.fill_rounded_rect(foot, low, tint(night));
        }
        // Arcs in four fields.
        1 => {
            c.fill_rounded_rect(r, round, tint(cream));
            let half = u * 0.5;
            for (i, (x, y)) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
                .into_iter()
                .enumerate()
            {
                let field = Rect::new(r.x + x * half, r.y + y * half, half, half);
                let own = |k: usize| if k == i { round.top_left } else { 0. };
                let radii = CornerRadii {
                    top_left: own(0),
                    top_right: own(1),
                    bottom_right: own(2),
                    bottom_left: own(3),
                };
                let ground = [a, night, b, cream][i];
                c.fill_rounded_rect(field, radii, tint(ground));
                // The arcs have their middle in the middle of the cover, or across from it.
                let o = if i % 2 == 0 { at(0.5, 0.5) } else { at(0.5, y) };
                let colors = [
                    [b, cream, night],
                    [a, cream, b],
                    [cream, a, night],
                    [night, b, a],
                ][i];
                c.push_clip(field);
                for (k, color) in colors.into_iter().enumerate() {
                    c.fill_circle(o, half * (0.92 - k as f32 * 0.3), tint(color));
                }
                c.pop_clip();
            }
        }
        // Hills under a moon.
        _ => {
            c.fill_rounded_rect(r, round, tint(night));
            clip(c, &|c| {
                c.fill_circle(at(0.68, 0.3), u * 0.15, tint(b.mix(cream, 0.5)));
                for (i, (peak, high)) in [(0.3, 0.36), (0.78, 0.5), (0.45, 0.62)]
                    .into_iter()
                    .enumerate()
                {
                    let k = i as f32 / 2.;
                    let wide = 0.62 + 0.2 * k;
                    // The slopes end at the edge of the cover.
                    let slope = |x: f32| at(x, high + (x - peak).abs() / wide * (1. - high));
                    let shape = [
                        slope((peak - wide).max(0.)),
                        at(peak, high),
                        slope((peak + wide).min(1.)),
                        at(1., 0.97),
                        at(0., 0.97),
                    ];
                    c.fill_polygon(&shape, tint(b.mix(a, k).mix(night, 0.5 * (1. - k))));
                }
            });
            let foot = Rect::new(r.x, r.y + u * 0.9, u, u * 0.1);
            let low = CornerRadii {
                top_left: 0.,
                top_right: 0.,
                ..round
            };
            c.fill_rounded_rect(foot, low, tint(a));
        }
    }
}

impl Widget for NowPlaying {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            self.out.snap_to(self.aim());
        }
        self.lively = !ctx.theme.motion.reduced;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        self.paint_words(c, t);
        self.paint_wave(c, ctx, seen);
        self.paint_buttons(c, ctx, seen);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || self.runs()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        // Without motion only the seconds go on.
        let calm = if self.lively { FRAME } else { 500. };
        (!self.moves() && self.runs()).then_some(calm)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.runs() {
                let dt = dt_ms.max(0.);
                let before = self.position.as_secs();
                self.position = self.fit(self.position + Duration::from_secs_f32(dt / 1000.));
                response.needs_repaint |= before != self.position.as_secs();
                self.waited += dt;
                if self.lively && self.waited >= FRAME - 1. {
                    let seconds = std::mem::take(&mut self.waited).min(100.) / 1000.;
                    self.spin = (self.spin + seconds / 3.6).fract();
                    response.needs_repaint = true;
                }
            }
        }
        let aim = self.aim();
        response = response.merge(tick(&mut self.out, aim, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl NowPlaying {
    /// Whether something is on its way to its place.
    fn moves(&self) -> bool {
        self.card.is_moving() || self.out.value() != self.aim()
    }
}
