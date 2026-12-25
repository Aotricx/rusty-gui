//! Cards in columns, to pull from one to the next.
use super::{Glide, Wrap};
use crate::widgets::{icon::draw_icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Insets, Key, LayoutNode, LivePoliteness, MouseButton,
    Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
    text::TextLayout,
};
use std::collections::VecDeque;

/// A card of a [`KanbanBoard`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KanbanCard {
    /// Its name in events.
    pub id: String,
    /// What is to be done.
    pub title: String,
    /// More about it, shown in two lines.
    pub text: String,
    /// Short words with the number of their data color.
    pub tags: Vec<(String, usize)>,
    /// A last word at the end, such as a date or a name.
    pub note: String,
}
impl KanbanCard {
    /// A card with a title.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }
    /// More about it.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Adds a short word with a dot in a data color of the theme.
    #[must_use]
    pub fn with_tag(mut self, tag: impl Into<String>, color: usize) -> Self {
        self.tags.push((tag.into(), color));
        self
    }
    /// A last word at the end.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}

/// A column of a [`KanbanBoard`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KanbanColumn {
    id: String,
    title: String,
    cards: Vec<KanbanCard>,
    limit: Option<usize>,
}
impl KanbanColumn {
    /// An empty column.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }
    /// The cards in it, from the top.
    #[must_use]
    pub fn with_cards(mut self, cards: impl IntoIterator<Item = KanbanCard>) -> Self {
        self.cards = cards.into_iter().collect();
        self
    }
    /// How many cards it should have at most. More are possible, and marked.
    #[must_use]
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// A card that was put somewhere else on a [`KanbanBoard`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanMove {
    /// The id of the card.
    pub card: String,
    /// The id of the column it was in.
    pub from: String,
    /// The id of the column it is in now.
    pub to: String,
    /// Its place in that column, from the top.
    pub index: usize,
}

#[derive(Debug)]
struct Slot {
    card: KanbanCard,
    id: WidgetId,
    /// Place in the column, from its left and from the top of its first card.
    x: Glide,
    y: Glide,
    fresh: bool,
    height: f32,
    /// What the words are wrapped for, the title and the text.
    words: Option<(Wrap, TextLayout, Option<TextLayout>)>,
}
impl Slot {
    fn new(card: KanbanCard) -> Self {
        Self {
            card,
            id: WidgetId::next(),
            x: Glide::default(),
            y: Glide::default(),
            fresh: true,
            height: 0.,
            words: None,
        }
    }
}
#[derive(Debug)]
struct Lane {
    id: String,
    node: WidgetId,
    title: String,
    limit: Option<usize>,
    cards: Vec<Slot>,
    scroll: f32,
    /// The whole column, and the part its cards are in.
    place: Rect,
    list: Rect,
    /// Height of all its cards.
    content: f32,
}
type Seat = (usize, usize);

#[derive(Debug, Clone, Copy)]
struct Drag {
    from: Seat,
    at: Seat,
    /// Where in the card the pointer holds it.
    grab: Point,
    pos: Point,
    /// Whether it is on its way, and not only pressed.
    lifted: bool,
    keys: bool,
}

