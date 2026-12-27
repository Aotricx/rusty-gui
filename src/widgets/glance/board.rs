//! A board on which a person arranges cards: moves, resizes, puts away and brings back.
use super::{
    line::{add, arc, length, stroke, sub},
    *,
};
use crate::{
    AccessAction, AccessActionKind, AccessValue, LivePoliteness,
    animation::Animated as Moving,
    input::{CursorIcon, RouteItem, Router, marks},
    untrusted::display_text,
};
use std::{collections::VecDeque, fmt, str::FromStr};

/// A card is at least this wide in its small size, before the board takes one column less.
const LEAST: f32 = 156.;
/// A pointer that moved this far pulls, and does not only press.
const SLOP: f32 = 4.;

/// A card for a [`GlanceBoard`]: any widget with a key for the app and a name for people.
pub struct BoardCard {
    key: String,
    name: String,
    size: GlanceSize,
    shown: bool,
    widget: Box<dyn Widget>,
}
impl BoardCard {
    /// A medium card. The key stays the same for good, so that a saved arrangement finds it. Give
    /// the widget no size of its own, so that it follows the place it gets.
    #[must_use]
    pub fn new(
        key: impl Into<String>,
        name: impl Into<String>,
        widget: impl Widget + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            size: GlanceSize::Medium,
            shown: true,
            widget: Box::new(widget),
        }
    }
    /// The size it has until the person chooses another.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.size = size;
        self
    }
    /// Keeps it off the board until [`GlanceBoard::add`] brings it in.
    #[must_use]
    pub fn put_away(mut self) -> Self {
        self.shown = false;
        self
    }
}

/// A card on the board and its size, in the order of reading. Written as `medium weather` and
/// read back with [`str::parse`], so that an app can keep an arrangement as lines of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardPlace {
    /// The key of the card.
    pub key: String,
    /// The size it was given.
    pub size: GlanceSize,
}
impl fmt::Display for BoardPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let size = match self.size {
            GlanceSize::Small => "small",
            GlanceSize::Medium => "medium",
            GlanceSize::Large => "large",
        };
        write!(f, "{size} {}", self.key)
    }
}
impl FromStr for BoardPlace {
    type Err = &'static str;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (size, key) = text.split_once(' ').ok_or("a size and a key")?;
        let size = match size {
            "small" => GlanceSize::Small,
            "medium" => GlanceSize::Medium,
            "large" => GlanceSize::Large,
            _ => return Err("small, medium or large"),
        };
        Ok(Self {
            key: key.into(),
            size,
        })
    }
}

/// What a person did on a [`GlanceBoard`]. Keep [`GlanceBoard::arrangement`] after each one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BoardChange {
    /// The card with this key stands somewhere else.
    Moved(String),
    /// The card with this key has another size.
    Resized(String, GlanceSize),
    /// The card with this key came to the board.
    Added(String),
    /// The card with this key was taken off.
    Removed(String),
    /// A step was taken back, or done again.
    Undone,
}

/// The words of a [`GlanceBoard`], in English until the app sets others. `{name}` stands for a
/// card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardWords {
    /// Spoken name of the board.
    pub label: String,
    /// Shown when no card is on the board.
    pub empty: String,
    /// Stands above the cards that are put away.
    pub more: String,
    /// The button on a card that is put away.
    pub add: String,
    /// The button that takes a card off.
    pub remove: String,
    /// The corner that changes the size.
    pub size: String,
    /// The three sizes, from small to large.
    pub sizes: [String; 3],
    /// How to arrange by keyboard, for a screen reader.
    pub keys: String,
    /// A card was picked up.
    pub lifted: String,
    /// Where a card is. `{row}` and `{column}` count from one.
    pub place: String,
    /// A card has another size, `{size}`.
    pub resized: String,
    /// A card was taken off.
    pub removed: String,
    /// A card came in.
    pub added: String,
}
impl Default for BoardWords {
    fn default() -> Self {
        Self {
            label: "Cards".into(),
            empty: "No cards here".into(),
            more: "More cards".into(),
            add: "Add {name}".into(),
            remove: "Remove {name}".into(),
            size: "Size of {name}".into(),
            sizes: ["small".into(), "medium".into(), "large".into()],
            keys: "Space lifts a card and the arrow keys move it. Plus and minus change its \
                   size, Delete takes it off, Escape ends."
                .into(),
            lifted: "{name} is lifted".into(),
            place: "{name}: row {row}, column {column}".into(),
            resized: "{name} is {size}".into(),
            removed: "{name} is off the board".into(),
            added: "{name} is on the board".into(),
        }
    }
}

struct Cell {
    card: BoardCard,
    node: WidgetId,
    /// Where it belongs, in the window.
    rect: Rect,
    /// Where it is on its way there, from the corner of the board.
    at: Moving<Point>,
    seen: Moving<f32>,
    fresh: bool,
    focusable: bool,
    /// What a finger can do something with inside of it.
    controls: Vec<Rect>,
}

