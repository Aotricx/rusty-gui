//! Short messages above the window.
use super::{Glide, Wrap};
use crate::widgets::{data_viz, dialog::surface, icon::draw_icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Insets, Key, LayoutNode, LivePoliteness, MouseButton,
    Point, Rect, ScrollPhase, Semantics, Size, Theme, Tone, UiContext, Widget, WidgetId,
    WidgetRole, font, input::CursorIcon, text::TextLayout, untrusted::display_text,
};
use std::collections::VecDeque;

/// How many messages lie above each other while the stack is closed.
const SHOWN: usize = 3;
/// How many are kept. A program in a loop must not fill the memory.
const KEPT: usize = 50;
const OUTSIDE: Point = Point { x: -1e6, y: -1e6 };

/// A message for a [`ToastStack`].
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Its name in events and for [`ToastStack::update`]. Empty for one nobody asks about.
    pub id: String,
    /// What happened, in a few words. It has room for two lines.
    pub title: String,
    /// More about it.
    pub text: String,
    /// What kind of message it is.
    pub tone: Tone,
    /// The name of its button, such as "Undo".
    pub action: Option<String>,
    /// How long it stays, in milliseconds. `None` until somebody closes it.
    pub lifetime: Option<f32>,
    /// Whether it tells of something that still goes on.
    pub working: bool,
}
impl Toast {
    /// A message that stays for five seconds.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            title: title.into(),
            text: String::new(),
            tone: Tone::Neutral,
            action: None,
            lifetime: Some(5_000.),
            working: false,
        }
    }
    /// A message about something that goes on. It stays until it is updated or dismissed.
    #[must_use]
    pub fn working(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            lifetime: None,
            working: true,
            ..Self::new(title)
        }
    }
    /// Its name in events and updates.
    #[must_use]
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }
    /// More about it, up to three lines.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// What kind of message it is. Danger is told to a screen reader at once.
    #[must_use]
    pub fn with_tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// Adds a button. The message then stays for at least eight seconds.
    #[must_use]
    pub fn with_action(mut self, label: impl Into<String>) -> Self {
        self.action = Some(label.into());
        self.lifetime = self.lifetime.map(|ms| ms.max(8_000.));
        self
    }
    /// How long it stays, in milliseconds, or `None` until somebody closes it.
    #[must_use]
    pub fn with_lifetime(mut self, lifetime: Option<f32>) -> Self {
        self.lifetime = lifetime.filter(|ms| ms.is_finite()).map(|ms| ms.max(0.));
        self
    }
}

/// Where the messages of a [`ToastStack`] are. On a phone they are as wide as the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToastPlace {
    /// Below, at the right.
    #[default]
    BottomRight,
    /// Below, in the middle.
    BottomCenter,
    /// Above, at the right.
    TopRight,
    /// Above, in the middle.
    TopCenter,
}
impl ToastPlace {
    fn top(self) -> bool {
        matches!(self, Self::TopRight | Self::TopCenter)
    }
}

/// What a person did with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastEvent {
    /// They pressed the button of the message with this id.
    Action(String),
    /// They closed the message with this id.
    Closed(String),
}

#[derive(Debug)]
struct Item {
    toast: Toast,
    id: WidgetId,
    left: Option<f32>,
    /// Way from the edge of the window.
    away: Glide,
    /// Way to the side, while it is pulled or leaves.
    aside: Glide,
    leaving: bool,
    fresh: bool,
    /// What the words were wrapped for, the title and the text.
    words: Option<(Wrap, TextLayout, Option<TextLayout>)>,
    /// Whether the button is below the words, which have no room beside it.
    below: bool,
    height: f32,
    place: Rect,
    /// Where it will be when everything rests.
    rest: Rect,
}

/// What of a message the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Body,
    Action,
    Close,
}

