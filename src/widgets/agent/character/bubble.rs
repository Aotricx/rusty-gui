//! A character that speaks: a bubble of streaming words and quick answers.
use super::{
    MAX_LINE, agent_name,
    companion::{Companion, CompanionSize},
    held,
    ink::{Digest, Pen, picture, pt},
    one_line,
    pose::{CompanionState, FRAME_MS},
};
use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Key, LayoutNode, LivePoliteness, Point, Rect, Router, Semantics, Size, UiContext,
    Widget, WidgetId, WidgetRole,
    animation::{Animated, Easing, Pace},
    font,
    graphics::{GeometryCache, PathBuilder},
    input::RouteItem,
    text::{TextLayout, WrapMode, next_grapheme, with_shared_line_cache},
    untrusted::display_text,
    widget::keyboard_action,
    widgets::agent::{
        chat_kit::{Targets, part_action, state_fill, text_in, text_w},
        kit::flow,
    },
};
use std::sync::Arc;

/// Most text one bubble keeps. What came before is dropped with a visible ellipsis.
const MAX_SPEECH: usize = 16 << 10;
/// Lines shown before the bubble scrolls.
const MAX_LINES: usize = 8;
/// Slowest pace at which words appear, in bytes a second.
const PACE: f32 = 48.;
/// Text that has already arrived is on screen after this long, however much it is.
const CATCH_UP_S: f32 = 0.7;

