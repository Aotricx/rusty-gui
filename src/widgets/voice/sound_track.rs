//! A recording: what it sounds like, where it plays, and a way to go anywhere in it.
use super::{clock, level, spoken};
use crate::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, Canvas, Constraints, CornerRadii,
    Event, EventResponse, FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font,
    input::CursorIcon,
    media::{PlayerStage, PlayerStatus},
    widgets::{IconName, draw_icon, line_label},
};
use std::{collections::VecDeque, time::Duration};

/// What a person asked a [`SoundTrack`] for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundTrackEvent {
    /// Start, or go on.
    Play,
    /// Stop where it is.
    Pause,
    /// Go to this time.
    Seek(Duration),
}

/// How far an arrow key goes.
const STEP: Duration = Duration::from_secs(5);

/// The waveform of a recording with the part that was played, a play button and the time.
///
/// It plays nothing itself. Give it the loudness of the recording, see
/// [`peaks`](crate::media::peaks), pass what the person asks for to a
/// [`Player`](crate::media::Player) or a [`MediaPlayer`](crate::MediaPlayer), and tell it where
/// the player is with [`Self::follow`].
///
/// Press or drag anywhere on the waveform to go there. With the keyboard, Space plays and pauses,
/// Left and Right move by five seconds, Home and End to the ends.
///
/// ```
/// use rusty_gui::{SoundTrack, SoundTrackEvent, media};
/// use std::time::Duration;
/// let samples = vec![0.25_f32; 48_000];
/// let mut track = SoundTrack::new(media::peaks(&samples, 200), Duration::from_secs(1));
/// track.set_position(Duration::from_millis(400));
/// while let Some(event) = track.take_event() {
///     match event {
///         SoundTrackEvent::Play => { /* player.command(PlayerCommand::Play) */ }
///         SoundTrackEvent::Pause => {}
///         SoundTrackEvent::Seek(_to) => {}
///     }
/// }
/// ```
#[derive(Debug)]
pub struct SoundTrack {
    id: WidgetId,
    bounds: Rect,
    label: String,
    peaks: Vec<f32>,
    length: Duration,
    at: Duration,
    playing: bool,
    button: bool,
    disabled: bool,
    play: Rect,
    wave: Rect,
    time: Rect,
    pub(crate) show_total: bool,
    hover: Option<Point>,
    /// Holding the play button, or drawing along the waveform.
    pressed: bool,
    dragging: bool,
    events: VecDeque<SoundTrackEvent>,
}
impl SoundTrack {
    /// A recording of this length. `peaks` are the loudness of equal parts of it, `0.0..=1.0`;
    /// leave them empty while they are not known yet.
    #[must_use]
    pub fn new(peaks: Vec<f32>, length: Duration) -> Self {
        let mut track = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            label: "Recording".into(),
            peaks: Vec::new(),
            length,
            at: Duration::ZERO,
            playing: false,
            button: true,
            disabled: false,
            play: Rect::ZERO,
            wave: Rect::ZERO,
            time: Rect::ZERO,
            show_total: false,
            hover: None,
            pressed: false,
            dragging: false,
            events: VecDeque::new(),
        };
        track.set_peaks(peaks);
        track
    }
    /// Names the recording for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Shows the waveform and the time alone, for a player that has its own button.
    #[must_use]
    pub fn with_play_button(mut self, button: bool) -> Self {
        self.button = button;
        self
    }
    /// Replaces the loudness of the parts.
    pub fn set_peaks(&mut self, peaks: Vec<f32>) {
        self.peaks = peaks;
        for v in &mut self.peaks {
            *v = level(*v);
        }
    }
    /// Says where it plays.
    pub fn set_position(&mut self, at: Duration) {
        if !self.dragging {
            self.at = at.min(self.length);
        }
    }
    /// Where it plays, or where the person drags it.
    #[must_use]
    pub fn position(&self) -> Duration {
        self.at
    }
    /// Says how long it is.
    pub fn set_length(&mut self, length: Duration) {
        self.length = length;
        self.at = self.at.min(length);
    }
    /// How long it is.
    #[must_use]
    pub fn length(&self) -> Duration {
        self.length
    }
    /// Says whether it plays.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }
    /// Whether it plays.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// Shows the recording without letting anybody play it.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            (self.pressed, self.dragging) = (false, false);
        }
    }
    /// Takes place, length and movement from a player. Whether a person sees a difference.
    pub fn follow(&mut self, status: &PlayerStatus) -> bool {
        let before = (
            self.shown_px(),
            self.at.as_secs(),
            self.playing,
            self.length,
        );
        if let Some(length) = status.length {
            self.length = length;
        }
        self.set_position(status.at);
        self.playing = status.stage == PlayerStage::Playing;
        before
            != (
                self.shown_px(),
                self.at.as_secs(),
                self.playing,
                self.length,
            )
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<SoundTrackEvent> {
        self.events.pop_front()
    }
    fn fraction(&self) -> f32 {
        if self.length.is_zero() {
            0.
        } else {
            (self.at.as_secs_f32() / self.length.as_secs_f32()).clamp(0., 1.)
        }
    }
    /// The played part in half pixels.
    fn shown_px(&self) -> u32 {
        (self.fraction() * self.wave.width * 2.) as u32
    }
    fn toggle(&mut self) {
        // At the end, play means from the beginning.
        if !self.playing && self.at >= self.length && !self.length.is_zero() {
            self.seek(Duration::ZERO);
        }
        self.playing = !self.playing;
        self.events.push_back(if self.playing {
            SoundTrackEvent::Play
        } else {
            SoundTrackEvent::Pause
        });
    }
    pub(crate) fn seek(&mut self, to: Duration) {
        let to = to.min(self.length);
        if to != self.at {
            self.at = to;
            // While dragging only the last place counts.
            if let Some(SoundTrackEvent::Seek(last)) = self.events.back_mut() {
                *last = to;
            } else {
                self.events.push_back(SoundTrackEvent::Seek(to));
            }
        }
    }
    pub(crate) fn timeline(&self) -> (Rect, Option<Point>) {
        (
            self.wave,
            self.hover
                .filter(|h| self.wave.contains_half_open(*h) && !self.dragging),
        )
    }
    fn time_at(&self, x: f32) -> Duration {
        let k = ((x - self.wave.x) / self.wave.width.max(1.)).clamp(0., 1.);
        self.length.mul_f32(k)
    }
    fn is_ready(&self) -> bool {
        !self.disabled && !self.length.is_zero()
    }
    fn draw_wave(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let p = &ctx.theme.palette;
        let mut r = self.wave;
        if self.show_total {
            r = r.inset(crate::Insets::symmetric(0., ctx.theme.spacing.s2));
        }
        // Where the played part ends, also in the middle of a bar.
        let end = r.x + r.width * self.fraction();
        let aim = self
            .hover
            .filter(|h| self.is_ready() && r.contains_half_open(*h) && !self.dragging)
            .map(|h| h.x);
        let (done, rest) = if self.disabled {
            (p.muted, p.border_strong)
        } else {
            (p.accent, p.field_edge)
        };
        for place in peak_bars(r, &self.peaks) {
            let (x, bar) = (place.x, place.width);
            let round = CornerRadii::all(bar * 0.5);
            let between = aim.is_some_and(|aim| x + bar * 0.5 < aim && x + bar > end);
            if x + bar <= end {
                c.fill_rounded_rect(place, round, done);
            } else {
                let ink = if between { p.muted } else { rest };
                c.fill_rounded_rect(place, round, ink);
                if x < end {
                    c.push_clip(Rect::new(x, r.y, end - x, r.height));
                    c.fill_rounded_rect(place, round, done);
                    c.pop_clip();
                }
            }
        }
        if self.is_ready() {
            // A line to hold on to, taller than any bar.
            let w = 2.;
            let x = (end - w * 0.5).clamp(r.x, r.right() - w);
            let line = Rect::new(x, r.y, w, r.height);
            c.fill_rounded_rect(line, CornerRadii::all(w * 0.5), p.text);
        }
    }
}
/// The bars of a waveform that fill `r` from side to side.
pub(crate) fn peak_bars(r: Rect, peaks: &[f32]) -> impl Iterator<Item = Rect> + '_ {
    let (bar, gap) = (3., 2.);
    let count = (((r.width + gap) / (bar + gap)) as usize).max(1);
    let step = (r.width + gap) / count as f32;
    (0..count).map(move |i| {
        // The loudest of the parts that fall on this bar.
        let from = i * peaks.len() / count;
        let to = ((i + 1) * peaks.len() / count).max(from + 1);
        let part = peaks.get(from..to.min(peaks.len())).unwrap_or_default();
        let loud = part.iter().fold(0_f32, |m, v| m.max(*v));
        let h = (r.height * loud).max(bar);
        Rect::new(r.x + i as f32 * step, r.center().y - h * 0.5, bar, h)
    })
}
impl Widget for SoundTrack {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        c.constrain(Size::new(s.s8 * 11., ctx.control_height().max(s.s8 + s.s2)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        self.bounds = r;
        let side = ctx.control_height().max(s.s8).min(r.height);
        let gap = if ctx.compact { s.touch_gap } else { s.s3 };
        let mut x = r.x;
        self.play = Rect::ZERO;
        if self.button {
            self.play = Rect::new(r.x, r.center().y - side * 0.5, side, side);
            x += side + gap;
        }
        // Room for the longest text, so that nothing moves while it plays.
        let words = clock(self.length);
        let width = |text: &str| {
            font::measure_text(text, t.type_scale.meta, FontWeight::Medium)
                .width
                .ceil()
        };
        let digits: String = words
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        let mut w = width(&digits) + s.s0_5;
        if self.show_total {
            let both = width(&format!("{digits} / {digits}")) + s.s1;
            if r.right() - x - both - s.s2 >= t.control_heights.touch {
                w = both;
            }
        }
        let right = r.right() - w;
        self.time = Rect::new(right, r.y, w, r.height);
        self.wave = Rect::new(x, r.y, (right - s.s2 - x).max(0.), r.height);
        let value = format!("{} of {}", spoken(self.at), spoken(self.length));
        let mut nodes = Vec::new();
        if self.button {
            let name = if self.playing { "Pause" } else { "Play" };
            nodes.push(
                LayoutNode::new(self.id.derived(1), name, WidgetRole::Control, self.play)
                    .with_interactive(self.is_ready())
                    .with_contrast(p.accent_text, p.accent, true)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(name)
                            .disabled(!self.is_ready())
                            .with_actions(&[AccessActionKind::Press]),
                    ),
            );
        }
        LayoutNode::new(self.id, "SoundTrack", WidgetRole::Control, r)
            .with_interactive(self.is_ready())
            .with_contrast(p.muted, p.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(&self.label)
                    .with_value(AccessValue::Number {
                        now: self.at.as_secs_f64(),
                        min: 0.,
                        // Without a sound there is still a range, and nothing to do in it.
                        max: if self.length.is_zero() {
                            1.
                        } else {
                            self.length.as_secs_f64()
                        },
                        step: STEP.as_secs_f64(),
                        text: Some(value),
                    })
                    .disabled(!self.is_ready()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        if self.button {
            let over = self.hover.is_some_and(|h| self.play.contains_half_open(h));
            let round = CornerRadii::all(self.play.height * 0.5);
            let (fill, ink) = if self.is_ready() {
                (p.accent, p.accent_text)
            } else {
                (p.surface_sunken, p.muted)
            };
            c.fill_rounded_rect(self.play, round, fill);
            if self.is_ready() && over {
                let veil = ink.with_alpha(if self.pressed { 0.24 } else { 0.12 });
                c.fill_rounded_rect(self.play, round, veil);
            }
            let icon = if self.playing {
                IconName::Pause
            } else {
                IconName::Play
            };
            let d = t.spacing.s4;
            let mid = self.play.center();
            let place = Rect::new(mid.x - d * 0.5, mid.y - d * 0.5, d, d);
            draw_icon(c, place, icon, t.focus_width, ink);
        }
        self.draw_wave(c, ctx);
        // The time under the pointer, then the place, then the length of a new recording.
        let aim = self.hover.filter(|h| self.wave.contains_half_open(*h));
        let time = match aim {
            Some(h) if self.is_ready() && !self.dragging => self.time_at(h.x),
            _ if self.at.is_zero() && !self.playing && !self.dragging => self.length,
            _ => self.at,
        };
        if self.show_total {
            let words = format!("{} / {}", clock(self.at), clock(self.length));
            let size = t.type_scale.meta;
            if font::measure_text(&words, size, FontWeight::Medium).width <= self.time.width {
                line_label(
                    c,
                    self.time,
                    &words,
                    size,
                    FontWeight::Medium,
                    p.muted,
                    true,
                );
            } else {
                for (i, at) in [self.at, self.length].into_iter().enumerate() {
                    let h = self.time.height * 0.5;
                    let area =
                        Rect::new(self.time.x, self.time.y + i as f32 * h, self.time.width, h);
                    line_label(
                        c,
                        area,
                        &clock(at),
                        size,
                        FontWeight::Medium,
                        if i == 0 { p.text } else { p.muted },
                        true,
                    );
                }
            }
        } else {
            let words = clock(time);
            let w = font::measure_text(&words, t.type_scale.meta, FontWeight::Medium).width;
            let mut place = self.time;
            place.x = place.right() - w.ceil().min(place.width);
            place.width = w.ceil() + 1.;
            line_label(
                c,
                place,
                &words,
                t.type_scale.meta,
                FontWeight::Medium,
                p.muted,
                false,
            );
        }
        if ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds,
                CornerRadii::all(t.radii.md),
                t.focus_width,
                t.focus_offset,
                p.focus,
            );
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !self.is_ready() {
            return EventResponse::IGNORED;
        }
        if target == self.id.derived(1) && matches!(action, AccessAction::Press) {
            self.toggle();
            return EventResponse::HANDLED_REPAINT;
        }
        match action {
            AccessAction::SetValueNumber(to) if target == self.id && to.is_finite() => {
                self.seek(Duration::from_secs_f64(to.clamp(0., 1e9)));
                EventResponse::HANDLED_REPAINT
            }
            _ => crate::widget::keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.is_ready() {
            return EventResponse::IGNORED;
        }
        let repaint = |yes: bool| EventResponse {
            needs_repaint: yes,
            ..EventResponse::IGNORED
        };
        match e {
            Event::PointerMove(pos) => {
                let inside = self.bounds.contains_half_open(*pos).then_some(*pos);
                let changed = inside != self.hover;
                self.hover = inside;
                if self.dragging {
                    self.seek(self.time_at(pos.x));
                    return EventResponse::HANDLED_REPAINT;
                }
                let mut r = repaint(changed);
                if inside.is_some_and(|p| {
                    self.wave.contains_half_open(p) || self.play.contains_half_open(p)
                }) {
                    r.cursor = Some(CursorIcon::Pointer);
                }
                r
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = Some(*pos);
                if self.play.contains_half_open(*pos) {
                    self.pressed = true;
                } else if self.wave.contains_half_open(*pos) {
                    self.dragging = true;
                    self.seek(self.time_at(pos.x));
                } else {
                    return EventResponse {
                        release_focus: ctx.is_focused(self.id),
                        ..repaint(ctx.is_focused(self.id))
                    };
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed || self.dragging => {
                if std::mem::take(&mut self.pressed) && self.play.contains_half_open(*pos) {
                    self.toggle();
                }
                if std::mem::take(&mut self.dragging) {
                    let to = self.time_at(pos.x);
                    self.seek(to);
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                (self.pressed, self.dragging, self.hover) = (false, false, None);
                repaint(true)
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                match key {
                    Key::Character(' ') | Key::Enter => self.toggle(),
                    Key::ArrowRight | Key::ArrowUp => self.seek(self.at.saturating_add(STEP)),
                    Key::ArrowLeft | Key::ArrowDown => self.seek(self.at.saturating_sub(STEP)),
                    Key::PageUp => self.seek(self.at.saturating_add(STEP * 6)),
                    Key::PageDown => self.seek(self.at.saturating_sub(STEP * 6)),
                    Key::Home => self.seek(Duration::ZERO),
                    Key::End => self.seek(self.length),
                    _ => return EventResponse::IGNORED,
                }
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
