//! Words that light up as they are said.
use super::spoken;
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
    overlay::is_visible, untrusted::display_text,
};
use std::time::Duration;

/// Words kept for one [`LiveCaptions`]. Older ones are dropped.
const MOST_WORDS: usize = 4_000;

/// A word and when it is said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptionWord {
    /// The word, with the punctuation that belongs to it.
    pub text: String,
    /// When it begins.
    pub start: Duration,
    /// When it ends.
    pub end: Duration,
}
impl CaptionWord {
    /// A word said between two moments, in milliseconds.
    #[must_use]
    pub fn new(text: impl Into<String>, start_ms: u64, end_ms: u64) -> Self {
        Self {
            text: text.into(),
            start: Duration::from_millis(start_ms),
            end: Duration::from_millis(end_ms.max(start_ms)),
        }
    }
}

/// Large captions that follow a voice word by word.
///
/// The word being said is underlined, and the line under it grows as the word goes on. What was
/// said is dark, what comes is lighter, and the text moves so that the present line stays in view.
/// Tell it the time with [`Self::set_time`], for example from a player, and add words as they
/// arrive with [`Self::push`]. Press a word to go there: [`Self::take_seek`] tells you where.
///
/// ```
/// use rusty_gui::{CaptionWord, LiveCaptions};
/// use std::time::Duration;
/// let mut captions = LiveCaptions::new([
///     CaptionWord::new("Low", 0, 240),
///     CaptionWord::new("tide", 240, 520),
///     CaptionWord::new("is at noon.", 520, 1_300),
/// ]);
/// captions.set_time(Duration::from_millis(300));
/// assert_eq!(captions.current(), Some(1));
/// ```
#[derive(Debug)]
pub struct LiveCaptions {
    id: WidgetId,
    bounds: Rect,
    words: Vec<CaptionWord>,
    /// Place of each word in the text, for the width it was made for.
    places: Vec<Rect>,
    made_for: Option<(f32, f32, usize)>,
    line: f32,
    lines: usize,
    at: Duration,
    follow: bool,
    announce: bool,
    /// How far the text has moved up, and where it is going.
    scroll: f32,
    target: f32,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// The word the keyboard is on, while the captions have the focus.
    cursor: Option<usize>,
    seek: Option<Duration>,
    motion: bool,
    visible: bool,
}
impl LiveCaptions {
    /// Captions for these words, in the order they are said.
    #[must_use]
    pub fn new(words: impl IntoIterator<Item = CaptionWord>) -> Self {
        let mut captions = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            words: Vec::new(),
            places: Vec::new(),
            made_for: None,
            line: 0.,
            lines: 3,
            at: Duration::ZERO,
            follow: true,
            announce: false,
            scroll: 0.,
            target: 0.,
            hover: None,
            pressed: None,
            cursor: None,
            seek: None,
            motion: true,
            visible: true,
        };
        captions.extend(words);
        captions
    }
    /// How many lines are seen at once, three unless you say otherwise.
    #[must_use]
    pub fn with_lines(mut self, lines: usize) -> Self {
        self.lines = lines.max(1);
        self
    }
    /// Reads every line out when it was said, for words nobody can hear, such as those of
    /// somebody else in a silent call. Off unless you say otherwise.
    #[must_use]
    pub fn with_announcements(mut self, announce: bool) -> Self {
        self.announce = announce;
        self
    }
    /// Adds a word at the end.
    pub fn push(&mut self, word: CaptionWord) {
        self.extend([word]);
    }
    /// Adds words at the end.
    pub fn extend(&mut self, words: impl IntoIterator<Item = CaptionWord>) {
        self.words.extend(words.into_iter().map(|mut w| {
            w.text = display_text(&w.text).into_owned();
            w
        }));
        if self.words.len() > MOST_WORDS {
            self.words.drain(..self.words.len() - MOST_WORDS);
        }
        self.made_for = None;
    }
    /// Removes every word and goes back to the beginning.
    pub fn clear(&mut self) {
        self.words.clear();
        self.made_for = None;
        self.at = Duration::ZERO;
        (self.scroll, self.target) = (0., 0.);
        (self.hover, self.pressed, self.cursor) = (None, None, None);
    }
    /// The words.
    #[must_use]
    pub fn words(&self) -> &[CaptionWord] {
        &self.words
    }
    /// Says how far the voice is.
    pub fn set_time(&mut self, at: Duration) {
        self.at = at;
    }
    /// How far the voice is.
    #[must_use]
    pub fn time(&self) -> Duration {
        self.at
    }
    /// The word that is said now, or the last one that was.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        let next = self.words.partition_point(|w| w.start <= self.at);
        next.checked_sub(1)
    }
    /// Where the person wants to go, after a word was pressed.
    pub fn take_seek(&mut self) -> Option<Duration> {
        self.seek.take()
    }
    fn place_words(&mut self, width: f32, size: f32) {
        let key = (width, size, self.words.len());
        if self.made_for == Some(key) {
            return;
        }
        self.made_for = Some(key);
        self.line = font::line_height(size) + size * 0.3;
        let gap = font::measure_text(" ", size, FontWeight::SemiBold).width;
        self.places.clear();
        let (mut x, mut y) = (0., 0.);
        for word in &self.words {
            let w = font::measure_text(&word.text, size, FontWeight::SemiBold).width;
            let w = w.min(width);
            if x > 0. && x + w > width {
                x = 0.;
                y += self.line;
            }
            self.places.push(Rect::new(x, y, w, self.line));
            x += w + gap;
        }
    }
    /// How far to move so that the line of `word` is in the middle.
    fn scroll_for(&self, word: Option<usize>) -> f32 {
        let Some(place) = word.and_then(|w| self.places.get(w)) else {
            return 0.;
        };
        let end = self.places.last().map_or(0., |p| p.bottom());
        let most = (end - self.bounds.height).max(0.);
        (place.y - (self.lines / 2) as f32 * self.line).clamp(0., most)
    }
    fn on_screen(&self, place: Rect) -> Rect {
        Rect::new(
            self.bounds.x + place.x,
            self.bounds.y + place.y - self.scroll,
            place.width,
            place.height,
        )
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        if !self.bounds.contains_half_open(pos) {
            return None;
        }
        self.places
            .iter()
            .position(|p| self.on_screen(*p).contains_half_open(pos))
    }
    fn go_to(&mut self, word: usize) {
        if let Some(word) = self.words.get(word) {
            self.at = word.start;
            self.seek = Some(word.start);
            self.follow = true;
        }
    }
    fn is_active(&self) -> bool {
        self.motion && self.visible && self.scroll != self.target
    }
}
impl Widget for LiveCaptions {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let size = ctx.theme.type_scale.heading;
        let line = font::line_height(size) + size * 0.3;
        let width = ctx.theme.spacing.s8 * 14.;
        c.constrain(Size::new(width, line * self.lines as f32))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let fresh = self.bounds.is_empty();
        self.bounds = r;
        self.visible = is_visible(r);
        self.motion = !ctx.theme.motion.reduced;
        let changed = self.made_for.map(|m| (m.0, m.1));
        self.place_words(r.width, ctx.theme.type_scale.heading);
        if self.follow {
            self.target = self.scroll_for(self.cursor.or(self.current()));
            let resized = changed.is_some() && changed != self.made_for.map(|m| (m.0, m.1));
            if fresh || resized || !self.motion {
                self.scroll = self.target;
            }
        }
        let now = self.current();
        // The whole sentence so far, without the words that are not said yet.
        let line = now.and_then(|n| self.places.get(n)).map_or(0., |p| p.y);
        let said: Vec<&str> = (self.words.iter().zip(&self.places))
            .take(now.map_or(0, |n| n + 1))
            .filter(|(_, p)| p.y == line)
            .map(|(w, _)| w.text.as_str())
            .collect();
        let p = &ctx.theme.palette;
        let word = self.cursor.and_then(|c| self.words.get(c));
        let text = match word {
            Some(word) => format!("{}, {}", word.text, spoken(word.start)),
            None => said.join(" "),
        };
        // From word to word like on a slider, unless there is only one place to be.
        let mut semantics = if self.words.len() > 1 {
            Semantics::new(AccessRole::Slider)
                .with_role_description("captions")
                .with_value(AccessValue::Number {
                    now: self.cursor.or(now).unwrap_or(0) as f64,
                    min: 0.,
                    max: (self.words.len() - 1) as f64,
                    step: 1.,
                    text: Some(text),
                })
        } else {
            Semantics::new(AccessRole::Status).with_text_value(text)
        }
        .named("Captions");
        if self.announce {
            semantics = semantics.live(LivePoliteness::Polite);
        }
        LayoutNode::new(self.id, "LiveCaptions", WidgetRole::Control, r)
            .with_interactive(!self.words.is_empty())
            .with_contrast(p.muted, p.surface, true)
            .with_semantics(semantics)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let size = t.type_scale.heading;
        let now = self.current();
        let focus = ctx.is_focus_visible(self.id);
        c.push_clip(r);
        // Lines above and below what is seen cost nothing.
        let first = self
            .places
            .partition_point(|p| p.bottom() <= self.scroll + 0.5);
        for (i, place) in self.places.iter().enumerate().skip(first) {
            if place.y >= self.scroll + r.height {
                break;
            }
            let place = self.on_screen(*place);
            let word = &self.words[i];
            let said = now.is_some_and(|n| i < n) || self.at >= word.end;
            let speaking = now == Some(i) && !said;
            let ink: Color = if said || speaking { p.text } else { p.muted };
            let round = CornerRadii::all(t.radii.xs);
            if self.hover == Some(i) {
                let fill = if self.pressed == Some(i) {
                    p.press
                } else {
                    p.hover
                };
                c.fill_rounded_rect(place, round, fill);
            }
            c.push_clip(place);
            c.draw_text(
                &word.text,
                Point::new(place.x, place.y + size * 0.05),
                size,
                FontWeight::SemiBold,
                ink,
            );
            c.pop_clip();
            if speaking {
                let long = word.end.saturating_sub(word.start).as_secs_f32();
                let part = self.at.saturating_sub(word.start).as_secs_f32() / long.max(0.001);
                let part = if self.motion { part.clamp(0., 1.) } else { 1. };
                let h = t.focus_width * 1.25;
                let y = place.y + font::line_height(size) + size * 0.02;
                let line = Rect::new(place.x, y, place.width, h);
                let round = CornerRadii::all(h * 0.5);
                c.fill_rounded_rect(line, round, p.border_strong);
                let line = Rect::new(place.x, y, place.width * part, h);
                c.fill_rounded_rect(line, round, p.accent);
            }
            if focus && self.cursor == Some(i) {
                c.stroke_rounded_rect(place, round, t.focus_width, p.focus);
            }
        }
        c.pop_clip();
        if focus && self.cursor.is_none() {
            let round = CornerRadii::all(t.radii.sm);
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.motion = !ctx.theme.motion.reduced;
        let mut r = match e {
            Event::Tick { dt_ms } if self.is_active() && dt_ms.is_finite() => {
                let slow = ctx.theme.motion.slow_ms.max(1.);
                self.scroll += (self.target - self.scroll) * (1. - (-dt_ms / (slow * 0.45)).exp());
                if (self.target - self.scroll).abs() < 0.4 {
                    self.scroll = self.target;
                }
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(*pos);
                EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.map(|_| CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(*pos);
                self.hover = self.pressed;
                self.cursor = None;
                if self.pressed.is_none() {
                    let focused = ctx.is_focused(self.id);
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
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
            } if self.pressed.is_some() => {
                if self.pressed.take() == self.hit(*pos) {
                    if let Some(word) = self.hover {
                        self.go_to(word);
                    }
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                (self.hover, self.pressed, self.cursor) = (None, None, None);
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && !self.words.is_empty() => {
                let last = self.words.len() - 1;
                let at = self.cursor.or(self.current()).unwrap_or(0);
                let to = match key {
                    Key::ArrowRight => (at + 1).min(last),
                    Key::ArrowLeft => at.saturating_sub(1),
                    Key::ArrowDown => self.beside(at, 1.),
                    Key::ArrowUp => self.beside(at, -1.),
                    Key::Home => 0,
                    Key::End => last,
                    Key::Enter | Key::Character(' ') => {
                        self.go_to(at);
                        self.cursor = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Escape if self.cursor.is_some() => {
                        self.cursor = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.cursor = Some(to);
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        };
        r.request_tick |= self.is_active();
        r
    }
}
impl LiveCaptions {
    /// The word nearest above or below.
    fn beside(&self, at: usize, way: f32) -> usize {
        let Some(from) = self.places.get(at) else {
            return at;
        };
        let line = from.y + way * self.line;
        let near = |p: &Rect| (p.center().x - from.center().x).abs();
        (self.places.iter().enumerate())
            .filter(|(_, p)| (p.y - line).abs() < 1.)
            .min_by(|a, b| near(a.1).total_cmp(&near(b.1)))
            .map_or(at, |(i, _)| i)
    }
}