/// The words in the bubble.
#[derive(Debug)]
struct Speech {
    id: WidgetId,
    text: String,
    /// Bytes revealed so far.
    shown: usize,
    /// Fraction of a byte carried to the next frame.
    carry: f32,
    streaming: bool,
    /// Scrolled up by the reader, from the end.
    back: f32,
    limit: f32,
    bounds: Rect,
}
impl Speech {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            text: String::new(),
            shown: 0,
            carry: 0.,
            streaming: false,
            back: 0.,
            limit: 0.,
            bounds: Rect::ZERO,
        }
    }
    fn push(&mut self, chunk: &str) {
        // Outside text cannot reorder or hide what is read.
        self.text.push_str(&display_text(chunk));
        if self.text.len() > MAX_SPEECH {
            let cut = self.text.len() - MAX_SPEECH + '…'.len_utf8();
            let cut = next_grapheme(&self.text, cut.saturating_sub(1));
            self.shown = self.shown.saturating_sub(cut) + '…'.len_utf8();
            self.text.replace_range(..cut, "…");
        }
    }
    fn clear(&mut self) {
        self.text.clear();
        self.shown = 0;
        self.carry = 0.;
        self.back = 0.;
    }
    fn revealing(&self) -> bool {
        self.shown < self.text.len()
    }
    fn reveal_all(&mut self) {
        self.shown = self.text.len();
        self.carry = 0.;
    }
    /// Reveals what `dt_ms` allows. Returns whether more words show.
    fn advance(&mut self, dt_ms: f32) -> bool {
        if !self.revealing() || dt_ms <= 0. {
            return false;
        }
        let left = (self.text.len() - self.shown) as f32;
        self.carry += (dt_ms / 1000.) * PACE.max(left / CATCH_UP_S);
        let before = self.shown;
        let goal = self
            .shown
            .saturating_add(self.carry as usize)
            .min(self.text.len());
        while self.shown < goal {
            self.shown = next_grapheme(&self.text, self.shown).max(self.shown + 1);
        }
        self.shown = self.shown.min(self.text.len());
        self.carry = (self.carry - (self.shown - before) as f32).max(0.);
        before != self.shown
    }
    fn size(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.type_scale.copy_lg
        } else {
            ctx.theme.type_scale.copy
        }
    }
    fn lines(&self, width: f32, ctx: &UiContext<'_>) -> Arc<TextLayout> {
        with_shared_line_cache(|cache| {
            cache.layout(
                &self.text,
                Self::size(ctx),
                FontWeight::Regular,
                WrapMode::Word,
                Some(width.max(1.)),
                1.,
            )
        })
    }
    /// Lines with revealed words.
    fn started(&self, layout: &TextLayout) -> usize {
        layout
            .lines
            .iter()
            .take_while(|l| l.range.start < self.shown.max(1))
            .count()
            .max(1)
    }
    /// Room the revealed words need inside `width`.
    fn fit(&self, width: f32, ctx: &UiContext<'_>) -> Size {
        let layout = self.lines(width, ctx);
        let row = font::line_height(Self::size(ctx));
        let rows = self.started(&layout).min(MAX_LINES) as f32;
        let wide = layout
            .lines
            .iter()
            .map(|l| l.bounds.width)
            .fold(0., f32::max);
        Size::new(wide.ceil().min(width), rows * row)
    }
    fn scroll(&mut self, by: f32) -> bool {
        let before = self.back;
        self.back = (self.back - by).clamp(0., self.limit);
        before != self.back
    }
}
impl Widget for Speech {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(self.fit(c.max_width, ctx))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let layout = self.lines(r.width, ctx);
        let row = font::line_height(Self::size(ctx));
        let limit = (self.started(&layout) as f32 * row - r.height).max(0.);
        // Somebody who reads back keeps the line in view while more words arrive below.
        if self.back > 0. && limit > self.limit {
            self.back += limit - self.limit;
        }
        self.limit = limit;
        self.back = self.back.min(self.limit);
        let p = &ctx.theme.palette;
        let quiet = self.streaming || self.revealing();
        let role = if self.limit > 0. {
            AccessRole::ScrollArea
        } else {
            AccessRole::Status
        };
        LayoutNode::new(self.id, "Words", WidgetRole::Text, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(
                Semantics::new(role)
                    .named("Says")
                    // Announced once, when it is complete.
                    .with_text_value(if quiet { "" } else { self.text.as_str() })
                    .live(LivePoliteness::Polite),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let size = Self::size(ctx);
        let row = font::line_height(size);
        let layout = self.lines(self.bounds.width, ctx);
        let top = self.bounds.y - (self.limit - self.back);
        c.push_clip(self.bounds.inflate(1.));
        for (n, line) in layout.lines.iter().enumerate().take(self.started(&layout)) {
            let y = top + n as f32 * row;
            if y + row < self.bounds.y || y > self.bounds.bottom() {
                continue;
            }
            let end = line.range.end.min(self.shown);
            for piece in layout.pieces(n, line.range.start..end) {
                c.draw_text(
                    &piece.text,
                    Point::new(self.bounds.x + piece.x, y),
                    size,
                    FontWeight::Regular,
                    t.palette.text,
                );
            }
        }
        c.pop_clip();
        if self.limit > 0. {
            // A quiet thumb says that there is more.
            let h = self.bounds.height;
            let long = (h * h / (h + self.limit)).max(t.spacing.s5);
            let y = self.bounds.y + (h - long) * (1. - self.back / self.limit);
            let w = t.spacing.s1;
            c.fill_rounded_rect(
                Rect::new(self.bounds.right() + t.spacing.s1, y, w, long),
                CornerRadii::all(w * 0.5),
                t.palette.border_strong,
            );
        }
        if ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds.inflate(t.spacing.s1),
                CornerRadii::all(t.radii.sm),
                t.focus_width,
                0.,
                t.palette.focus,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let row = font::line_height(Self::size(ctx));
        let page = (self.bounds.height - row).max(row);
        let moved = match *e {
            Event::Scroll { pos, delta_y, .. } if self.bounds.contains_half_open(pos) => {
                self.scroll(delta_y)
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && self.limit > 0. => {
                let by = match key {
                    Key::ArrowUp => -row,
                    Key::ArrowDown => row,
                    Key::PageUp => -page,
                    Key::PageDown => page,
                    Key::Home => -self.limit,
                    Key::End => self.limit,
                    _ => return EventResponse::IGNORED,
                };
                self.scroll(by);
                true
            }
            _ => false,
        };
        if moved {
            EventResponse::HANDLED_REPAINT
        } else {
            EventResponse::IGNORED
        }
    }
}

/// Quick answers as wrapping pills with one tab stop.
#[derive(Debug)]
pub(super) struct Answers {
    id: WidgetId,
    pub items: Vec<String>,
    pub targets: Targets,
    pub picked: Option<usize>,
}
impl Answers {
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            items: Vec::new(),
            targets: Targets::default(),
            picked: None,
        }
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1_5
        }
    }
    fn plan(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, Size) {
        let t = ctx.theme;
        let h = ctx.control_height();
        flow(
            origin,
            width,
            h,
            Self::gap(ctx),
            self.items.iter().map(|a| {
                (text_w(&one_line(a), t.type_scale.label, FontWeight::Medium) + 2. * t.spacing.s3)
                    .ceil()
                    .max(h)
            }),
        )
    }
    /// The pill under the pointer or holding the keyboard.
    pub fn pointed(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let at = self
            .targets
            .hover
            .or(self.targets.active.filter(|_| ctx.focus_visible))?;
        self.targets.rects.get(at).copied()
    }
}
impl Widget for Answers {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        if self.items.is_empty() {
            return Size::ZERO;
        }
        c.constrain(self.plan(Point::ZERO, c.max_width, ctx).1)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (rects, _) = self.plan(Point::new(r.x, r.y), r.width, ctx);
        let n = rects.len();
        self.targets.set(rects, vec![true; n]);
        let p = &ctx.theme.palette;
        let children = self
            .items
            .iter()
            .enumerate()
            .map(|(i, text)| {
                LayoutNode::new(
                    self.targets.ids[i],
                    one_line(text).into_owned(),
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_semantics(
                    Semantics::new(AccessRole::Button).named(one_line(text).into_owned()),
                )
                .with_contrast(p.text, p.surface_control, false)
            })
            .collect();
        LayoutNode::new(self.id, "Answers", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named("Quick answers"))
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        for (i, text) in self.items.iter().enumerate() {
            let Some(&r) = self.targets.rects.get(i) else {
                continue;
            };
            let hover = self.targets.hover == Some(i);
            let down = self.targets.pressed == Some(i);
            let radii = CornerRadii::all(t.radii.pill.min(r.height * 0.5));
            c.fill_rounded_rect(r, radii, p.surface_control);
            let fill = state_fill(ctx, hover, down, false);
            if fill.a > 0 {
                c.fill_rounded_rect(r, radii, fill);
            }
            c.stroke_rounded_rect(r, radii, t.border_width(), p.control_border(hover));
            let inner = Rect::new(
                r.x + t.spacing.s2,
                r.y,
                (r.width - 2. * t.spacing.s2).max(0.),
                r.height,
            );
            text_in(
                c,
                inner,
                &one_line(text),
                t.type_scale.label,
                FontWeight::Medium,
                p.text,
                true,
            );
            self.targets.ring(c, i, radii, self.id, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if matches!(e, Event::KeyDown { key: Key::Tab, .. }) {
            return EventResponse::IGNORED;
        }
        let (r, picked) = self.targets.handle(e, self.id, ctx, true);
        if picked.is_some() {
            self.picked = picked;
        }
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            self.targets.active = Some(i);
            let at = self.targets.rects[i].center();
            return part_action(self, at, action, ctx);
        }
        keyboard_action(self, target, action, ctx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Companion,
    Speech,
    Answers,
}

/// A [`Companion`] with a speech bubble: words arrive at a readable pace, the character talks
/// along, and quick answers appear when the words are out.
///
/// Feed a reply with [`Self::push`] and [`Self::finish`], or a whole sentence with
/// [`Self::say`]. The bubble points at the character, beside it where there is room and above it
/// where there is not. While it speaks the character is
/// [`CompanionState::Speaking`]; afterwards it waits for an answer if there is one to give, or
/// returns to the state set with [`Self::set_state`]. Its eyes go to the answer you are about to
/// choose.
///
/// The words are plain text: links and markup in them do nothing. Past eight lines the bubble
/// scrolls, with the wheel or, when focused, the arrow and page keys. For formatted replies use
/// [`StreamingText`](crate::StreamingText).
///
/// ```
/// use rusty_gui::{Companion, CompanionBubble};
/// let mut bubble = CompanionBubble::new(Companion::new("Juniper"))
///     .with_answers(["Yes, ship it", "Show me first"]);
/// bubble.say("All checks pass. Shall I publish the release?");
/// // After an event:
/// if let Some(answer) = bubble.take_answer() {
///     println!("{answer}");
/// }
/// ```
#[derive(Debug)]
pub struct CompanionBubble {
    id: WidgetId,
    companion: Companion,
    speech: Speech,
    answers: Answers,
    mood: CompanionState,
    router: Router<Part>,
    entrance: Animated<f32>,
    rects: Rects,
    answer: Option<String>,
    motion: bool,
    /// Nothing was on screen yet.
    fresh: bool,
    tail: GeometryCache,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Rects {
    companion: Rect,
    bubble: Rect,
    words: Rect,
    answers: Rect,
    /// Tip of the tail, and whether it points left rather than down.
    tip: Point,
    beside: bool,
    size: Size,
}

impl CompanionBubble {
    /// A silent character. Its size and look come from `companion`.
    #[must_use]
    pub fn new(companion: Companion) -> Self {
        Self {
            id: WidgetId::next(),
            mood: companion.state(),
            companion,
            speech: Speech::new(),
            answers: Answers::new(),
            router: Router::new(),
            entrance: Animated::new(0., Pace::Normal, Easing::EaseOutCubic),
            rects: Rects::default(),
            answer: None,
            motion: true,
            fresh: true,
            tail: GeometryCache::new(),
        }
    }
    /// Starts with words already said, all of them on screen.
    #[must_use]
    pub fn with_text(mut self, text: &str) -> Self {
        self.say(text);
        self.speech.reveal_all();
        self.entrance = Animated::new(1., Pace::Normal, Easing::EaseOutCubic);
        self
    }
    /// Offers quick answers, shown once the words are out.
    #[must_use]
    pub fn with_answers(mut self, answers: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.set_answers(answers);
        self
    }
    /// Replaces the quick answers. Empty ones are left out, and the same answers again change
    /// nothing.
    pub fn set_answers(&mut self, answers: impl IntoIterator<Item = impl Into<String>>) {
        let items: Vec<String> = answers
            .into_iter()
            .map(|a| held(a, MAX_LINE))
            .filter(|a| !a.trim().is_empty())
            .collect();
        if items != self.answers.items {
            self.answers.items = items;
            // Other answers are other buttons, also to assistive technology.
            self.answers.targets = Targets::default();
        }
    }
    /// Says a whole text, replacing what was said before.
    pub fn say(&mut self, text: &str) {
        self.speech.clear();
        self.speech.push(text);
        self.speech.streaming = false;
    }
    /// Starts an empty reply: the character thinks until the first words arrive.
    pub fn begin(&mut self) {
        self.speech.clear();
        self.speech.streaming = true;
    }
    /// Appends words that just arrived.
    pub fn push(&mut self, chunk: &str) {
        self.speech.push(chunk);
        self.speech.streaming = true;
    }
    /// Marks the reply complete.
    pub fn finish(&mut self) {
        self.speech.streaming = false;
    }
    /// Whether words are still arriving or appearing.
    #[must_use]
    pub fn is_speaking(&self) -> bool {
        self.speech.streaming || self.speech.revealing()
    }
    /// Everything said so far, whether on screen yet or not, with invisible characters made
    /// visible.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.speech.text
    }
    /// What the character does when it is not speaking.
    pub fn set_state(&mut self, state: CompanionState) {
        self.mood = state;
    }
    /// The character.
    #[must_use]
    pub fn companion(&self) -> &Companion {
        &self.companion
    }
    /// The character, to change its status or read [`Companion::take_petted`].
    pub fn companion_mut(&mut self) -> &mut Companion {
        &mut self.companion
    }
    /// The quick answer just chosen. The others are withdrawn with it.
    pub fn take_answer(&mut self) -> Option<String> {
        self.answer.take()
    }

    /// Takes the answer just chosen. The buttons go, so the keyboard moves to what stays.
    fn settle_answer(&mut self, r: &mut EventResponse, ctx: &UiContext<'_>) {
        let Some(i) = self.answers.picked.take() else {
            return;
        };
        self.answer = self.answers.items.get(i).cloned();
        self.set_answers(Vec::<String>::new());
        let next = if self.companion.is_interactive() {
            Some(Part::Companion)
        } else {
            (self.speech.limit > 0.).then_some(Part::Speech)
        };
        if next.is_none() && ctx.is_focused(self.id) {
            r.release_focus = true;
            r.request_focus = false;
        }
        self.router.set_focused(next);
        r.needs_repaint = true;
    }
    fn answers_shown(&self) -> bool {
        !self.answers.items.is_empty() && !self.is_speaking()
    }
    /// Chooses the state the conversation asks for.
    fn act(&mut self) {
        let state = if self.speech.revealing() {
            CompanionState::Speaking
        } else if self.speech.streaming {
            if self.speech.text.is_empty() {
                CompanionState::Thinking
            } else {
                CompanionState::Speaking
            }
        } else if self.mood == CompanionState::Idle && self.answers_shown() {
            CompanionState::Waiting
        } else {
            self.mood
        };
        if std::mem::take(&mut self.fresh) {
            self.companion.begin(state);
        } else {
            self.companion.set_state(state);
        }
    }
    fn plan(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> Rects {
        let t = ctx.theme;
        let s = t.spacing;
        let width = if width.is_finite() { width } else { s.s8 * 16. };
        let actor = self
            .companion
            .measure(Constraints::loose(Size::new(width, f32::INFINITY)), ctx);
        let (pad_x, pad_y) = (s.s3, s.s2);
        let tail = s.s3;
        let spoken = !self.speech.text.is_empty();
        let most = s.s8 * 14.;
        let wide = |room: f32| {
            let words = self.speech.fit((room - 2. * pad_x).max(1.), ctx).width + 2. * pad_x;
            let answers = if self.answers_shown() {
                self.answers
                    .measure(Constraints::loose(Size::new(room, f32::INFINITY)), ctx)
                    .width
            } else {
                0.
            };
            words.max(answers)
        };
        // Something short stands beside the character even where a paragraph would not.
        let natural = wide(most);
        let side = width - actor.width - tail;
        let fits = natural < most * 0.95 && natural <= side;
        let beside = fits || side >= s.s8 * 6.;
        let room = if beside { side } else { width }.min(most);
        // The scroll thumb stands in the padding.
        let words = self.speech.fit((room - 2. * pad_x).max(1.), ctx);
        let bubble = if spoken {
            Size::new(
                (words.width + 2. * pad_x).max(s.s8 + s.s4),
                words.height + 2. * pad_y,
            )
        } else {
            Size::ZERO
        };
        let answers = if self.answers_shown() {
            self.answers
                .measure(Constraints::loose(Size::new(room, f32::INFINITY)), ctx)
        } else {
            Size::ZERO
        };
        let below = if answers.height > 0. { s.s2 } else { 0. };
        let mut out = Rects {
            beside,
            ..Rects::default()
        };
        // The mouth is a little below the middle of the figure.
        let figure = actor.height.min(self.companion_side(ctx));
        if beside {
            let mouth = figure * 0.66;
            let right = bubble.height + below + answers.height;
            // Center the bubble on the mouth, but let a tall one grow upwards.
            let lead = (mouth - bubble.height * 0.5).max(0.);
            let height = (lead + right).max(actor.height);
            let base = if lead + right > actor.height && lead == 0. {
                // The character stands beside the end of what it says.
                (bubble.height - actor.height).max(0.)
            } else {
                0.
            };
            out.companion = Rect::new(origin.x, origin.y + base, actor.width, actor.height);
            let x = origin.x + actor.width + tail;
            out.bubble = Rect::new(x, origin.y + lead, bubble.width, bubble.height);
            out.tip = Point::new(
                x - tail * 0.8,
                (out.companion.y + mouth).clamp(
                    out.bubble.y + s.s3,
                    (out.bubble.bottom() - s.s3).max(out.bubble.y + s.s3),
                ),
            );
            out.answers = Rect::new(
                x,
                out.bubble.bottom() + below,
                room.min(answers.width),
                answers.height,
            );
            // Text that wraps asks for the width it was wrapped to, or it would wrap again.
            let right = if fits { natural } else { room };
            out.size = Size::new(
                (actor.width + tail + right).ceil(),
                height.max(base + actor.height),
            );
        } else {
            let gap = if spoken { tail } else { 0. };
            out.bubble = Rect::new(origin.x, origin.y, bubble.width, bubble.height);
            out.companion = Rect::new(
                origin.x,
                out.bubble.bottom() + gap,
                actor.width,
                actor.height,
            );
            out.tip = Point::new(out.companion.center().x, out.bubble.bottom() + tail * 0.8);
            out.answers = Rect::new(
                origin.x,
                out.companion.bottom() + below,
                answers.width,
                answers.height,
            );
            out.size = Size::new(
                if natural <= width { natural } else { width }
                    .max(actor.width)
                    .ceil(),
                out.answers.bottom() - origin.y,
            );
        }
        out.words = Rect::new(
            out.bubble.x + pad_x,
            out.bubble.y + pad_y,
            (out.bubble.width - 2. * pad_x).max(0.),
            words.height.min(out.bubble.height),
        );
        out
    }
    fn companion_side(&self, ctx: &UiContext<'_>) -> f32 {
        let r = self.companion.figure_bounds();
        if r.is_empty() {
            CompanionSize::Md.side(ctx.theme)
        } else {
            r.height
        }
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focus = self.router.focused().map(|part| match part {
            Part::Companion => self.companion.id(),
            Part::Speech => self.speech.id,
            Part::Answers => self.answers.id,
        });
        self.router.paint_ctx(self.id, focus, ctx)
    }
    fn is_moving(&self) -> bool {
        self.motion && (self.speech.revealing() || self.entrance.active())
    }
    fn paint_bubble(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.rects.bubble;
        let radii = CornerRadii::all(t.radii.xl);
        c.fill_rounded_rect(r, radii, p.surface);
        c.stroke_rounded_rect(r, radii, t.border_width(), p.border);
        // The tail is drawn over the edge it grows from.
        let side = t.spacing.s5;
        let (beside, line) = (self.rects.beside, t.border_width());
        let area = if beside {
            Rect::new(
                r.x - side + 2. * line,
                self.rects.tip.y - side * 0.5,
                side,
                side,
            )
        } else {
            Rect::new(
                self.rects.tip.x - side * 0.5,
                r.bottom() - 2. * line,
                side,
                side,
            )
        };
        let mut digest = Digest::new(u64::from(beside));
        digest.color(p.surface);
        digest.color(p.border);
        picture(c, &self.tail, area, digest, ctx, |frame| {
            let mut pen = Pen {
                frame,
                weight: line,
            };
            // Root at the edge of the bubble, tip pointing away with a slight curl.
            let at = |along: f32, across: f32| {
                if beside {
                    pt(side - along, side * 0.5 + across)
                } else {
                    pt(side * 0.5 - across, along)
                }
            };
            let (tip, half) = (side * 0.62, side * 0.32);
            let mut open = PathBuilder::new();
            open.move_to(at(line * 1.5, -half))
                .cubic_to(
                    at(line * 1.5 + tip * 0.3, -half * 0.35),
                    at(tip * 0.75, 0.),
                    at(tip, half * 0.75),
                )
                .cubic_to(
                    at(tip * 0.7, half * 1.05),
                    at(line * 1.5 + tip * 0.3, half * 1.1),
                    at(line * 1.5, half),
                );
            let edge = open.build();
            pen.fill(&edge, p.surface);
            // Hides the stretch of outline behind the root.
            let mut root = PathBuilder::new();
            root.move_to(at(0., -half))
                .line_to(at(line * 1.7, -half))
                .line_to(at(line * 1.7, half))
                .line_to(at(0., half))
                .close();
            pen.fill(&root.build(), p.surface);
            pen.stroke(&edge, line, p.border);
        });
    }
}
impl Widget for CompanionBubble {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_moving() || self.companion.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.is_moving() {
            self.motion
                .then_some(FRAME_MS)
                .filter(|_| !self.entrance.active())
        } else {
            self.companion.tick_interval_ms()
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(self.plan(Point::ZERO, c.max_width, ctx).size)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let motion = &ctx.theme.motion;
        self.motion = !motion.reduced;
        if !self.motion {
            self.speech.reveal_all();
        }
        self.act();
        self.entrance
            .set_target(f32::from(u8::from(!self.speech.text.is_empty())), motion);
        self.rects = self.plan(Point::new(r.x, r.y), r.width, ctx);
        let answers = self.answers_shown();
        let scrolls = self.speech.limit > 0.;
        self.router.retain(|part| match part {
            Part::Companion => true,
            Part::Speech => scrolls,
            Part::Answers => answers,
        });
        let fc = self.child(ctx);
        // Glance at the answer somebody is about to give.
        let target = if answers {
            self.answers.pointed(&fc).map(|r| r.center())
        } else {
            None
        };
        self.companion.look_at(target);
        let mut nodes = vec![self.companion.layout(self.rects.companion, &fc)];
        if !self.speech.text.is_empty() {
            nodes.push(self.speech.layout(self.rects.words, &fc));
        }
        if answers {
            nodes.push(self.answers.layout(self.rects.answers, &fc));
        }
        LayoutNode::new(self.id, "Companion bubble", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(agent_name(self.companion.name()).into_owned()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let fc = self.child(ctx);
        self.companion.paint(c, &fc);
        if !self.speech.text.is_empty() {
            let shown = self.entrance.value();
            let draw = |c: &mut Canvas<'_>| {
                self.paint_bubble(c, ctx);
                self.speech.paint(c, &fc);
            };
            if shown < 1. {
                let around = self.rects.bubble.inflate(ctx.theme.spacing.s5);
                c.draw_with_opacity(around, shown, draw);
            } else {
                draw(c);
            }
        }
        if self.answers_shown() {
            self.answers.paint(c, &fc);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let answers = self.answers_shown();
        let pettable = self.companion.is_interactive();
        let mut items = vec![
            RouteItem::leaf(Part::Companion, self.rects.companion, &mut self.companion)
                .with_focusable(pettable),
        ];
        if !self.speech.text.is_empty() {
            let scrolls = self.speech.limit > 0.;
            items.push(
                RouteItem::leaf(Part::Speech, self.rects.words, &mut self.speech)
                    .with_focusable(scrolls),
            );
        }
        if answers {
            items.push(RouteItem::leaf(
                Part::Answers,
                self.rects.answers,
                &mut self.answers,
            ));
        }
        let mut r = self.router.route(self.id, &mut items, e, ctx);
        if let Event::Tick { dt_ms } = *e {
            let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
            r.needs_repaint |= self.speech.advance(dt) | self.entrance.active();
            self.entrance.advance(dt, &ctx.theme.motion);
        }
        self.settle_answer(&mut r, ctx);
        let before = self.companion.state();
        self.act();
        r.needs_repaint |= before != self.companion.state();
        r.request_tick |= self.wants_tick();
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let fc = self.child(ctx);
        let answers = self.answers_shown();
        let mut r = self
            .companion
            .handle_accessibility_action(target, action, &fc);
        let mut part = Part::Companion;
        if !crate::widgets::claimed(&r) && self.speech.limit > 0. {
            r = self.speech.handle_accessibility_action(target, action, &fc);
            part = Part::Speech;
        }
        if !crate::widgets::claimed(&r) && answers {
            r = self
                .answers
                .handle_accessibility_action(target, action, &fc);
            part = Part::Answers;
        }
        if r.request_focus {
            self.router.set_focused(Some(part));
        }
        self.settle_answer(&mut r, ctx);
        r.request_tick |= self.wants_tick();
        r
    }
}