/// Shows short messages above whatever is inside of it.
///
/// Wrap the root of the window. New messages come in at the edge and push the older ones back;
/// pointing at them spreads them out and stops their time. A message goes by itself, by its
/// cross, by pulling it to the side, or by F8 and Delete from the keyboard. A
/// [`Toast::working`] message can turn into its result with [`Self::update`].
///
/// ```
/// use rusty_gui::{Button, Toast, ToastStack, Tone};
/// let mut window = ToastStack::new(Button::new("Send"));
/// window.push(Toast::working("upload", "Sending photo"));
/// window.update("upload", Toast::new("Photo sent").with_tone(Tone::Success));
/// assert_eq!(window.len(), 1);
/// ```
#[derive(Debug)]
pub struct ToastStack<W> {
    child: W,
    bounds: Rect,
    /// The newest first.
    items: Vec<Item>,
    place: ToastPlace,
    /// Room at the edges that belongs to something else.
    clear: Insets,
    /// From zero for a closed stack to one for messages next to each other.
    open: Glide,
    hovered: bool,
    /// Spread out by a finger.
    pinned: bool,
    keys: Option<usize>,
    hover: Option<(WidgetId, Spot)>,
    pressed: Option<(WidgetId, Spot, f32)>,
    /// The message that a finger or two on a trackpad push to the side.
    swept: Option<WidgetId>,
    events: VecDeque<ToastEvent>,
    turn: f32,
    reduced: bool,
}
impl<W: Widget> ToastStack<W> {
    /// Shows messages above `child`.
    #[must_use]
    pub fn new(child: W) -> Self {
        Self {
            child,
            bounds: Rect::ZERO,
            items: Vec::new(),
            place: ToastPlace::default(),
            clear: Insets::ZERO,
            open: Glide::default(),
            hovered: false,
            pinned: false,
            keys: None,
            hover: None,
            pressed: None,
            swept: None,
            events: VecDeque::new(),
            turn: 0.,
            reduced: false,
        }
    }
    /// Shows them at another edge.
    #[must_use]
    pub fn with_place(mut self, place: ToastPlace) -> Self {
        self.place = place;
        self
    }
    /// Leaves room at the edges, so that messages cover neither a bar with a Back button above nor
    /// a composer or a tab bar below.
    #[must_use]
    pub fn with_clear(mut self, clear: Insets) -> Self {
        self.set_clear(clear);
        self
    }
    /// Changes the room of [`Self::with_clear`], as when a page with other bars opens. What is
    /// shown moves there.
    pub fn set_clear(&mut self, clear: Insets) {
        self.clear = clear;
    }
    /// The part of the window for messages.
    fn room(&self) -> Rect {
        self.bounds.inset(self.clear)
    }
    /// The widget inside.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The widget inside, to change it.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    /// Shows a message. One with the same id is replaced.
    pub fn push(&mut self, toast: Toast) {
        if !toast.id.is_empty() && self.find(&toast.id).is_some() {
            let id = toast.id.clone();
            self.update(&id, toast);
            return;
        }
        self.items.insert(
            0,
            Item {
                left: toast.lifetime,
                toast,
                id: WidgetId::next(),
                away: Glide::default(),
                aside: Glide::default(),
                leaving: false,
                fresh: true,
                words: None,
                below: false,
                height: 0.,
                place: Rect::ZERO,
                rest: Rect::ZERO,
            },
        );
        self.keys = self.keys.map(|i| i + 1);
        self.items.truncate(KEPT);
    }
    /// Turns a message into another one, in its place. Whether there was one with this id.
    pub fn update(&mut self, id: &str, toast: Toast) -> bool {
        let Some(i) = self.find(id) else {
            return false;
        };
        let item = &mut self.items[i];
        item.left = toast.lifetime;
        item.toast = Toast {
            id: id.into(),
            ..toast
        };
        item.words = None;
        true
    }
    /// Takes a message away.
    pub fn dismiss(&mut self, id: &str) {
        if let Some(i) = self.find(id) {
            self.leave(i);
        }
    }
    /// Takes all messages away.
    pub fn clear(&mut self) {
        for i in 0..self.items.len() {
            self.leave(i);
        }
    }
    /// How many messages there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.iter().filter(|i| !i.leaving).count()
    }
    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// What the person did with a message, in order, once each.
    pub fn take_event(&mut self) -> Option<ToastEvent> {
        self.events.pop_front()
    }
    fn find(&self, id: &str) -> Option<usize> {
        (self.items.iter()).position(|i| !i.leaving && i.toast.id == id)
    }
    fn leave(&mut self, i: usize) {
        let far = self.bounds.width.max(1.);
        if let Some(item) = self.items.get_mut(i).filter(|i| !i.leaving) {
            item.leaving = true;
            // On in the direction it was pulled.
            item.aside.to = if item.aside.at < 0. { -far } else { far };
        }
    }
    fn close(&mut self, i: usize) {
        if let Some(item) = self.items.get(i).filter(|i| !i.leaving) {
            self.events
                .push_back(ToastEvent::Closed(item.toast.id.clone()));
        }
        self.leave(i);
        self.after_key();
    }
    /// Lets a message go back to its place when it was not pushed far enough.
    fn settle(&mut self) -> bool {
        let id = self.swept.take();
        let item = self.items.iter_mut().find(|i| Some(i.id) == id);
        if let Some(item) = item.filter(|i| !i.leaving) {
            item.aside.to = 0.;
        }
        id.is_some()
    }
    fn act(&mut self, i: usize) {
        if let Some(item) = self.items.get(i).filter(|i| i.toast.action.is_some()) {
            self.events
                .push_back(ToastEvent::Action(item.toast.id.clone()));
            self.leave(i);
            self.after_key();
        }
    }
    /// Moves the keyboard to a message that is still there.
    fn after_key(&mut self) {
        if let Some(at) = self.keys {
            let here = |i: &usize| !self.items[*i].leaving;
            let n = self.items.len();
            self.keys = (at..n).find(here).or_else(|| (0..at).rev().find(here));
        }
        if self.is_empty() {
            self.pinned = false;
        }
    }
    fn spread(&self) -> bool {
        self.hovered || self.pinned || self.keys.is_some()
    }
    /// Whether the time of the messages stands still.
    fn waits(&self) -> bool {
        self.spread() || self.pressed.is_some()
    }
    fn wide(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let room = (self.room().width - self.margin(ctx) * 2.).max(0.);
        if ctx.compact {
            room.min(s.s8 * 14.)
        } else {
            room.min(s.s8 * 11.)
        }
    }
    fn margin(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if ctx.compact { s.s3 } else { s.s4 }
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.sm
        }
    }
    fn action_width(item: &Item, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        item.toast.action.as_ref().map_or(0., |a| {
            let size = t.type_scale.label;
            font::measure_text(a, size, FontWeight::SemiBold)
                .width
                .ceil()
                + t.spacing.s3 * 2.
        })
    }
    /// Wraps the words of every message and finds its height.
    fn write(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let wide = self.wide(ctx);
        for item in &mut self.items {
            let key = Wrap::new(wide, t);
            if item.words.as_ref().is_none_or(|w| w.0 != key) {
                let wrap = |room: f32| {
                    let (copy, label) = (t.type_scale.copy, t.type_scale.label);
                    let room = room.max(s.s8);
                    let title = display_text(&item.toast.title);
                    let title =
                        TextLayout::wrapped(&title, copy, FontWeight::SemiBold, room).aligned();
                    let text = (!item.toast.text.is_empty()).then(|| {
                        let text = display_text(&item.toast.text);
                        TextLayout::wrapped(&text, label, FontWeight::Regular, room).aligned()
                    });
                    (key, title, text)
                };
                let alone = wide - (s.s3 + s.s5 + s.s3 + Self::side(ctx) + s.s2);
                let beside = alone - Self::action_width(item, ctx) - s.s0_5;
                item.below = false;
                item.words = Some(wrap(alone));
                if item.toast.action.is_some() {
                    let words = wrap(beside);
                    // On a phone a long message would become a column of single words.
                    item.below = words.1.lines.len() > if beside < s.s8 * 5. { 1 } else { 2 }
                        || words.2.as_ref().is_some_and(|text| text.lines.len() > 3);
                    if !item.below {
                        item.words = Some(words);
                    }
                }
            }
            let (title, text) = Self::heights(item, t);
            let words = title + text + Self::foot(item, ctx);
            item.height = (words + s.s3 * 2.).max(Self::side(ctx) + s.s2);
        }
    }
    /// The room of a button below the words.
    fn foot(item: &Item, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if !item.below {
            0.
        } else if ctx.compact {
            Self::side(ctx)
        } else {
            s.s2 + Self::side(ctx)
        }
    }
    /// How high the title and the text are, with two and three lines at most.
    fn heights(item: &Item, t: &Theme) -> (f32, f32) {
        let lines = |words: &TextLayout, most: usize| words.lines.len().min(most) as f32;
        let (title, text) = item.words.as_ref().map_or((1., 0.), |(_, title, text)| {
            let text = text.as_ref().map_or(0., |text| lines(text, 3));
            (lines(title, 2).max(1.), text)
        });
        (
            title * font::line_height(t.type_scale.copy),
            text * font::line_height(t.type_scale.label),
        )
    }
    /// Sends every message to where it belongs now.
    fn aim(&mut self, ctx: &UiContext<'_>) {
        let s = ctx.theme.spacing;
        let margin = self.margin(ctx);
        let spread = self.spread();
        self.open.to = if spread { 1. } else { 0. };
        let (mut sum, mut index) = (margin, 0);
        for item in &mut self.items {
            let to = if spread {
                sum
            } else {
                margin + index.min(SHOWN) as f32 * s.s2
            };
            if item.fresh {
                item.fresh = false;
                item.away.at = -item.height - margin;
            }
            item.away.to = to;
            if !item.leaving {
                sum += item.height + s.s2;
                index += 1;
            }
        }
        if ctx.theme.motion.reduced {
            self.open.at = self.open.to;
            for item in &mut self.items {
                item.away.at = item.away.to;
            }
            self.items.retain(|i| !i.leaving);
        }
        let wide = self.wide(ctx);
        let r = self.room();
        let right = matches!(self.place, ToastPlace::BottomRight | ToastPlace::TopRight);
        let x = if right && !ctx.compact {
            r.right() - margin - wide
        } else {
            r.x + (r.width - wide) * 0.5
        };
        let front = (self.items.iter().find(|i| !i.leaving)).map_or(0., |i| i.height);
        let (open, top) = (self.open, self.place.top());
        let mut index = 0;
        for item in &mut self.items {
            // Behind each other all are as high as the first one, and a little narrower.
            let first = index == 0 || item.leaving;
            let seat = |open: f32, away: f32, aside: f32| {
                let less = index as f32 * s.s2 * (1. - open);
                let high = if first {
                    item.height
                } else {
                    front + (item.height - front) * open
                };
                let y = if top {
                    r.y + away
                } else {
                    r.bottom() - away - high
                };
                Rect::new(x + aside + less, y, wide - less * 2., high)
            };
            let place = seat(open.at, item.away.at, item.aside.at);
            let rest = seat(open.to, item.away.to, 0.);
            (item.place, item.rest) = (place, rest);
            if !item.leaving {
                index = (index + 1).min(SHOWN);
            }
        }
        if !self.items.iter().any(|i| !i.leaving) {
            (self.hovered, self.keys) = (false, None);
        }
    }
    fn buttons(item: &Item, r: Rect, ctx: &UiContext<'_>) -> (Rect, Rect) {
        let s = ctx.theme.spacing;
        let side = Self::side(ctx);
        let pad = s.s1;
        // The cross belongs to the title, or to the button when there is one.
        let line = font::line_height(ctx.theme.type_scale.copy);
        let (title, text) = Self::heights(item, ctx.theme);
        let wide = Self::action_width(item, ctx);
        let foot = Self::foot(item, ctx);
        let line = if wide > 0. && !item.below {
            r.center().y
        } else {
            r.center().y - (title + text + foot - line) * 0.5
        };
        let close = Rect::new(r.right() - pad - side, line - side * 0.5, side, side);
        let action = if item.below {
            let bottom = r.center().y + (title + text + foot) * 0.5;
            Rect::new(r.x + s.s3 + s.s5 + s.s3, bottom - side, wide, side)
        } else {
            Rect::new(close.x - wide - s.s0_5, close.y, wide, side)
        };
        (action, close)
    }
    /// The message below `p`, the first one on top.
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<(usize, Spot)> {
        let i = (self.items.iter()).position(|i| !i.leaving && i.place.contains_half_open(p))?;
        let (action, close) = Self::buttons(&self.items[i], self.items[i].place, ctx);
        let front = i == 0 || self.open.at > 0.5;
        let spot = if !front {
            Spot::Body
        } else if close.contains_half_open(p) {
            Spot::Close
        } else if self.items[i].toast.action.is_some() && action.contains_half_open(p) {
            Spot::Action
        } else {
            Spot::Body
        };
        Some((i, spot))
    }
    /// The whole area of the messages, with the room between them.
    fn area(&self) -> Option<Rect> {
        let mut all: Option<Rect> = None;
        for item in self.items.iter().filter(|i| !i.leaving) {
            all = Some(all.map_or(item.place, |a| {
                let (x, y) = (a.x.min(item.place.x), a.y.min(item.place.y));
                Rect::new(
                    x,
                    y,
                    a.right().max(item.place.right()) - x,
                    a.bottom().max(item.place.bottom()) - y,
                )
            }));
        }
        all
    }
    fn moving(&self) -> bool {
        self.open.moving()
            || (self.items.iter())
                .any(|i| i.away.moving() || i.aside.moving() || i.fresh || i.leaving)
    }
    fn tick(&mut self, dt: f32, ctx: &UiContext<'_>) -> bool {
        let reduced = ctx.theme.motion.reduced;
        let mut moved = self.open.step(dt, 0.004, reduced);
        let waits = self.waits();
        for i in 0..self.items.len() {
            let item = &mut self.items[i];
            moved |= item.away.step(dt, 0.25, reduced);
            moved |= item.aside.step(dt, 0.5, reduced);
            if let (Some(left), false, false) = (&mut item.left, waits, item.leaving) {
                *left -= dt;
                if *left <= 0. {
                    self.leave(i);
                    moved = true;
                }
            }
        }
        let count = self.items.len();
        let width = self.wide(ctx);
        self.items
            .retain(|i| !(i.leaving && i.aside.at.abs() >= width.min(i.aside.to.abs())));
        if self.items.len() != count {
            self.after_key();
            moved = true;
        }
        if self.busy() && !reduced {
            self.turn = (self.turn + dt / 1_100.).fract();
            moved = true;
        }
        moved
    }
    /// Whether a sign turns that can be seen.
    fn busy(&self) -> bool {
        let seen = if self.spread() { KEPT } else { 1 };
        self.items.iter().take(seen).any(|i| i.toast.working)
    }
    fn tone(tone: Tone, t: &Theme) -> (Color, IconName) {
        let p = &t.palette;
        match tone {
            Tone::Neutral => (p.muted, IconName::Info),
            Tone::Accent => (p.accent_ink, IconName::Sparkles),
            Tone::Success => (p.success, IconName::CheckCircle),
            Tone::Warning => (p.warning, IconName::Warning),
            Tone::Danger => (p.danger, IconName::AlertCircle),
            Tone::Info => (p.info, IconName::Info),
        }
    }
    fn paint_item(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let item = &self.items[i];
        let r = item.place;
        let round = CornerRadii::all(t.radii.lg);
        surface(c, r, round, if i == 0 { 3 } else { 1 }, ctx);
        // What lies behind the first one shows nothing until the stack opens.
        let alpha = if i == 0 || item.leaving {
            1.
        } else {
            ((self.open.at - 0.4) / 0.6).clamp(0., 1.)
        };
        if alpha <= 0. {
            return;
        }
        c.push_clip(r);
        let (tone, icon) = Self::tone(item.toast.tone, t);
        let (title, text) = Self::heights(item, t);
        let y = r.y + (r.height - title - text - Self::foot(item, ctx)) * 0.5;
        let first = font::line_height(t.type_scale.copy);
        let side = s.s5;
        let sign = Rect::new(r.x + s.s3, y + (first - side) * 0.5, side, side);
        if item.toast.working {
            let place = sign.inset(Insets::all(s.s0_5));
            data_viz::arc(c, place, t.focus_width, 0., 1., p.border);
            data_viz::arc(c, place, t.focus_width, self.turn, 0.3, p.accent);
        } else {
            draw_icon(c, sign, icon, t.focus_width, tone.with_alpha(alpha));
        }
        let (action, close) = Self::buttons(item, r, ctx);
        let x = sign.right() + s.s3;
        let beside = action.width > 0. && !item.below;
        let end = if beside { action.x } else { close.x };
        let ink = p.text.with_alpha(alpha);
        if let Some((_, title_words, text)) = &item.words {
            let parts = [
                (Some(title_words), y, 2, ink),
                (text.as_ref(), y + title, 3, p.muted.with_alpha(alpha)),
            ];
            for (words, y, most, ink) in parts {
                let Some(words) = words else { continue };
                let high = font::line_height(words.font_size);
                for n in 0..words.lines.len().min(most) {
                    let at = Point::new(x, y + n as f32 * high);
                    if n + 1 == most && words.lines.len() > most {
                        let row = Rect::new(at.x, at.y, (end - s.s1 - x).max(0.), high);
                        crate::widgets::cut_line(c, row, words, n, ink);
                    } else {
                        c.draw_text_line(words, n, at, ink);
                    }
                }
            }
        }
        let hot = |spot| self.hover == Some((item.id, spot));
        let held = |spot| self.pressed.is_some_and(|q| (q.0, q.1) == (item.id, spot));
        let small = CornerRadii::all(t.radii.sm);
        let fill = |spot, rest: Color| {
            if held(spot) {
                p.press
            } else if hot(spot) {
                p.hover
            } else {
                rest
            }
        };
        if let Some(name) = &item.toast.action {
            let flat = t.control_heights.sm;
            let place = Rect::new(action.x, action.center().y - flat * 0.5, action.width, flat);
            let ground = fill(Spot::Action, p.surface_control).with_alpha(alpha);
            c.fill_rounded_rect(place, small, ground);
            let edge = p.border.with_alpha(alpha);
            c.stroke_rounded_rect(place, small, t.border_width(), edge);
            let (size, weight) = (t.type_scale.label, FontWeight::SemiBold);
            line_label(c, place, name, size, weight, ink, true);
        }
        let flat = t.control_heights.sm;
        let at = close.center();
        let place = Rect::new(at.x - flat * 0.5, at.y - flat * 0.5, flat, flat);
        if hot(Spot::Close) || held(Spot::Close) {
            c.fill_rounded_rect(place, small, fill(Spot::Close, p.hover));
        }
        let cross = place.inset(Insets::all((flat - s.s4) * 0.5));
        let ink = if hot(Spot::Close) { p.text } else { p.muted };
        let ink = ink.with_alpha(alpha);
        draw_icon(c, cross, IconName::Close, t.focus_width, ink);
        c.pop_clip();
        if self.keys == Some(i) {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
impl<W: Widget> Widget for ToastStack<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        let counts = !self.waits() && self.items.iter().any(|i| i.left.is_some());
        let turns = self.busy() && !self.reduced;
        self.moving() || counts || turns || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let child = self.child.wants_tick();
        if self.moving() || (self.busy() && !self.reduced) {
            return None;
        }
        // Until a message has had its time there is nothing to do.
        let next = (self.items.iter())
            .filter_map(|i| i.left)
            .fold(f32::INFINITY, f32::min)
            .max(1.);
        match (next.is_finite() && !self.waits(), child) {
            (false, _) => self.child.tick_interval_ms(),
            (true, false) => Some(next),
            (true, true) => self.child.tick_interval_ms().map(|ms| ms.min(next)),
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.reduced = ctx.theme.motion.reduced;
        let mut node = self.child.layout(r, ctx);
        self.write(ctx);
        self.aim(ctx);
        let p = &ctx.theme.palette;
        for (i, item) in self.items.iter().enumerate() {
            // One that lies hidden behind the others stays here: a node that comes back is news.
            if item.leaving {
                continue;
            }
            let danger = item.toast.tone == Tone::Danger;
            let (role, live) = if danger {
                (AccessRole::Alert, LivePoliteness::Assertive)
            } else {
                (AccessRole::Status, LivePoliteness::Polite)
            };
            let ground = p.surface_overlay;
            let mut toast = LayoutNode::new(item.id, "Toast", WidgetRole::Overlay, item.rest)
                .with_contrast(p.text, ground, false)
                .with_semantics(
                    Semantics::new(role)
                        .named(&item.toast.title)
                        .described(&item.toast.text)
                        .live(live),
                );
            if i == 0 || self.open.to >= 1. {
                let (action, close) = Self::buttons(item, item.rest, ctx);
                let button = |n: u32, name: &str, place: Rect| {
                    let id = item.id.derived(n);
                    LayoutNode::new(id, name, WidgetRole::Text, place).with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(name)
                            .with_actions(&[AccessActionKind::Press]),
                    )
                };
                if let Some(name) = &item.toast.action {
                    toast.children.push(button(1, name, action));
                }
                toast.children.push(button(2, "Close message", close));
            }
            node.children.push(toast);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        if self.items.is_empty() {
            return;
        }
        c.push_clip(self.bounds);
        for i in (0..self.items.len()).rev() {
            let hidden = i > SHOWN && self.open.at == 0.;
            if !hidden || self.items[i].leaving {
                self.paint_item(i, c, ctx);
            }
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press) {
            for i in 0..self.items.len() {
                let id = self.items[i].id;
                if target == id.derived(1) || target == id.derived(2) {
                    if target == id.derived(1) {
                        self.act(i);
                    } else {
                        self.close(i);
                    }
                    return EventResponse {
                        request_tick: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
        }
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let going = EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        match e {
            Event::Tick { dt_ms } => {
                let moved = self.tick(*dt_ms, ctx);
                let mut r = self.child.handle_event(e, ctx);
                r.needs_repaint |= moved;
                r.request_tick |= self.wants_tick();
                r
            }
            _ if self.items.is_empty() => self.child.handle_event(e, ctx),
            Event::PointerMove(_) if self.settle() => self.handle_event(e, ctx).merge(going),
            Event::PointerMove(pos) => {
                if let Some((id, spot, from)) = self.pressed {
                    if spot == Spot::Body {
                        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                            item.aside = Glide::new(pos.x - from);
                        }
                    }
                    return going;
                }
                let hit = self.hit(*pos, ctx);
                let old = (self.hovered, self.hover);
                self.hover = hit.map(|(i, spot)| (self.items[i].id, spot));
                // The room between two messages belongs to them, or the stack would close.
                let over = hit.is_some()
                    || (self.hovered && self.area().is_some_and(|a| a.contains_half_open(*pos)));
                self.hovered = over;
                let mut r = if over {
                    let mut r = self.child.handle_event(&Event::PointerMove(OUTSIDE), ctx);
                    let button = hit.is_some_and(|h| h.1 != Spot::Body);
                    r.cursor = Some(if button {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    });
                    r.handled = true;
                    r
                } else {
                    self.child.handle_event(e, ctx)
                };
                if old != (self.hovered, self.hover) {
                    r.needs_repaint = true;
                    r.request_tick = true;
                }
                r
            }
            Event::PointerDown { pos, button, .. } => {
                let Some((i, spot)) = self.hit(*pos, ctx) else {
                    let old = self.spread();
                    (self.pinned, self.keys) = (false, None);
                    let mut r = self.child.handle_event(e, ctx);
                    r.needs_repaint |= old;
                    r.request_tick |= old;
                    return r;
                };
                if *button == MouseButton::Left {
                    let from = pos.x - self.items[i].aside.at;
                    self.pressed = Some((self.items[i].id, spot, from));
                    self.hover = Some((self.items[i].id, spot));
                }
                going
            }
            Event::PointerUp { pos, .. } if self.pressed.is_some() => {
                let Some((id, spot, from)) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                let hit = self.hit(*pos, ctx);
                let Some(i) = self.items.iter().position(|i| i.id == id) else {
                    return going;
                };
                match spot {
                    Spot::Body => {
                        let way = pos.x - from;
                        if way.abs() > ctx.theme.spacing.s8 * 2. {
                            self.close(i);
                        } else {
                            self.items[i].aside.to = 0.;
                            // Without a mouse a tap spreads the messages.
                            if way.abs() < 4. && ctx.compact {
                                self.pinned = !self.pinned && self.len() > 1;
                            }
                        }
                    }
                    _ if hit != Some((i, spot)) => {}
                    Spot::Action => self.act(i),
                    Spot::Close => self.close(i),
                }
                going
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.swept.is_some() || self.hit(*pos, ctx).is_some() => {
                if delta_x.abs() > delta_y.abs() && self.swept.is_none() {
                    self.swept = self.hit(*pos, ctx).map(|(i, _)| self.items[i].id);
                }
                let id = self.swept;
                let found = |i: &Item| Some(i.id) == id && !i.leaving;
                if let Some(i) = self.items.iter().position(found) {
                    let way = self.items[i].aside.at - delta_x;
                    self.items[i].aside = Glide::new(way);
                    if way.abs() > ctx.theme.spacing.s8 * 2. {
                        self.close(i);
                    }
                    return going;
                }
                EventResponse {
                    handled: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::ScrollPhase { phase, .. }
                if !matches!(phase, ScrollPhase::Began | ScrollPhase::MomentumBegan)
                    && self.settle() =>
            {
                going
            }
            Event::ContextMenu { pos }
            | Event::LongPress { pos }
            | Event::MultiClick { pos, .. }
                if self.hit(*pos, ctx).is_some() =>
            {
                EventResponse {
                    handled: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, .. } if *key == Key::function(8) => {
                self.keys = if self.keys.is_some() || self.is_empty() {
                    None
                } else {
                    self.items.iter().position(|i| !i.leaving)
                };
                going
            }
            Event::KeyDown { key, .. } if self.keys.is_some() => {
                let at = self.keys.unwrap_or_default();
                let here = |i: &usize| !self.items[*i].leaving;
                let older = (at + 1..self.items.len()).find(here);
                let newer = (0..at).rev().find(here);
                let (up, down) = if self.place.top() {
                    (newer, older)
                } else {
                    (older, newer)
                };
                match key {
                    Key::ArrowUp => self.keys = up.or(self.keys),
                    Key::ArrowDown => self.keys = down.or(self.keys),
                    Key::Enter | Key::Character(' ') => self.act(at),
                    Key::Delete | Key::Backspace => self.close(at),
                    Key::Escape | Key::Tab => self.keys = None,
                    _ => {
                        self.keys = None;
                        return self.child.handle_event(e, ctx).merge(EventResponse {
                            needs_repaint: true,
                            request_tick: true,
                            ..EventResponse::IGNORED
                        });
                    }
                }
                going
            }
            Event::FocusLost => {
                self.pressed = None;
                (self.hovered, self.hover, self.keys) = (false, None, None);
                for item in self.items.iter_mut().filter(|i| !i.leaving) {
                    item.aside.to = 0.;
                }
                self.child.handle_event(e, ctx).merge(EventResponse {
                    needs_repaint: true,
                    request_tick: true,
                    ..EventResponse::IGNORED
                })
            }
            _ => self.child.handle_event(e, ctx),
        }
    }
}