/// The cards on the board in their order, and the size of each.
type Order = Vec<(usize, GlanceSize)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Card(usize),
    Remove(usize),
    Corner(usize),
    /// A card that is put away. A press brings it in, a pull puts it where one wants it.
    Add(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deed {
    Move,
    Resize,
}
#[derive(Clone, Debug)]
struct Drag {
    card: usize,
    deed: Deed,
    before: Order,
    /// Where the pointer holds it, from the corner of the card.
    grab: Point,
    pos: Point,
    /// It is on its way, and not only pressed.
    lifted: bool,
    keys: bool,
}

/// Cards in three sizes on a grid that a person arranges.
///
/// The board is as wide as its place and as tall as its cards need, so it stands in a page that
/// scrolls. Leave some room around it, as the round buttons hang over the corners of the cards. Two columns fit on a phone. The cards keep their order in every width.
///
/// While it is being arranged, pull a card to another place, pull its corner to make it small,
/// medium or large, and take it off with its button. The cards that are put away stand below, and
/// a press or a pull brings one in. A finger holds a card until it lifts, which
/// also begins the arranging, and the page scrolls along at its edges. With the keyboard the
/// arrow keys go from card to card, Space lifts and drops one, plus and minus change the size,
/// Delete takes it off and Escape ends. Every step can be undone.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut board = GlanceBoard::new([
///     BoardCard::new("water", "Water", WaterDay::new(2000.)).with_size(GlanceSize::Small),
///     BoardCard::new("speed", "Speed", SpeedTrip::new(120.)).put_away(),
/// ]);
/// board.add("speed");
/// let saved: Vec<_> = board.arrangement().iter().map(ToString::to_string).collect();
/// assert_eq!(saved, ["small water", "medium speed"]);
/// assert!(board.undo());
/// assert_eq!(board.away().collect::<Vec<_>>(), [("speed", "Speed")]);
/// ```
pub struct GlanceBoard {
    id: WidgetId,
    bounds: Rect,
    /// What of the window shows the board.
    sight: Rect,
    cells: Vec<Cell>,
    order: Vec<usize>,
    columns: usize,
    cell: Size,
    gap: f32,
    /// How high the cards on the board stand, without the shelf.
    tall: f32,
    editing: bool,
    /// Whether the cards that are put away stand below while the others are arranged.
    shelf: bool,
    cursor: Option<usize>,
    hover: Option<Part>,
    pressed: Option<Part>,
    /// Where the press began.
    from: Point,
    drag: Option<Drag>,
    router: Router<usize>,
    undo: Vec<Order>,
    redo: Vec<Order>,
    changes: VecDeque<BoardChange>,
    words: BoardWords,
    said: String,
}

impl GlanceBoard {
    /// A board with these cards, in this order.
    #[must_use]
    pub fn new(cards: impl IntoIterator<Item = BoardCard>) -> Self {
        let mut board = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            sight: Rect::ZERO,
            cells: Vec::new(),
            order: Vec::new(),
            columns: 2,
            cell: Size::ZERO,
            gap: 0.,
            tall: 0.,
            editing: false,
            shelf: true,
            cursor: None,
            hover: None,
            pressed: None,
            from: Point::ZERO,
            drag: None,
            router: Router::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            changes: VecDeque::new(),
            words: BoardWords::default(),
            said: String::new(),
        };
        for card in cards {
            board.insert(card);
        }
        board
    }
    /// Gives the board one more card, behind the others or put away. A card with the same key
    /// changes its widget and name and keeps its place.
    pub fn insert(&mut self, card: BoardCard) {
        if let Some(i) = self.find(&card.key) {
            let old = &mut self.cells[i].card;
            (old.name, old.widget) = (card.name, card.widget);
            return;
        }
        if card.shown {
            self.order.push(self.cells.len());
        }
        self.cells.push(Cell {
            card,
            node: WidgetId::next(),
            rect: Rect::ZERO,
            at: Moving::new(Point::ZERO, Pace::Slow, Easing::EaseOutCubic),
            seen: Moving::new(1., Pace::Normal, Easing::EaseOutCubic),
            fresh: true,
            focusable: false,
            controls: Vec::new(),
        });
    }
    /// Sets the words, for another language.
    #[must_use]
    pub fn with_words(mut self, words: BoardWords) -> Self {
        self.words = words;
        self
    }
    /// Whether the cards that are put away stand below the others while the board is arranged.
    /// They do from the start. An app with a chooser of its own turns it off and uses
    /// [`Self::away`] and [`Self::add`].
    #[must_use]
    pub fn with_shelf(mut self, shelf: bool) -> Self {
        self.shelf = shelf;
        self
    }
    /// Begins with a saved arrangement, see [`Self::arrange`].
    #[must_use]
    pub fn with_arrangement(mut self, places: &[BoardPlace]) -> Self {
        self.arrange(places);
        self
    }
    /// The cards on the board with their sizes, in the order of reading. Save it, and give it to
    /// [`Self::arrange`] the next time.
    #[must_use]
    pub fn arrangement(&self) -> Vec<BoardPlace> {
        let place = |i: &usize| BoardPlace {
            key: self.cells[*i].card.key.clone(),
            size: self.cells[*i].card.size,
        };
        self.order.iter().map(place).collect()
    }
    /// Puts the cards as they were saved. A card that is not in the list is put away, and a key
    /// that no card has is left out. This is no step to undo.
    pub fn arrange(&mut self, places: &[BoardPlace]) {
        let mut order = Order::new();
        for place in places {
            if let Some(i) = self.find(&place.key) {
                if order.iter().all(|(k, _)| *k != i) {
                    order.push((i, place.size));
                }
            }
        }
        self.drag = None;
        self.restore(&order);
        (self.undo, self.redo) = (Vec::new(), Vec::new());
    }
    /// Key and name of every card that is not on the board, for a list to choose from.
    pub fn away(&self) -> impl Iterator<Item = (&str, &str)> {
        let cells = self.cells.iter().enumerate();
        cells
            .filter(|(i, _)| !self.order.contains(i))
            .map(|(_, c)| (c.card.key.as_str(), c.card.name.as_str()))
    }
    /// Brings a card that was put away to the end of the board. Says whether there was one.
    pub fn add(&mut self, key: &str) -> bool {
        let found = self.find(key).filter(|i| !self.order.contains(i));
        let Some(i) = found else { return false };
        let before = self.now();
        self.order.push(i);
        self.cells[i].fresh |= !self.shows_shelf();
        self.cursor = Some(i);
        self.say(i, |w| &w.added);
        self.commit(before, BoardChange::Added(key.into()));
        true
    }
    /// Takes a card off the board. It stays with the board and can come back.
    pub fn remove(&mut self, key: &str) -> bool {
        let found = self.find(key).filter(|i| self.order.contains(i));
        let Some(i) = found else { return false };
        self.let_go(false);
        let before = self.now();
        let at = self.order.iter().position(|k| *k == i).unwrap_or(0);
        self.order.remove(at);
        let next = self.order.get(at).or(self.order.last()).copied();
        self.cursor = next.or_else(|| self.shelf_cards().first().copied());
        self.cells[i].fresh |= !self.shows_shelf();
        (self.hover, self.pressed) = (None, None);
        self.router.retain(|k| *k != i);
        self.say(i, |w| &w.removed);
        self.commit(before, BoardChange::Removed(key.into()));
        true
    }
    /// Gives a card another size.
    pub fn resize(&mut self, key: &str, size: GlanceSize) -> bool {
        let found = self.find(key).filter(|i| self.order.contains(i));
        let Some(i) = found.filter(|i| self.cells[*i].card.size != size) else {
            return false;
        };
        self.let_go(false);
        let before = self.now();
        let home = self.seat_of(i, &self.order);
        self.cells[i].card.size = size;
        self.put_near(i, home, &before);
        self.commit(before, BoardChange::Resized(key.into(), size));
        self.say_size(i);
        true
    }
    /// The widget of a card, to give it new values.
    #[must_use]
    pub fn card_mut(&mut self, key: &str) -> Option<&mut Box<dyn Widget>> {
        let i = self.find(key)?;
        Some(&mut self.cells[i].card.widget)
    }
    /// Where a card stands, in the window.
    #[must_use]
    pub fn card_rect(&self, key: &str) -> Option<Rect> {
        let i = self.find(key).filter(|i| self.order.contains(i))?;
        Some(self.cells[i].rect)
    }
    /// The node of a card while the board is arranged, for example to scroll to one that was
    /// just added.
    #[must_use]
    pub fn card_id(&self, key: &str) -> Option<WidgetId> {
        self.find(key).map(|i| self.cells[i].node)
    }
    /// Whether the cards are being arranged and do not take input themselves.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing
    }
    /// Begins or ends the arranging. A finger that holds a card and the Escape key do so too.
    pub fn set_editing(&mut self, editing: bool) {
        if editing == self.editing {
            return;
        }
        self.let_go(false);
        self.editing = editing;
        for i in 0..self.cells.len() {
            self.cells[i].fresh |= !self.order.contains(&i);
        }
        self.router = Router::new();
        (self.hover, self.pressed) = (None, None);
        let here = self.cursor.filter(|i| self.order.contains(i));
        self.cursor = here.or(self.seats().first().map(|s| s.0));
        self.said.clear();
    }
    /// Takes the next thing the person did.
    pub fn take_change(&mut self) -> Option<BoardChange> {
        self.changes.pop_front()
    }
    /// Whether there is a step to take back.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// Whether there is a step to do again.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Takes the last step back.
    pub fn undo(&mut self) -> bool {
        self.let_go(false);
        let Some(order) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.now());
        self.restore(&order);
        self.changes.push_back(BoardChange::Undone);
        true
    }
    /// Does the last step that was taken back again.
    pub fn redo(&mut self) -> bool {
        self.let_go(false);
        let Some(order) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.now());
        self.restore(&order);
        self.changes.push_back(BoardChange::Undone);
        true
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.cells.iter().position(|c| c.card.key == key)
    }
    fn now(&self) -> Order {
        let with_size = |i: &usize| (*i, self.cells[*i].card.size);
        self.order.iter().map(with_size).collect()
    }
    fn restore(&mut self, order: &Order) {
        let shelf = self.shows_shelf();
        for &(i, size) in order {
            self.cells[i].card.size = size;
            // One that comes back fades in where it was, or glides there from the shelf.
            self.cells[i].fresh |= !shelf && !self.order.contains(&i);
        }
        self.order = order.iter().map(|o| o.0).collect();
        let on = &self.order;
        self.router.retain(|k| on.contains(k));
        self.cursor = self.cursor.filter(|i| on.contains(i));
        self.cursor = self.cursor.or(self.seats().first().map(|s| s.0));
        (self.hover, self.pressed) = (None, None);
    }
    fn commit(&mut self, before: Order, change: BoardChange) {
        if before != self.now() {
            self.undo.push(before);
            self.redo.clear();
            self.changes.push_back(change);
        }
    }

    // ---- places ------------------------------------------------------------

    fn span(&self, i: usize) -> (usize, usize) {
        match self.cells[i].card.size {
            GlanceSize::Small => (1, 1),
            GlanceSize::Medium => (2, 1),
            GlanceSize::Large => (2, 2),
        }
    }
    /// Each card at the first place behind the one before it: column and row, and the number of
    /// rows. A gap stays when a person puts a wide card behind a small one.
    fn pack(&self, order: &[usize], columns: usize) -> (Vec<(usize, usize)>, usize) {
        let mut taken: Vec<Vec<bool>> = Vec::new();
        let mut places = Vec::with_capacity(order.len());
        for &i in order {
            let (wide, high) = self.span(i);
            let (mut from, mut row) = places.last().map_or((0, 0), |p: &(usize, usize)| *p);
            let place = 'found: loop {
                while taken.len() < row + high {
                    taken.push(vec![false; columns]);
                }
                for column in from..=columns - wide {
                    let cells = taken[row..row + high].iter();
                    if cells.flat_map(|r| &r[column..column + wide]).all(|t| !t) {
                        break 'found (column, row);
                    }
                }
                (from, row) = (0, row + 1);
            };
            for line in &mut taken[place.1..place.1 + high] {
                line[place.0..place.0 + wide].fill(true);
            }
            places.push(place);
        }
        let used = taken.iter().rposition(|r| r.contains(&true));
        (places, used.map_or(0, |r| r + 1))
    }
    fn shows_shelf(&self) -> bool {
        self.editing && self.shelf
    }
    /// The cards below the board, while they show.
    fn shelf_cards(&self) -> Vec<usize> {
        let away = (0..self.cells.len()).filter(|i| !self.order.contains(i));
        away.filter(|_| self.shows_shelf()).collect()
    }
    /// Every card that shows, with its column and row. The shelf goes on below the board.
    fn seats(&self) -> Vec<(usize, (usize, usize))> {
        let (places, rows) = self.pack(&self.order, self.columns);
        let below = self.shelf_cards().into_iter().enumerate();
        let below = below.map(|(k, i)| (i, (k % self.columns, rows + k / self.columns)));
        let on = self.order.iter().copied().zip(places);
        on.chain(below).collect()
    }
    /// The line above the shelf and its height with the room around it.
    fn shelf_head(ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        let line = font::line_height(ctx.theme.type_scale.copy_lg);
        (line, s.s6 + line + s.s3)
    }
    fn seat_of(&self, card: usize, order: &[usize]) -> (usize, usize) {
        let (places, _) = self.pack(order, self.columns);
        let at = order.iter().position(|i| *i == card);
        at.map_or((0, 0), |at| places[at])
    }
    /// Tries every place in the order for `card` and takes the one that `far` likes best, and of
    /// equals the one that leaves most of the others where they were.
    fn try_places(
        &self,
        card: usize,
        base: &Order,
        far: impl Fn((usize, usize)) -> Option<f32>,
    ) -> Option<Vec<usize>> {
        let mut rest: Vec<_> = base.iter().map(|o| o.0).collect();
        let from = rest.iter().position(|i| *i == card);
        let from = from.unwrap_or(rest.len());
        rest.retain(|i| *i != card);
        let mut best: Option<(f32, usize, Vec<usize>)> = None;
        for at in 0..=rest.len() {
            let mut order = rest.clone();
            order.insert(at, card);
            let Some(far) = far(self.seat_of(card, &order)) else {
                continue;
            };
            let key = (far, at.abs_diff(from));
            let better = best
                .as_ref()
                .is_none_or(|b| key.0 < b.0 - 1e-4 || (key.0 < b.0 + 1e-4 && key.1 < b.1));
            if better {
                best = Some((key.0, key.1, order));
            }
        }
        best.map(|b| b.2)
    }
    /// Moves `card` as near to a column and row as it fits.
    fn put_near(&mut self, card: usize, seat: (usize, usize), base: &Order) {
        let off = |a: usize, b: usize| a.abs_diff(b) as f32;
        let far = |s: (usize, usize)| Some(off(s.0, seat.0) + off(s.1, seat.1) * 1.5);
        if let Some(order) = self.try_places(card, base, far) {
            self.order = order;
        }
    }
    fn pitch(&self) -> Size {
        Size::new(self.cell.width + self.gap, self.cell.height + self.gap)
    }
    fn grid(width: f32, ctx: &UiContext<'_>) -> (usize, Size, f32) {
        let s = ctx.theme.spacing;
        let gap = if ctx.compact { s.s3 } else { s.s4 };
        let columns = (((width + gap) / (LEAST + gap)) as usize).max(2);
        let wide = (width - gap * (columns - 1) as f32) / columns as f32;
        let high = (GlanceSize::Large.ideal_size().height - gap) * 0.5;
        (columns, Size::new(wide.max(1.), high), gap)
    }
    fn height(rows: usize, cell: Size, gap: f32) -> f32 {
        // An empty board keeps the room for its first card.
        let rows = rows.max(1) as f32;
        rows * (cell.height + gap) - gap
    }

    // ---- arranging ---------------------------------------------------------

    fn say(&mut self, card: usize, words: impl Fn(&BoardWords) -> &String) {
        let name = display_text(&self.cells[card].card.name);
        self.said = words(&self.words).replace("{name}", &name);
    }
    fn say_size(&mut self, card: usize) {
        let size = self.size_name(self.cells[card].card.size).to_owned();
        self.say(card, |w| &w.resized);
        self.said = self.said.replace("{size}", &size);
    }
    fn say_place(&mut self, card: usize) {
        let (column, row) = self.seat_of(card, &self.order);
        self.say(card, |w| &w.place);
        let number = |n: usize| (n + 1).to_string();
        self.said = self.said.replace("{row}", &number(row));
        self.said = self.said.replace("{column}", &number(column));
    }
    fn size_name(&self, size: GlanceSize) -> &str {
        &self.words.sizes[size as usize]
    }
    /// The card is drawn here now, which can be under the pointer or on its way.
    fn drawn(&self, i: usize) -> Rect {
        let cell = &self.cells[i];
        let held = |d: &&Drag| d.card == i && d.lifted && !d.keys && d.deed == Deed::Move;
        let at = match self.drag.as_ref().filter(held) {
            Some(d) => sub(d.pos, d.grab),
            None => add(self.origin(), cell.at.value()),
        };
        Rect::from_origin_size(at, cell.rect.size())
    }
    fn origin(&self) -> Point {
        Point::new(self.bounds.x, self.bounds.y)
    }
    fn lift(&mut self, card: usize, deed: Deed, pos: Point) {
        let r = self.cells[card].rect;
        self.cursor = Some(card);
        self.drag = Some(Drag {
            card,
            deed,
            before: self.now(),
            grab: match deed {
                Deed::Move => sub(pos, Point::new(r.x, r.y)),
                Deed::Resize => sub(pos, Point::new(r.right(), r.bottom())),
            },
            pos,
            lifted: false,
            keys: false,
        });
    }
    /// Lets the others make room for the card that is pulled, or gives it the size of the pull.
    fn follow(&mut self) {
        let Some(d) = self.drag.clone().filter(|d| d.lifted && !d.keys) else {
            return;
        };
        let pitch = self.pitch();
        match d.deed {
            Deed::Move => {
                let at = sub(sub(d.pos, d.grab), self.origin());
                let far = |(column, row): (usize, usize)| {
                    let x = column as f32 - at.x / pitch.width;
                    let y = row as f32 - at.y / pitch.height;
                    Some(x.hypot(y))
                };
                if let Some(order) = self.try_places(d.card, &d.before, far) {
                    self.order = order;
                }
            }
            Deed::Resize => {
                let r = self.cells[d.card].rect;
                let end = sub(d.pos, d.grab);
                let wide = (end.x - r.x + self.gap) / pitch.width;
                let high = (end.y - r.y + self.gap) / pitch.height;
                let size = match (wide > 1.5, high > 1.5) {
                    (_, true) => GlanceSize::Large,
                    (true, false) => GlanceSize::Medium,
                    (false, false) => GlanceSize::Small,
                };
                if self.cells[d.card].card.size != size {
                    let old: Vec<_> = d.before.iter().map(|o| o.0).collect();
                    let now = std::mem::replace(&mut self.cells[d.card].card.size, size);
                    // From where it stood when the pull began, so that nothing wanders.
                    let first = d.before.iter().find(|o| o.0 == d.card);
                    let first = first.map_or(now, |o| o.1);
                    self.cells[d.card].card.size = first;
                    let home = self.seat_of(d.card, &old);
                    self.cells[d.card].card.size = size;
                    self.put_near(d.card, home, &d.before);
                    self.say_size(d.card);
                }
            }
        }
    }
    /// Ends a pull. It counts when `keep` is true, and otherwise everything is as before.
    fn let_go(&mut self, keep: bool) {
        let Some(d) = self.drag.take() else { return };
        if !d.lifted {
            return;
        }
        // It glides from the pointer to its place.
        let from = if d.keys || d.deed == Deed::Resize {
            self.cells[d.card].at.value()
        } else {
            sub(sub(d.pos, d.grab), self.origin())
        };
        self.cells[d.card].at.snap_to(from);
        if !keep {
            self.restore(&d.before);
            self.cursor = Some(d.card);
            return;
        }
        let key = self.cells[d.card].card.key.clone();
        let came = d.before.iter().all(|o| o.0 != d.card);
        let change = match d.deed {
            Deed::Move if came => BoardChange::Added(key),
            Deed::Move => BoardChange::Moved(key),
            Deed::Resize => BoardChange::Resized(key, self.cells[d.card].card.size),
        };
        self.commit(d.before, change);
        match d.deed {
            Deed::Move => self.say_place(d.card),
            Deed::Resize => self.say_size(d.card),
        }
    }
    /// One size more or less, and around when a press on the corner asks for the next.
    fn grow(&mut self, card: usize, by: isize, around: bool) -> bool {
        let at = self.cells[card].card.size as usize;
        let to = match at.checked_add_signed(by).filter(|i| *i < 3) {
            Some(to) => to,
            None if around => 0,
            None => return false,
        };
        let key = self.cells[card].card.key.clone();
        self.resize(&key, GlanceSize::ALL[to])
    }
    /// A step of the keyboard from card to card, or of the lifted card.
    fn walk(&mut self, x: isize, y: isize) {
        let Some(card) = self.cursor else { return };
        let seats = self.seats();
        let Some(at) = seats.iter().position(|s| s.0 == card) else {
            return;
        };
        let (column, row) = seats[at].1;
        let way = |seat: (usize, usize)| {
            let dx = seat.0 as f32 - column as f32;
            let dy = seat.1 as f32 - row as f32;
            let (ahead, aside) = if x == 0 {
                (dy * y as f32, dx)
            } else {
                (dx * x as f32, dy)
            };
            // Beside comes before far ahead.
            (ahead > 0.).then_some(ahead + aside.abs() * 2.)
        };
        if self.drag.is_some() {
            let base = self.now();
            if let Some(order) = self.try_places(card, &base, way) {
                self.order = order;
            }
            self.say_place(card);
            return;
        }
        let others = seats.iter().filter(|s| s.0 != card);
        let near = others.filter_map(|s| Some((*s, way(s.1)?)));
        let best = near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0);
        // At the end of a row the next one begins.
        let next = at.checked_add_signed(x).and_then(|at| seats.get(at));
        let next = next.filter(|_| x != 0).copied();
        let best = best.filter(|s| x == 0 || s.1.1 == row).or(next);
        self.cursor = best.map_or(self.cursor, |s| Some(s.0));
    }
    fn hit(&self, pos: Point) -> Option<Part> {
        let parts = self.order.iter().rev().flat_map(|&i| {
            let [remove, corner] = self.handles(self.cells[i].rect);
            [
                (remove, Part::Remove(i)),
                (corner, Part::Corner(i)),
                (self.cells[i].rect, Part::Card(i)),
            ]
        });
        let shelf = self.shelf_cards().into_iter();
        let shelf = shelf.map(|i| (self.cells[i].rect, Part::Add(i)));
        parts
            .chain(shelf)
            .find(|(r, _)| r.contains_half_open(pos))
            .map(|(_, part)| part)
    }
    /// Where the button and the corner of a card take a press.
    fn handles(&self, r: Rect) -> [Rect; 2] {
        // The gap is wider with a mouse.
        let side = if self.gap < 16. { 44. } else { 32. };
        [
            Rect::new(r.x, r.y, side, side),
            Rect::new(r.right() - side, r.bottom() - side, side, side),
        ]
    }
    /// Scrolls the page along while a card is held at its edge.
    fn drift(&self, dt: f32, ctx: &UiContext<'_>) -> bool {
        let Some(d) = self.drag.as_ref().filter(|d| d.lifted && !d.keys) else {
            return false;
        };
        let edge = ctx.theme.spacing.s8 * 1.5;
        let v = self.sight;
        let before = ((v.y + edge - d.pos.y) / edge).clamp(0., 1.);
        let after = ((d.pos.y - v.bottom() + edge) / edge).clamp(0., 1.);
        let by = (after - before) * dt * 0.7;
        if by != 0. {
            crate::widgets::scrollable::ask_scroll(0., by);
        }
        by != 0.
    }
    fn at_edge(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| {
            let near = |edge: f32| (d.pos.y - edge).abs() < 48.;
            let past = d.pos.y < self.sight.y || d.pos.y > self.sight.bottom();
            d.lifted && !d.keys && (near(self.sight.y) || near(self.sight.bottom()) || past)
        })
    }
    fn child_ctx<'a>(&self, i: usize, ctx: &UiContext<'a>) -> UiContext<'a> {
        if self.editing {
            return UiContext {
                focused: None,
                ..*ctx
            };
        }
        let child = self.cells[i].card.widget.id();
        self.router.child_ctx(self.id, &i, child, ctx)
    }
    /// Gives an event to the cards, as they are when nobody arranges them.
    fn pass(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut items: Vec<_> = Vec::with_capacity(self.order.len());
        for (i, cell) in self.cells.iter_mut().enumerate() {
            if self.order.contains(&i) {
                let item = RouteItem::nested(i, cell.rect, cell.card.widget.as_mut());
                items.push(item.with_focusable(cell.focusable));
            }
        }
        // Tab goes through them as they are read.
        items.sort_by_key(|item| self.order.iter().position(|i| *i == item.key));
        self.router.route(self.id, &mut items, e, ctx)
    }
    fn tick(&mut self, e: &Event, dt: f32, ctx: &UiContext<'_>) -> EventResponse {
        let motion = &ctx.theme.motion;
        let mut result = EventResponse::IGNORED;
        for (i, _) in self.seats() {
            let child = self.child_ctx(i, ctx);
            let cell = &mut self.cells[i];
            let moves = cell.at.active() || cell.seen.active();
            cell.at.advance(dt, motion);
            cell.seen.advance(dt, motion);
            result.needs_repaint |= moves;
            if cell.card.widget.wants_tick() {
                result = result.merge(cell.card.widget.handle_event(e, &child));
            }
        }
        if self.drag.is_some() {
            self.follow();
            result.needs_repaint |= self.drift(dt, ctx);
        }
        result.request_tick = self.wants_tick();
        result
    }
    /// Everything while the cards are being arranged.
    fn arranging(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let going = EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let owns = ctx.is_focused(self.id);
        match *e {
            Event::PointerMove(pos) => {
                if e.is_leave() {
                    self.hover = None;
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                if let Some(d) = self.drag.as_mut().filter(|d| !d.keys) {
                    d.lifted |= length(sub(pos, d.pos)) >= SLOP;
                    if !d.lifted {
                        return EventResponse {
                            handled: true,
                            ..EventResponse::IGNORED
                        };
                    }
                    d.pos = pos;
                    self.follow();
                    return EventResponse {
                        cursor: Some(CursorIcon::Grabbing),
                        ..going
                    };
                }
                if let Some(Part::Add(i)) = self.pressed {
                    let from = self.from;
                    if length(sub(pos, from)) >= SLOP {
                        // It leaves the shelf and is on its way to the board.
                        self.lift(i, Deed::Move, from);
                        self.set_lifted(false);
                        self.pressed = None;
                        return self.arranging(e, ctx);
                    }
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                let old = self.hover;
                self.hover = self.hit(pos);
                let cursor = self.hover.map(|part| match part {
                    Part::Remove(_) | Part::Add(_) => CursorIcon::Pointer,
                    // A finger on the corner pulls it at once. Elsewhere it scrolls the page.
                    Part::Corner(_) if marks::finger() => CursorIcon::Grabbing,
                    _ => CursorIcon::Grab,
                });
                EventResponse {
                    needs_repaint: old != self.hover,
                    handled: self.hover.is_some(),
                    cursor,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(d) = &mut self.drag {
                    // Lifted before by a finger or a key: this is the place to put it.
                    (d.keys, d.pos) = (false, pos);
                    let r = self.cells[d.card].rect;
                    d.grab = Point::new(r.width * 0.5, r.height * 0.5);
                    self.follow();
                    return going;
                }
                let part = self.hit(pos);
                self.hover = part;
                self.pressed = part;
                self.from = pos;
                match part {
                    Some(Part::Card(i)) => self.lift(i, Deed::Move, pos),
                    Some(Part::Corner(i)) => self.lift(i, Deed::Resize, pos),
                    Some(Part::Remove(i) | Part::Add(i)) => self.cursor = Some(i),
                    None => return EventResponse::IGNORED,
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { pos, .. } => {
                let pressed = self.pressed.take();
                let away = pos.x < 0. && pos.y < 0.;
                if let Some(d) = &mut self.drag {
                    if d.keys {
                        return EventResponse::IGNORED;
                    }
                    if d.lifted {
                        self.let_go(!away);
                        self.hover = self.hit(pos);
                        return going;
                    }
                    self.drag = None;
                }
                match pressed.filter(|p| self.hit(pos) == Some(*p)) {
                    Some(Part::Remove(i)) => {
                        let key = self.cells[i].card.key.clone();
                        self.remove(&key);
                    }
                    Some(Part::Add(i)) => {
                        let key = self.cells[i].card.key.clone();
                        self.add(&key);
                    }
                    Some(Part::Corner(i)) => {
                        self.grow(i, 1, true);
                    }
                    Some(Part::Card(_)) => {}
                    None => return EventResponse::IGNORED,
                }
                going
            }
            Event::LongPress { pos } if self.drag.is_none() => {
                let Some(Part::Card(i) | Part::Corner(i) | Part::Add(i)) = self.hit(pos) else {
                    return EventResponse::IGNORED;
                };
                self.pressed = None;
                self.lift(i, Deed::Move, pos);
                self.set_lifted(false);
                EventResponse {
                    request_focus: true,
                    ..going
                }
            }
            Event::FocusLost => {
                self.let_go(false);
                (self.hover, self.pressed) = (None, None);
                going
            }
            Event::KeyDown { key, modifiers, .. } if owns => {
                if modifiers.primary() && matches!(key, Key::Character('z' | 'Z')) {
                    let done = if modifiers.shift {
                        self.redo()
                    } else {
                        self.undo()
                    };
                    return if done { going } else { EventResponse::IGNORED };
                }
                self.key(key, going)
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn set_lifted(&mut self, keys: bool) {
        if let Some(d) = &mut self.drag {
            (d.lifted, d.keys) = (true, keys);
            let card = d.card;
            self.say(card, |w| &w.lifted);
        }
    }
    fn key(&mut self, key: Key, going: EventResponse) -> EventResponse {
        let lifted = self.drag.is_some();
        let Some(card) = self.cursor else {
            if key == Key::Escape {
                self.set_editing(false);
                return going;
            }
            return EventResponse::IGNORED;
        };
        let away = !self.order.contains(&card);
        match key {
            Key::Character(' ' | '+' | '=') | Key::Enter if away => {
                let key = self.cells[card].card.key.clone();
                self.add(&key);
            }
            Key::Character('-') | Key::Delete | Key::Backspace if away => {}
            Key::ArrowUp => self.walk(0, -1),
            Key::ArrowDown => self.walk(0, 1),
            Key::ArrowLeft => self.walk(-1, 0),
            Key::ArrowRight => self.walk(1, 0),
            Key::Character(' ') | Key::Enter if lifted => self.let_go(true),
            Key::Character(' ') | Key::Enter => {
                self.lift(card, Deed::Move, self.cells[card].rect.center());
                self.set_lifted(true);
            }
            Key::Escape if lifted => {
                self.let_go(false);
                self.say_place(card);
            }
            Key::Escape => self.set_editing(false),
            _ if lifted => return EventResponse::IGNORED,
            Key::Home => self.cursor = self.seats().first().map(|s| s.0),
            Key::End => self.cursor = self.seats().last().map(|s| s.0),
            Key::Character('+' | '=') => {
                self.grow(card, 1, false);
            }
            Key::Character('-') => {
                self.grow(card, -1, false);
            }
            Key::Delete | Key::Backspace => {
                let key = self.cells[card].card.key.clone();
                self.remove(&key);
            }
            _ => return EventResponse::IGNORED,
        }
        going
    }

    // ---- painting ----------------------------------------------------------

    fn paint_cell(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (cell, r) = (&self.cells[i], self.drawn(i));
        let lifted = self.drag.as_ref().is_some_and(|d| d.card == i && d.lifted);
        if lifted {
            let round = CornerRadii::all(t.radii.xxl);
            c.draw_elevation_shadow(r, round, 3, t.mode);
        }
        let child = self.child_ctx(i, ctx);
        let away = sub(Point::new(r.x, r.y), Point::new(cell.rect.x, cell.rect.y));
        let seen = cell.seen.value().clamp(0., 1.);
        let draw = |c: &mut Canvas<'_>| {
            cell.card.widget.paint(c, &child);
            if self.editing && self.order.contains(&i) {
                self.paint_handles(i, c, ctx);
            } else if self.editing {
                self.paint_ring(i, c, ctx);
                self.paint_sign(i, Part::Add(i), c, ctx);
            }
        };
        if away == Point::ZERO && seen == 1. {
            draw(c);
        } else {
            let room = cell.rect.inflate(t.spacing.s4);
            let moved = crate::Transform2D::translate(away.x, away.y);
            c.draw_layer(room, moved, seen, draw);
        }
    }
    fn paint_handles(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.cells[i].rect;
        let round = CornerRadii::all(t.radii.xxl);
        let is = |part| self.hover == Some(part) || self.pressed == Some(part);
        let held = self.drag.as_ref().filter(|d| d.card == i && d.lifted);
        if held.is_some() {
            c.stroke_rounded_rect(r, round, t.focus_width, p.accent);
        } else {
            self.paint_ring(i, c, ctx);
        }
        // The corner of the card, drawn thick, is what one pulls.
        let far = t.radii.xxl;
        let center = Point::new(r.right() - far, r.bottom() - far);
        let quarter = std::f32::consts::FRAC_PI_2;
        let line = arc(center, far - s.s1, quarter * 1.1, quarter * 1.9);
        let pulled = held.is_some_and(|d| d.deed == Deed::Resize);
        let ink = if pulled {
            p.accent
        } else if is(Part::Corner(i)) {
            p.text
        } else {
            p.muted
        };
        stroke(c, &line, (s.s1 + t.focus_width, true), p.surface, r);
        stroke(c, &line, (s.s1, true), ink, r);
        self.paint_sign(i, Part::Remove(i), c, ctx);
    }
    fn paint_ring(&self, i: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.cursor == Some(i) && ctx.is_focus_visible(self.id) {
            let t = ctx.theme;
            let round = CornerRadii::all(t.radii.xxl);
            let (width, off) = (t.focus_width, t.focus_offset);
            c.draw_focus_ring(self.cells[i].rect, round, width, off, t.palette.focus);
        }
    }
    /// The round button in the corner that takes a card off, or brings it in.
    fn paint_sign(&self, i: usize, part: Part, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s, r) = (&t.palette, t.spacing, self.cells[i].rect);
        let half = if ctx.compact { s.s3 + s.s0_5 } else { s.s3 };
        // It hangs over the corner, so that it hides no word of the card.
        let o = Point::new(r.x + half - s.s2, r.y + half - s.s2);
        let disc = Rect::new(o.x - half, o.y - half, half * 2., half * 2.);
        let whole = CornerRadii::all(half);
        let fill = match () {
            () if self.pressed == Some(part) => p.press,
            () if self.hover == Some(part) => p.hover,
            () => p.surface_overlay,
        };
        c.draw_elevation_shadow(disc, whole, 1, t.mode);
        c.fill_rounded_rect(disc, whole, fill);
        c.stroke_rounded_rect(disc, whole, t.border_width(), p.border_strong);
        let side = s.s3 + s.s0_5;
        let sign = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
        let icon = match part {
            Part::Add(_) => IconName::Plus,
            _ => IconName::Minus,
        };
        draw_icon(c, sign, icon, t.focus_width, p.text);
    }
    /// The place of the cards on the board, without the shelf.
    fn top(&self) -> Rect {
        let r = self.bounds;
        Rect::new(r.x, r.y, r.width, self.tall.min(r.height))
    }
    fn shelf_line(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.shelf_cards().is_empty() {
            return None;
        }
        let (r, high) = (self.bounds, Self::shelf_head(ctx).0);
        let y = r.y + self.tall + ctx.theme.spacing.s6;
        Some(Rect::new(r.x, y, r.width, high))
    }
    fn paint_empty(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, r) = (&t.palette, self.top());
        let round = CornerRadii::all(t.radii.xxl);
        c.stroke_rounded_rect(r, round, t.border_width(), p.border);
        let size = t.type_scale.copy_lg;
        let line = font::line_height(size);
        let row = Rect::new(r.x, r.center().y - line * 0.5, r.width, line);
        let row = Rect::new(
            row.x + t.spacing.s4,
            row.y,
            row.width - t.spacing.s8,
            row.height,
        );
        let words = &self.words.empty;
        line_label(c, row, words, size, FontWeight::Regular, p.muted, true);
    }
    /// What a screen reader finds of a card that is put away: a button that brings it in.
    fn away_node(&self, i: usize, t: &Theme) -> LayoutNode {
        let (cell, p) = (&self.cells[i], &t.palette);
        let name = display_text(&cell.card.name);
        LayoutNode::new(cell.node, "BoardAdd", WidgetRole::Control, cell.rect)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(self.words.add.replace("{name}", &name))
                    .with_actions(&[AccessActionKind::Press]),
            )
    }
    /// What a screen reader finds of a card while the board is arranged.
    fn card_node(&self, i: usize, t: &Theme) -> LayoutNode {
        let (cell, p) = (&self.cells[i], &t.palette);
        let name = display_text(&cell.card.name).into_owned();
        let call = |words: &str| words.replace("{name}", &name);
        let [remove, corner] = self.handles(cell.rect);
        let size = cell.card.size as usize;
        LayoutNode::new(cell.node, "BoardCard", WidgetRole::Surface, cell.rect)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::ListBoxOption)
                    .named(&name)
                    .described(self.size_name(cell.card.size))
                    .selected(self.cursor == Some(i))
                    .with_actions(&[
                        AccessActionKind::Press,
                        AccessActionKind::Increment,
                        AccessActionKind::Decrement,
                    ]),
            )
            .with_children(vec![
                LayoutNode::new(
                    cell.node.derived(1),
                    "BoardRemove",
                    WidgetRole::Control,
                    remove,
                )
                .with_contrast(p.text, p.surface_overlay, false)
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(call(&self.words.remove))
                        .with_actions(&[AccessActionKind::Press]),
                ),
                LayoutNode::new(
                    cell.node.derived(2),
                    "BoardSize",
                    WidgetRole::Control,
                    corner,
                )
                .with_contrast(p.muted, p.surface, false)
                .with_semantics(
                    Semantics::new(AccessRole::Slider)
                        .named(call(&self.words.size))
                        .with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement])
                        .with_value(AccessValue::Number {
                            now: size as f64,
                            min: 0.,
                            max: 2.,
                            step: 1.,
                            text: Some(self.size_name(cell.card.size).into()),
                        }),
                ),
            ])
    }
}