/// A board of cards in columns. Pull a card to another place, and the others make room.
///
/// The board moves its cards by itself and tells about it with [`Self::take_move`]. On a phone
/// hold a card until it lifts; the columns scroll to the side. With the keyboard the arrow keys
/// go from card to card, Space lifts and drops one, and Escape puts it back.
///
/// ```
/// use rusty_gui::{KanbanBoard, KanbanCard, KanbanColumn};
/// let mut board = KanbanBoard::new([
///     KanbanColumn::new("todo", "To do").with_cards([KanbanCard::new("a", "Write the text")]),
///     KanbanColumn::new("done", "Done"),
/// ]);
/// board.push_card("done", KanbanCard::new("b", "Choose a name"));
/// assert_eq!(board.cards("done").count(), 1);
/// ```
#[derive(Debug)]
pub struct KanbanBoard {
    id: WidgetId,
    bounds: Rect,
    lanes: Vec<Lane>,
    label: String,
    scroll: f32,
    wide: f32,
    gap: f32,
    cursor: Seat,
    hover: Option<Seat>,
    drag: Option<Drag>,
    moves: VecDeque<KanbanMove>,
    opened: Option<String>,
    said: String,
}
impl KanbanBoard {
    /// A board with these columns, from the left.
    #[must_use]
    pub fn new(columns: impl IntoIterator<Item = KanbanColumn>) -> Self {
        let lane = |c: KanbanColumn| Lane {
            id: c.id,
            node: WidgetId::next(),
            title: c.title,
            limit: c.limit,
            cards: c.cards.into_iter().map(Slot::new).collect(),
            scroll: 0.,
            place: Rect::ZERO,
            list: Rect::ZERO,
            content: 0.,
        };
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            lanes: columns.into_iter().map(lane).collect(),
            label: "Board".into(),
            scroll: 0.,
            wide: 0.,
            gap: 0.,
            cursor: (0, 0),
            hover: None,
            drag: None,
            moves: VecDeque::new(),
            opened: None,
            said: String::new(),
        }
    }
    /// The name of the board, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The cards of a column from the top.
    pub fn cards(&self, column: &str) -> impl Iterator<Item = &KanbanCard> + '_ {
        let lane = self.lanes.iter().find(|l| l.id == column);
        lane.into_iter().flat_map(|l| &l.cards).map(|c| &c.card)
    }
    /// Puts a card below the others of a column. Whether there is such a column.
    pub fn push_card(&mut self, column: &str, card: KanbanCard) -> bool {
        self.insert_card(column, usize::MAX, card)
    }
    /// Puts a card at a place of a column, or below the others when it has fewer. With
    /// [`Self::remove_card`] it moves one, for example back when the person undoes a move.
    /// Whether there is such a column.
    pub fn insert_card(&mut self, column: &str, index: usize, card: KanbanCard) -> bool {
        self.put_back();
        let lane = self.lanes.iter_mut().find(|l| l.id == column);
        lane.is_some_and(|l| {
            l.cards.insert(index.min(l.cards.len()), Slot::new(card));
            true
        })
    }
    /// Takes a card from the board.
    pub fn remove_card(&mut self, id: &str) -> Option<KanbanCard> {
        self.put_back();
        for lane in &mut self.lanes {
            if let Some(i) = lane.cards.iter().position(|c| c.card.id == id) {
                self.hover = None;
                return Some(lane.cards.remove(i).card);
            }
        }
        None
    }
    /// The next card that the person put somewhere else.
    pub fn take_move(&mut self) -> Option<KanbanMove> {
        self.moves.pop_front()
    }
    /// The id of the card the person pressed, once.
    pub fn take_opened(&mut self) -> Option<String> {
        self.opened.take()
    }
    fn slot(&self, seat: Seat) -> Option<&Slot> {
        self.lanes.get(seat.0)?.cards.get(seat.1)
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if ctx.compact { s.touch_gap } else { s.s1_5 }
    }
    fn head(ctx: &UiContext<'_>) -> f32 {
        font::line_height(ctx.theme.type_scale.copy) + ctx.theme.spacing.s2 * 2.
    }
    /// How wide a column is in a board of `width`, with the gap behind it.
    fn pitch(&self, width: f32, ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        let n = self.lanes.len().max(1) as f32;
        let even = (width - s.s3 * (n - 1.)) / n;
        let least = s.s8 * 6.5;
        let wide = if even >= least {
            even
        } else if ctx.compact {
            // The next column looks in, so that the person knows of it.
            (width * 0.82).min(s.s8 * 10.)
        } else {
            least.min(width)
        };
        (wide, wide + s.s3)
    }
    /// Wraps the words of a card of this width and returns its height.
    fn write(slot: &mut Slot, wide: f32, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let room = (wide - s.s3 * 2.).max(1.);
        let key = Wrap::new(room, t);
        if slot.words.as_ref().is_none_or(|w| w.0 != key) {
            let (copy, label) = (t.type_scale.copy, t.type_scale.label);
            let title = TextLayout::wrapped(&slot.card.title, copy, FontWeight::Medium, room);
            let text = (!slot.card.text.is_empty())
                .then(|| TextLayout::wrapped(&slot.card.text, label, FontWeight::Regular, room));
            slot.words = Some((key, title, text));
        }
        slot.height = Self::tall(slot, ctx);
    }
    fn tall(slot: &Slot, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let label = font::line_height(t.type_scale.label);
        let (title, text) = slot.words.as_ref().map_or((1, 0), |(_, a, b)| {
            let text = b.as_ref().map_or(0, |b| b.lines.len().min(2));
            (a.lines.len().min(3), text)
        });
        let mut high = s.s3 * 2. + title as f32 * font::line_height(t.type_scale.copy);
        if text > 0 {
            high += s.s0_5 + text as f32 * label;
        }
        if !slot.card.tags.is_empty() || !slot.card.note.is_empty() {
            high += s.s2 + label;
        }
        high
    }
    /// The place of a card on the screen now.
    fn place(&self, seat: Seat) -> Rect {
        let Some(lane) = self.lanes.get(seat.0) else {
            return Rect::ZERO;
        };
        let Some(slot) = lane.cards.get(seat.1) else {
            return Rect::ZERO;
        };
        let (x, y) = (lane.list.x, lane.list.y - lane.scroll);
        if let Some(d) = self.drag.filter(|d| d.at == seat && d.lifted && !d.keys) {
            let at = Point::new(d.pos.x - d.grab.x, d.pos.y - d.grab.y);
            return Rect::new(at.x, at.y, lane.list.width, slot.height);
        }
        Rect::new(x + slot.x.at, y + slot.y.at, lane.list.width, slot.height)
    }
    fn hit(&self, p: Point) -> Option<Seat> {
        let i = (self.lanes.iter()).position(|l| l.list.contains_half_open(p))?;
        let n = self.lanes[i].cards.len();
        let j = (0..n).find(|j| self.place((i, *j)).contains_half_open(p))?;
        Some((i, j))
    }
    /// Moves the lifted card to another seat, and the others make room.
    fn reseat(&mut self, to: Seat) {
        let Some(at) = self.drag.map(|d| d.at).filter(|at| *at != to) else {
            return;
        };
        let slot = self.lanes[at.0].cards.remove(at.1);
        let index = to.1.min(self.lanes[to.0].cards.len());
        self.lanes[to.0].cards.insert(index, slot);
        if let Some(d) = &mut self.drag {
            d.at = (to.0, index);
        }
        self.cursor = (to.0, index);
    }
    /// The seat the pointer has the card over.
    fn over(&self, d: &Drag) -> Seat {
        let mid = d.pos.x - d.grab.x + self.wide * 0.5;
        let far = |l: &Lane| (l.place.center().x - mid).abs();
        let mut lane = d.at.0;
        for (i, l) in self.lanes.iter().enumerate() {
            if far(l) < far(&self.lanes[lane]) {
                lane = i;
            }
        }
        let l = &self.lanes[lane];
        let high = self.slot(d.at).map_or(0., |s| s.height);
        let y = d.pos.y - d.grab.y + high * 0.5 - (l.list.y - l.scroll);
        let (mut index, mut top) = (0, 0.);
        for (j, slot) in l.cards.iter().enumerate() {
            if (lane, j) == d.at {
                continue;
            }
            if y < top + slot.height * 0.5 {
                break;
            }
            top += slot.height + self.gap;
            index += 1;
        }
        (lane, index)
    }
    fn say_place(&mut self, word: &str) {
        let (i, j) = self.cursor;
        let (Some(slot), Some(lane)) = (self.slot((i, j)), self.lanes.get(i)) else {
            return;
        };
        let (title, count) = (&slot.card.title, lane.cards.len());
        self.said = format!("{title} {word} {}, {} of {count}", lane.title, j + 1);
    }
    /// Lets go of the card where it is.
    fn drop_card(&mut self) {
        let Some(d) = self.drag.take() else { return };
        if !d.lifted {
            return;
        }
        // From the hand it glides into its seat.
        let place = {
            self.drag = Some(d);
            let place = self.place(d.at);
            self.drag = None;
            place
        };
        let lane = &mut self.lanes[d.at.0];
        let (x, y) = (lane.list.x, lane.list.y - lane.scroll);
        if let Some(slot) = lane.cards.get_mut(d.at.1) {
            slot.x.at = place.x - x;
            slot.y.at = place.y - y;
            if d.at != d.from {
                self.moves.push_back(KanbanMove {
                    card: slot.card.id.clone(),
                    from: self.lanes[d.from.0].id.clone(),
                    to: self.lanes[d.at.0].id.clone(),
                    index: d.at.1,
                });
            }
        }
        self.cursor = d.at;
        self.say_place("is in");
    }
    /// Puts a lifted card back to where it came from.
    fn put_back(&mut self) {
        if let Some(d) = self.drag {
            self.reseat(d.from);
            let place = self.place(self.drag.map_or(d.from, |d| d.at));
            self.drag = None;
            let lane = &mut self.lanes[d.from.0];
            let (x, y) = (lane.list.x, lane.list.y - lane.scroll);
            if let (Some(slot), true) = (lane.cards.get_mut(d.from.1), d.lifted) {
                (slot.x.at, slot.y.at) = (place.x - x, place.y - y);
            }
            self.cursor = d.from;
            if d.lifted {
                self.say_place("is back in");
            }
        }
    }
    fn most(&self) -> f32 {
        let last = self.lanes.last().map_or(0., |l| l.place.right());
        (last + self.scroll - self.bounds.right()).max(0.)
    }
    /// Scrolls so that the card at the cursor can be seen.
    fn show(&mut self) {
        let (i, j) = self.cursor;
        let Some(lane) = self.lanes.get_mut(i) else {
            return;
        };
        if let Some(slot) = lane.cards.get(j) {
            let (top, bottom) = (slot.y.to, slot.y.to + slot.height);
            lane.scroll = lane.scroll.max(bottom - lane.list.height).min(top).max(0.);
        }
        let place = lane.place;
        if place.x < self.bounds.x {
            self.scroll -= self.bounds.x - place.x;
        } else if place.right() > self.bounds.right() {
            self.scroll += place.right() - self.bounds.right();
        }
        self.scroll = self.scroll.max(0.);
    }
    /// A step of the keyboard from card to card, or of the lifted card.
    fn walk(&mut self, x: isize, y: isize) {
        let lifted = self.drag.is_some();
        let (i, j) = self.cursor;
        let size = |i: usize| self.lanes[i].cards.len();
        let to = if x == 0 {
            let last = size(i).saturating_sub(1);
            (i, j.saturating_add_signed(y).min(last))
        } else {
            let mut lane = i;
            loop {
                let Some(next) = lane.checked_add_signed(x).filter(|l| *l < self.lanes.len())
                else {
                    return;
                };
                lane = next;
                // An empty column has no card to stand on, but room for one.
                if lifted || size(lane) > 0 {
                    break;
                }
            }
            let last = if lifted {
                size(lane)
            } else {
                size(lane).saturating_sub(1)
            };
            (lane, j.min(last))
        };
        if lifted {
            self.reseat(to);
            self.say_place("goes to");
        } else {
            self.cursor = to;
        }
    }
    fn lift(&mut self, seat: Seat, pos: Point, keys: bool) {
        let place = self.place(seat);
        self.cursor = seat;
        self.drag = Some(Drag {
            from: seat,
            at: seat,
            grab: Point::new(pos.x - place.x, pos.y - place.y),
            pos,
            lifted: true,
            keys,
        });
        self.say_place("is lifted in");
    }
    /// Scrolls on while a card is held at an edge. Whether anything moved.
    fn drift(&mut self, dt: f32, ctx: &UiContext<'_>) -> bool {
        let Some(d) = self.drag.filter(|d| d.lifted && !d.keys) else {
            return false;
        };
        let edge = ctx.theme.spacing.s8;
        let push = |v: f32, from: f32, to: f32| {
            let before = ((from + edge - v) / edge).clamp(0., 1.);
            let after = ((v - (to - edge)) / edge).clamp(0., 1.);
            (after - before) * dt * 0.6
        };
        let old = (self.scroll, self.lanes[d.at.0].scroll);
        let (r, most) = (self.bounds, self.most());
        self.scroll = (self.scroll + push(d.pos.x, r.x, r.right())).clamp(0., most);
        let lane = &mut self.lanes[d.at.0];
        let most = (lane.content - lane.list.height).max(0.);
        let list = lane.list;
        lane.scroll = (lane.scroll + push(d.pos.y, list.y, list.bottom())).clamp(0., most);
        old != (self.scroll, self.lanes[d.at.0].scroll)
    }
    /// Whether a held card is at an edge with more behind it.
    fn drifts(&self) -> bool {
        self.drag.is_some_and(|d| {
            if !d.lifted || d.keys {
                return false;
            }
            let lane = &self.lanes[d.at.0];
            let near = 32.;
            let most = (lane.content - lane.list.height).max(0.);
            let (x, y) = (d.pos.x, d.pos.y);
            (x < self.bounds.x + near && self.scroll > 0.)
                || (x > self.bounds.right() - near && self.scroll < self.most())
                || (y < lane.list.y + near && lane.scroll > 0.)
                || (y > lane.list.bottom() - near && lane.scroll < most)
        })
    }
    fn paint_card(&self, seat: Seat, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (Some(slot), r) = (self.slot(seat), self.place(seat)) else {
            return;
        };
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let round = CornerRadii::all(t.radii.lg).inner(Self::gap(ctx).min(s.s1_5));
        let held = self.drag.is_some_and(|d| d.at == seat && d.lifted);
        c.draw_elevation_shadow(r, round, if held { 3 } else { 1 }, t.mode);
        let fill = if self.hover == Some(seat) && !held {
            p.hover
        } else {
            p.surface_overlay
        };
        c.fill_rounded_rect(r, round, fill);
        let (wide, edge) = if held {
            (t.focus_width, p.accent)
        } else {
            (t.border_width(), p.border)
        };
        c.stroke_rounded_rect(r, round, wide, edge);
        if ctx.is_focus_visible(self.id) && self.cursor == seat {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset * 0.5, p.focus);
        }
        let x = r.x + s.s3;
        let mut y = r.y + s.s3;
        let room = r.width - s.s3 * 2.;
        if let Some((_, title, text)) = &slot.words {
            let parts = [(Some(title), 3, p.text), (text.as_ref(), 2, p.muted)];
            for (words, most, ink) in parts {
                let Some(words) = words else { continue };
                let (size, weight) = (words.font_size, words.weight);
                let high = font::line_height(size);
                for i in 0..words.lines.len().min(most) {
                    let line = words.line_text(i);
                    if i + 1 == most && words.lines.len() > most {
                        let row = Rect::new(x, y, room, high);
                        let rest = format!("{line}\u{2026}");
                        line_label(c, row, &rest, size, weight, ink, false);
                    } else {
                        c.draw_text(line, Point::new(x, y), size, weight, ink);
                    }
                    y += high;
                }
                y += s.s0_5;
            }
        }
        if slot.card.tags.is_empty() && slot.card.note.is_empty() {
            return;
        }
        let size = t.type_scale.label;
        let weight = FontWeight::Medium;
        let row = Rect::new(x, r.bottom() - s.s3 - font::line_height(size), room, 0.);
        let high = font::line_height(size);
        let wide = |text: &str| font::measure_text(text, size, weight).width.ceil();
        let tags = &slot.card.tags;
        // The first tag and the note share the row, however long they are.
        let more = |left: usize| {
            if left > 0 {
                format!("+{left}")
            } else {
                String::new()
            }
        };
        let first = tags.first().map_or(0., |(tag, _)| {
            let rest = wide(&more(tags.len() - 1));
            s.s3 + wide(tag) + s.s2 + if rest > 0. { s.s3 + rest } else { 0. }
        });
        let note = wide(&slot.card.note).min((room - first).max(room * 0.5));
        let end = r.right() - s.s3 - note;
        let at = Rect::new(end, row.y, note + 1., high);
        line_label(c, at, &slot.card.note, size, weight, p.muted, false);
        let end = if note > 0. { end - s.s2 } else { end };
        let mut x = x;
        for (i, (tag, color)) in tags.iter().enumerate() {
            let left = tags.len() - i - 1;
            let rest = if left > 0 {
                s.s3 + wide(&more(left))
            } else {
                0.
            };
            let room = end - x - s.s3 - rest;
            let wide = wide(tag);
            if wide > room && i > 0 {
                // Those that have no place are counted.
                let at = Point::new(x, row.y);
                c.draw_text(&more(left + 1), at, size, weight, p.muted);
                break;
            }
            let wide = wide.min(room.max(0.));
            let dot = Point::new(x + s.s1, row.y + high * 0.5);
            c.fill_circle(dot, s.s1 * 0.875, crate::data_color(t, *color));
            let place = Rect::new(x + s.s3, row.y, wide + 1., high);
            line_label(c, place, tag, size, weight, p.text, false);
            x += s.s3 + wide + s.s3;
        }
    }
    fn paint_lane(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let lane = &self.lanes[i];
        let r = lane.place;
        let round = CornerRadii::all(t.radii.lg);
        let target = self.drag.is_some_and(|d| d.lifted && d.at.0 == i);
        c.fill_rounded_rect(r, round, p.surface_sunken);
        let (wide, edge) = if target {
            (t.focus_width, p.border_strong)
        } else {
            (t.border_width(), p.border_subtle)
        };
        c.stroke_rounded_rect(r, round, wide, edge);
        let size = t.type_scale.copy;
        let count = match lane.limit {
            Some(limit) => format!("{} / {limit}", lane.cards.len()),
            None => lane.cards.len().to_string(),
        };
        let over = lane.limit.is_some_and(|l| lane.cards.len() > l);
        let weight = FontWeight::Medium;
        let wide = font::measure_text(&count, size, weight).width.ceil();
        let head = Rect::new(r.x + s.s3, r.y, r.width - s.s3 * 2., Self::head(ctx));
        let at = Rect::new(head.right() - wide, head.y, wide + 1., head.height);
        let ink = if over { p.text } else { p.muted };
        line_label(c, at, &count, size, weight, ink, false);
        let mut end = at.x - s.s2;
        if over {
            let side = s.s4;
            let sign = Rect::new(at.x - s.s1 - side, head.center().y - side * 0.5, side, side);
            draw_icon(c, sign, IconName::Warning, t.focus_width, p.warning);
            end = sign.x - s.s2;
        }
        let name = Rect::new(head.x, head.y, (end - head.x).max(0.), head.height);
        let weight = FontWeight::SemiBold;
        line_label(c, name, &lane.title, size, weight, p.text, false);
        c.push_clip(Rect::new(
            r.x,
            lane.list.y,
            r.width,
            r.bottom() - lane.list.y,
        ));
        if let Some(d) = self.drag.filter(|d| d.lifted && d.at.0 == i && !d.keys) {
            // The seat it will have.
            if let Some(slot) = lane.cards.get(d.at.1) {
                let y = lane.list.y - lane.scroll + slot.y.to;
                let seat = Rect::new(lane.list.x, y, lane.list.width, slot.height);
                let round = round.inner(Self::gap(ctx).min(s.s1_5));
                c.fill_rounded_rect(seat, round, p.selected);
            }
        }
        if lane.cards.is_empty() {
            let line = font::line_height(t.type_scale.label);
            let row = Rect::new(r.x, lane.list.y + s.s2, r.width, line + s.s2);
            let size = t.type_scale.label;
            line_label(c, row, "No cards", size, FontWeight::Regular, p.muted, true);
        }
        for j in 0..lane.cards.len() {
            if !self.flies((i, j)) {
                self.paint_card((i, j), c, ctx);
            }
        }
        c.pop_clip();
    }
    /// A card that is above the columns: in the hand, or on its way out of it.
    fn flies(&self, seat: Seat) -> bool {
        self.slot(seat).is_some_and(|s| s.x.moving())
            || self.drag.is_some_and(|d| d.lifted && d.at == seat)
    }
}
impl Widget for KanbanBoard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        let mut cards = self.lanes.iter().flat_map(|l| &l.cards);
        cards.any(|c| c.x.moving() || c.y.moving()) || self.drifts()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let n = self.lanes.len() as f32;
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            n * s.s8 * 9.
        };
        let (lane, _) = self.pitch(wide, ctx);
        let gap = Self::gap(ctx);
        let mut most = s.s8 * 3.;
        for lane_of in &self.lanes {
            let mut high = 0.;
            for slot in &lane_of.cards {
                let room = lane - gap * 2.;
                high += gap
                    + match &slot.words {
                        Some(w) if w.0 == Wrap::new((room - s.s3 * 2.).max(1.), ctx.theme) => {
                            Self::tall(slot, ctx)
                        }
                        _ => {
                            let mut copy = Slot::new(slot.card.clone());
                            Self::write(&mut copy, room, ctx);
                            copy.height
                        }
                    };
            }
            most = f32::max(most, high);
        }
        c.constrain(Size::new(wide, Self::head(ctx) + most + gap))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let reduced = ctx.theme.motion.reduced;
        let (wide, pitch) = self.pitch(r.width, ctx);
        let gap = Self::gap(ctx);
        let head = Self::head(ctx);
        let all = pitch * self.lanes.len() as f32 - ctx.theme.spacing.s3;
        self.scroll = self.scroll.clamp(0., (all - r.width).max(0.));
        (self.wide, self.gap) = (wide - gap * 2., gap);
        for (i, lane) in self.lanes.iter_mut().enumerate() {
            lane.place = Rect::new(r.x - self.scroll + i as f32 * pitch, r.y, wide, r.height);
            let mut y = 0.;
            for slot in &mut lane.cards {
                Self::write(slot, wide - gap * 2., ctx);
                (slot.x.to, slot.y.to) = (0., y);
                if std::mem::take(&mut slot.fresh) || reduced {
                    (slot.x.at, slot.y.at) = (0., y);
                }
                y += slot.height + gap;
            }
            lane.content = (y - gap).max(0.);
            lane.list = Rect::new(
                lane.place.x + gap,
                r.y + head,
                wide - gap * 2.,
                (r.height - head - gap).max(0.),
            );
            let most = (lane.content - lane.list.height).max(0.);
            lane.scroll = lane.scroll.clamp(0., most);
        }
        // Cards may have gone since the last time.
        let count = |i: usize| self.lanes.get(i).map_or(0, |l| l.cards.len());
        self.cursor.1 = self.cursor.1.min(count(self.cursor.0).saturating_sub(1));
        if count(self.cursor.0) == 0 {
            if let Some(i) = (0..self.lanes.len()).find(|i| count(*i) > 0) {
                self.cursor = (i, 0);
            }
        }
        let p = &ctx.theme.palette;
        let mut nodes = Vec::with_capacity(self.lanes.len() + 1);
        for (i, lane) in self.lanes.iter().enumerate() {
            let Some(seen) = lane.place.intersection(&r) else {
                continue;
            };
            let mut cards = Vec::new();
            for (j, slot) in lane.cards.iter().enumerate() {
                let place = self.place((i, j));
                let list = lane.list.intersection(&r).unwrap_or(Rect::ZERO);
                let Some(place) = place.intersection(&list) else {
                    continue;
                };
                let card = &slot.card;
                let mut more = card.text.clone();
                for word in card.tags.iter().map(|t| &t.0).chain([&card.note]) {
                    if !more.is_empty() && !word.is_empty() {
                        more.push_str(", ");
                    }
                    more.push_str(word);
                }
                cards.push(
                    LayoutNode::new(slot.id, "KanbanCard", WidgetRole::Text, place)
                        .with_contrast(p.text, p.surface_overlay, false)
                        .with_semantics(
                            Semantics::new(AccessRole::ListBoxOption)
                                .named(&card.title)
                                .described(more)
                                .selected(self.cursor == (i, j))
                                .with_actions(&[AccessActionKind::Press]),
                        ),
                );
            }
            let count = match lane.cards.len() {
                1 => "1 card".to_owned(),
                n => format!("{n} cards"),
            };
            let name = format!("{}, {count}", lane.title);
            nodes.push(
                LayoutNode::new(lane.node, "KanbanColumn", WidgetRole::Surface, seen)
                    .with_contrast(p.muted, p.surface_sunken, false)
                    .with_semantics(Semantics::new(AccessRole::Group).named(name))
                    .with_children(cards),
            );
        }
        if !self.said.is_empty() {
            let line = Rect::new(r.x, r.y, r.width.min(1.), r.height.min(1.));
            nodes.push(
                LayoutNode::new(self.id.derived(1), "KanbanNews", WidgetRole::Text, line)
                    .with_semantics(
                        Semantics::new(AccessRole::Status)
                            .named(&self.said)
                            .live(LivePoliteness::Assertive),
                    ),
            );
        }
        let now = self.slot(self.cursor).map(|s| s.card.title.clone());
        LayoutNode::new(self.id, "KanbanBoard", WidgetRole::Control, r)
            .with_interactive(true)
            .with_semantics(
                Semantics::new(AccessRole::ListBox)
                    .named(&self.label)
                    .with_text_value(now.unwrap_or_default()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        // Shadows and rings reach over the edge a little.
        let room = Insets::all(-(t.focus_width + t.focus_offset));
        c.push_clip(self.bounds.inset(room));
        for i in 0..self.lanes.len() {
            if self.lanes[i].place.intersection(&self.bounds).is_some() {
                self.paint_lane(i, c, ctx);
            }
        }
        for (i, lane) in self.lanes.iter().enumerate() {
            for j in 0..lane.cards.len() {
                if self.flies((i, j)) {
                    self.paint_card((i, j), c, ctx);
                }
            }
        }
        c.pop_clip();
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press) {
            let card = self.lanes.iter().flat_map(|l| &l.cards);
            if let Some(slot) = card.into_iter().find(|c| c.id == target) {
                self.opened = Some(slot.card.id.clone());
                return EventResponse::HANDLED_REPAINT;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let going = EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let inside = |p: &Point| self.bounds.contains_half_open(*p);
        match e {
            Event::Tick { dt_ms } => {
                let reduced = ctx.theme.motion.reduced;
                let mut moved = false;
                for slot in self.lanes.iter_mut().flat_map(|l| &mut l.cards) {
                    moved |= slot.x.step(*dt_ms, 0.25, reduced);
                    moved |= slot.y.step(*dt_ms, 0.25, reduced);
                }
                if self.drift(*dt_ms, ctx) {
                    moved = true;
                    if let Some(d) = self.drag {
                        self.reseat(self.over(&d));
                    }
                }
                EventResponse {
                    needs_repaint: moved,
                    request_tick: self.wants_tick(),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerMove(pos) => {
                if let Some(d) = self.drag.as_mut().filter(|d| !d.keys) {
                    if !d.lifted {
                        let start = Point::new(d.pos.x, d.pos.y);
                        if (pos.x - start.x).hypot(pos.y - start.y) < 4. {
                            return EventResponse {
                                handled: true,
                                ..EventResponse::IGNORED
                            };
                        }
                        d.lifted = true;
                    }
                    d.pos = *pos;
                    let d = *d;
                    self.reseat(self.over(&d));
                    return EventResponse {
                        cursor: Some(CursorIcon::Grabbing),
                        ..going
                    };
                }
                let old = self.hover;
                self.hover = self.hit(*pos);
                EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.map(|_| CursorIcon::Grab),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(d) = &mut self.drag {
                    // Lifted before by a long press or a key: this is the place to put it.
                    if inside(pos) {
                        (d.pos, d.keys) = (*pos, false);
                        let d = *d;
                        self.reseat(self.over(&d));
                    } else {
                        self.put_back();
                    }
                    return going;
                }
                let focused = ctx.is_focused(self.id);
                let Some(seat) = self.hit(*pos) else {
                    return EventResponse {
                        release_focus: focused && !inside(pos),
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                };
                self.lift(seat, *pos, false);
                if let Some(d) = &mut self.drag {
                    d.lifted = false;
                }
                self.said.clear();
                self.hover = Some(seat);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { pos, .. } if self.drag.is_some_and(|d| !d.keys) => {
                let outside = pos.x < 0. && pos.y < 0.;
                match self.drag {
                    Some(d) if !d.lifted => {
                        self.drag = None;
                        if !outside {
                            self.opened = self.slot(d.at).map(|s| s.card.id.clone());
                        }
                    }
                    _ if outside => self.put_back(),
                    _ => self.drop_card(),
                }
                self.hover = self.hit(*pos);
                going
            }
            Event::LongPress { pos } if self.drag.is_none() => {
                let Some(seat) = self.hit(*pos) else {
                    return EventResponse::IGNORED;
                };
                self.lift(seat, *pos, false);
                EventResponse {
                    request_focus: true,
                    ..going
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if inside(pos) => {
                let most = self.most();
                let old = self.scroll;
                self.scroll = (self.scroll + delta_x).clamp(0., most);
                let mut moved = old != self.scroll;
                let over = |l: &&mut Lane| l.place.contains_half_open(*pos);
                if let Some(lane) = self.lanes.iter_mut().find(over) {
                    let most = (lane.content - lane.list.height).max(0.);
                    let old = lane.scroll;
                    lane.scroll = (lane.scroll + delta_y).clamp(0., most);
                    moved |= old != lane.scroll;
                }
                if moved {
                    self.hover = None;
                    EventResponse::HANDLED_REPAINT
                } else {
                    EventResponse::IGNORED
                }
            }
            Event::FocusLost => {
                self.put_back();
                self.hover = None;
                going
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                match key {
                    Key::ArrowUp => self.walk(0, -1),
                    Key::ArrowDown => self.walk(0, 1),
                    Key::ArrowLeft => self.walk(-1, 0),
                    Key::ArrowRight => self.walk(1, 0),
                    Key::Home => self.walk(0, isize::MIN / 2),
                    Key::End => self.walk(0, isize::MAX / 2),
                    Key::Character(' ') if self.drag.is_some() => self.drop_card(),
                    Key::Enter if self.drag.is_some() => self.drop_card(),
                    Key::Character(' ') if self.slot(self.cursor).is_some() => {
                        self.lift(self.cursor, self.place(self.cursor).center(), true);
                    }
                    Key::Enter => {
                        self.opened = self.slot(self.cursor).map(|s| s.card.id.clone());
                    }
                    Key::Escape if self.drag.is_some() => self.put_back(),
                    _ => return EventResponse::IGNORED,
                }
                self.show();
                going
            }
            _ => EventResponse::IGNORED,
        }
    }
}
