//! Words that light up as they are said.
use super::spoken;
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
    input::CursorIcon,
    overlay::is_visible,
    text::{TextLayout, bidi},
    untrusted::display_text,
};
use std::{ops::Range, time::Duration};

/// Words kept for one [`LiveCaptions`]. Older ones are dropped.
const MOST_WORDS: usize = 4_000;

/// A word, or a line of one that is wider than the captions, and where it is in the text.
#[derive(Debug, Clone)]
struct Piece {
    word: usize,
    text: Range<usize>,
    place: Rect,
}

/// A word and when it is said. A whole phrase works too, for a source that tells no single words.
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
    /// Where everything is in the text, for the width it was made for.
    pieces: Vec<Piece>,
    made_for: Option<(f32, f32, u64)>,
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
            pieces: Vec::new(),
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
        let key = (width, size, font::generation());
        if self.made_for == Some(key) {
            return;
        }
        self.made_for = Some(key);
        self.line = font::line_height(size) + size * 0.3;
        let gap = font::measure_text(" ", size, FontWeight::SemiBold).width;
        self.pieces.clear();
        let (mut x, mut y) = (0., 0.);
        for (i, word) in self.words.iter().enumerate() {
            let weight = FontWeight::SemiBold;
            let w = font::measure_text(&word.text, size, weight).width;
            if x > 0. && x + w > width {
                x = 0.;
                y += self.line;
            }
            let mut put = |text: Range<usize>, x: f32, y: f32, w: f32| {
                let place = Rect::new(x, y, w, self.line);
                let word = i;
                self.pieces.push(Piece { word, text, place });
            };
            if w <= width {
                put(0..word.text.len(), x, y, w);
                x += w + gap;
                continue;
            }
            // A phrase, or a language without spaces, goes on in the next lines.
            let lines = TextLayout::wrapped(&word.text, size, weight, width.max(1.)).lines;
            let last = lines.len().saturating_sub(1);
            for (k, line) in lines.into_iter().enumerate() {
                let end = line.range.start + word.text[line.range.clone()].trim_end().len();
                let text = line.range.start..end;
                let w = font::measure_text(&word.text[text.clone()], size, weight).width;
                put(text, 0., y, w.min(width));
                if k < last {
                    y += self.line;
                } else {
                    x = w + gap;
                }
            }
        }
        self.turn_lines(width, size);
    }
    /// Puts the words of every line where they are read, in captions with letters from right to
    /// left.
    fn turn_lines(&mut self, width: f32, size: f32) {
        if !self.words.iter().any(|w| bidi::has_rtl(&w.text)) {
            return;
        }
        let side = self.words.iter().find_map(|w| bidi::strong(&w.text));
        let side = side.unwrap_or_default();
        for line in self.pieces.chunk_by_mut(|a, b| a.place.y == b.place.y) {
            let mut text = String::new();
            let mut ranges = Vec::with_capacity(line.len());
            for piece in line.iter() {
                if !text.is_empty() {
                    text.push(' ');
                }
                let from = text.len();
                text.push_str(&self.words[piece.word].text[piece.text.clone()]);
                ranges.push(from..text.len());
            }
            let text = bidi::on_side(&text, side);
            let lead = text.len() - ranges.last().map_or(0, |r| r.end);
            let mut row = TextLayout::single_line(&text, size, FontWeight::SemiBold);
            row.align_to(width);
            for (piece, range) in line.iter_mut().zip(ranges) {
                let parts = row.pieces(0, range.start + lead..range.end + lead);
                if let Some(x) = parts.first().map(|p| p.x) {
                    piece.place.x = x;
                }
            }
        }
    }
    /// Whether what is said goes on to the left in a piece.
    fn runs_left(&self, piece: &Piece) -> bool {
        bidi::direction(&self.words[piece.word].text[piece.text.clone()]).is_rtl()
    }
    /// The pieces of a word.
    fn of(&self, word: usize) -> &[Piece] {
        let from = self.pieces.partition_point(|p| p.word < word);
        let to = self.pieces.partition_point(|p| p.word <= word);
        &self.pieces[from..to]
    }
    /// How much of a word was said, from zero to one.
    fn part(&self, word: usize) -> f32 {
        let word = &self.words[word];
        let long = word.end.saturating_sub(word.start).as_secs_f32();
        (self.at.saturating_sub(word.start).as_secs_f32() / long.max(0.001)).clamp(0., 1.)
    }
    /// How far to move so that the line of `word` is in the middle.
    fn scroll_for(&self, word: Option<usize>) -> f32 {
        let Some(word) = word.filter(|w| *w < self.words.len()) else {
            return 0.;
        };
        let pieces = self.of(word);
        // In a long phrase the line that is being said.
        let mut said = if self.cursor.is_some() {
            0.
        } else {
            self.part(word) * pieces.iter().map(|p| p.place.width).sum::<f32>()
        };
        let now = pieces.iter().find(|p| {
            said -= p.place.width;
            said < 0.
        });
        let Some(place) = now.or(pieces.last()).map(|p| p.place) else {
            return 0.;
        };
        let end = self.pieces.last().map_or(0., |p| p.place.bottom());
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
        (self.pieces.iter())
            .find(|p| self.on_screen(p.place).contains_half_open(pos))
            .map(|p| p.word)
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
        let line = |word: usize| self.of(word).first().map_or(0., |p| p.place.y);
        let said: Vec<&str> = now.map_or_else(Vec::new, |now| {
            let here = line(now);
            let from = (0..now).rev().take_while(|w| line(*w) == here).last();
            let words = &self.words[from.unwrap_or(now)..=now];
            words.iter().map(|w| w.text.as_str()).collect()
        });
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
            .pieces
            .partition_point(|p| p.place.bottom() <= self.scroll + 0.5);
        for piece in &self.pieces[first..] {
            if piece.place.y >= self.scroll + r.height {
                break;
            }
            let i = piece.word;
            let place = self.on_screen(piece.place);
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
                &bidi::alone(&word.text, piece.text.clone(), self.runs_left(piece)),
                Point::new(place.x, place.y + size * 0.05),
                size,
                FontWeight::SemiBold,
                ink,
            );
            c.pop_clip();
            if speaking {
                let part = if self.motion {
                    // The line goes through the lines of a long phrase, one after the other.
                    let (mut all, mut before) = (0., 0.);
                    for other in self.of(i) {
                        if other.text.start < piece.text.start {
                            before += other.place.width;
                        }
                        all += other.place.width;
                    }
                    ((self.part(i) * all - before) / place.width.max(1.)).clamp(0., 1.)
                } else {
                    1.
                };
                let h = t.focus_width * 1.25;
                let y = place.y + font::line_height(size) + size * 0.02;
                let line = Rect::new(place.x, y, place.width, h);
                let round = CornerRadii::all(h * 0.5);
                c.fill_rounded_rect(line, round, p.border_strong);
                let done = place.width * part;
                let left = if self.runs_left(piece) {
                    place.right() - done
                } else {
                    place.x
                };
                let line = Rect::new(left, y, done, h);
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
        let of = self.of(at);
        let from = if way > 0. { of.last() } else { of.first() };
        let Some(from) = from.map(|p| p.place) else {
            return at;
        };
        let line = from.y + way * self.line;
        let near = |p: &Piece| (p.place.center().x - from.center().x).abs();
        (self.pieces.iter())
            .filter(|p| (p.place.y - line).abs() < 1.)
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .map_or(at, |p| p.word)
    }
}