/// The places inside of a card that do something when a finger rests on them.
fn controls(node: &LayoutNode, inside: bool, out: &mut Vec<Rect>) {
    let role = node.semantics.as_ref().and_then(|s| s.role);
    let group = matches!(role, None | Some(AccessRole::Group));
    if node.interactive && (inside || !group) {
        out.push(node.bounds);
    }
    for child in &node.children {
        controls(child, true, out);
    }
}

impl Widget for GlanceBoard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 22.
        };
        let (columns, cell, gap) = Self::grid(width, ctx);
        let (_, rows) = self.pack(&self.order, columns);
        let mut high = Self::height(rows, cell, gap);
        let shelf = self.shelf_cards().len().div_ceil(columns);
        if shelf > 0 {
            high += Self::shelf_head(ctx).1 + Self::height(shelf, cell, gap);
        }
        c.constrain(Size::new(width, high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let motion = &ctx.theme.motion;
        let other = r.width != self.bounds.width;
        self.bounds = r;
        self.sight = crate::overlay::visible_area().unwrap_or(r);
        (self.columns, self.cell, self.gap) = Self::grid(r.width, ctx);
        let (_, rows) = self.pack(&self.order, self.columns);
        self.tall = Self::height(rows, self.cell, self.gap);
        let pitch = self.pitch();
        let seats = self.seats();
        // The shelf begins below its line of text.
        let below = Self::shelf_head(ctx).1 + self.tall - rows as f32 * pitch.height;
        let mut nodes = Vec::with_capacity(seats.len() + 2);
        for (k, (i, (column, row))) in seats.into_iter().enumerate() {
            let on = k < self.order.len();
            let (wide, high) = if on { self.span(i) } else { (1, 1) };
            let down = if on { 0. } else { below };
            let at = Point::new(
                column as f32 * pitch.width,
                row as f32 * pitch.height + down,
            );
            let size = Size::new(
                wide as f32 * pitch.width - self.gap,
                high as f32 * pitch.height - self.gap,
            );
            let child = self.child_ctx(i, ctx);
            let cell = &mut self.cells[i];
            cell.rect = Rect::from_origin_size(add(Point::new(r.x, r.y), at), size);
            if cell.fresh || other {
                cell.at.snap_to(at);
            } else {
                cell.at.set_target(at, motion);
            }
            if std::mem::take(&mut cell.fresh) && !other {
                cell.seen.snap_to(0.);
                cell.seen.set_target(1., motion);
            }
            let node = cell.card.widget.layout(cell.rect, &child);
            cell.focusable = crate::widgets::containers::focusable(&node);
            cell.controls.clear();
            controls(&node, false, &mut cell.controls);
            nodes.push(match (self.editing, on) {
                (true, true) => self.card_node(i, ctx.theme),
                (true, false) => self.away_node(i, ctx.theme),
                _ => node,
            });
        }
        let p = &ctx.theme.palette;
        if self.order.is_empty() {
            nodes.push(
                LayoutNode::new(
                    self.id.derived(2),
                    "BoardEmpty",
                    WidgetRole::Text,
                    self.top(),
                )
                .with_contrast(p.muted, p.bg, false)
                .with_semantics(Semantics::new(AccessRole::StaticText).named(&self.words.empty)),
            );
        }
        if let Some(line) = self.shelf_line(ctx) {
            nodes.push(
                LayoutNode::new(self.id.derived(3), "BoardMore", WidgetRole::Text, line)
                    .with_contrast(p.text, p.bg, false)
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(&self.words.more)),
            );
        }
        if !self.said.is_empty() {
            let line = Rect::new(r.x, r.y, r.width.min(1.), r.height.min(1.));
            nodes.push(
                LayoutNode::new(self.id.derived(1), "BoardNews", WidgetRole::Text, line)
                    .with_semantics(
                        Semantics::new(AccessRole::Status)
                            .named(&self.said)
                            .live(LivePoliteness::Assertive),
                    ),
            );
        }
        if !self.editing {
            return LayoutNode::new(self.id, "GlanceBoard", WidgetRole::Container, r)
                .with_semantics(Semantics::new(AccessRole::Group).named(&self.words.label))
                .with_children(nodes);
        }
        let now = self.cursor.map(|i| {
            let name = self.cells[i].card.name.clone();
            if self.order.contains(&i) {
                name
            } else {
                self.words.add.replace("{name}", &name)
            }
        });
        LayoutNode::new(self.id, "GlanceBoard", WidgetRole::Control, r)
            .with_interactive(true)
            .with_semantics(
                Semantics::new(AccessRole::ListBox)
                    .named(&self.words.label)
                    .described(&self.words.keys)
                    .with_text_value(now.unwrap_or_default()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.order.is_empty() {
            self.paint_empty(c, ctx);
        }
        if let Some(line) = self.shelf_line(ctx) {
            let (p, size) = (&ctx.theme.palette, ctx.theme.type_scale.copy_lg);
            let words = &self.words.more;
            line_label(c, line, words, size, FontWeight::SemiBold, p.text, false);
        }
        let seats = self.seats();
        let held = self.drag.as_ref().filter(|d| d.lifted).map(|d| d.card);
        if let Some(i) = held {
            // The place it will have.
            let round = CornerRadii::all(ctx.theme.radii.xxl);
            c.fill_rounded_rect(self.cells[i].rect, round, ctx.theme.palette.selected);
        }
        let moves = |i: &usize| self.cells[*i].at.active();
        for on_top in [false, true] {
            for (i, _) in &seats {
                let i = *i;
                if Some(i) != held && moves(&i) == on_top {
                    self.paint_cell(i, c, ctx);
                }
            }
        }
        if let Some(i) = held {
            self.paint_cell(i, c, ctx);
        }
    }
    fn wants_tick(&self) -> bool {
        let moves = |i: &usize| {
            let cell = &self.cells[*i];
            cell.at.active() || cell.seen.active() || cell.card.widget.wants_tick()
        };
        self.at_edge() || self.seats().iter().any(|s| moves(&s.0))
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let own = |i: &usize| self.cells[*i].at.active() || self.cells[*i].seen.active();
        let seats = self.seats();
        if self.at_edge() || seats.iter().any(|s| own(&s.0)) {
            return None;
        }
        let waiting = seats.iter().map(|s| &self.cells[s.0].card.widget);
        let mut least: Option<f32> = None;
        for widget in waiting.filter(|w| w.wants_tick()) {
            // One that wants every frame decides for all.
            let every = widget.tick_interval_ms()?;
            least = Some(least.map_or(every, |l| l.min(every)));
        }
        least
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let i = *self.router.focused()?;
        let widget = &self.cells.get(i)?.card.widget;
        widget.ime_cursor_rect(&self.child_ctx(i, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !self.editing {
            for i in self.order.clone() {
                let child = self.child_ctx(i, ctx);
                let widget = &mut self.cells[i].card.widget;
                let response = widget.handle_accessibility_action(target, action, &child);
                if crate::widgets::claimed(&response) {
                    if response.request_focus {
                        self.router.set_focused(Some(i));
                    }
                    return response;
                }
            }
            return EventResponse::IGNORED;
        }
        let step = match action {
            AccessAction::Increment => 1,
            AccessAction::Decrement => -1,
            _ => 0,
        };
        let press = matches!(action, AccessAction::Press);
        for i in self.shelf_cards() {
            if press && target == self.cells[i].node {
                let key = self.cells[i].card.key.clone();
                self.add(&key);
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        for i in self.order.clone() {
            let node = self.cells[i].node;
            if target == node.derived(1) && press {
                let key = self.cells[i].card.key.clone();
                self.remove(&key);
            } else if target == node.derived(2) && step != 0 {
                self.grow(i, step, false);
            } else if target == node && (press || step != 0) {
                self.let_go(false);
                self.cursor = Some(i);
                let before = self.now();
                let at = self.order.iter().position(|k| *k == i).unwrap_or(0);
                let to = at.checked_add_signed(step).filter(|n| *n < before.len());
                if let Some(to) = to.filter(|to| *to != at) {
                    self.order.swap(at, to);
                    let key = self.cells[i].card.key.clone();
                    self.commit(before, BoardChange::Moved(key));
                    self.say_place(i);
                }
            } else {
                continue;
            }
            return EventResponse {
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            return self.tick(e, dt_ms, ctx);
        }
        if self.editing {
            return self.arranging(e, ctx);
        }
        let response = self.pass(e, ctx);
        if let Event::LongPress { pos } = *e {
            let card = match self.hit(pos) {
                Some(Part::Card(i) | Part::Corner(i) | Part::Remove(i)) => i,
                _ => return response,
            };
            let on_control = |r: &Rect| r.contains_half_open(pos);
            if response.handled || self.cells[card].controls.iter().any(on_control) {
                return response;
            }
            // A finger that rests on a card lifts it, and the arranging begins.
            self.pass(&Event::FocusLost, ctx);
            self.set_editing(true);
            self.lift(card, Deed::Move, pos);
            self.set_lifted(false);
            return EventResponse {
                request_focus: true,
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        response
    }
}
