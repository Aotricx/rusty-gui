//! What all screens share: how they ask the frame for something, and a few arrangements.
use super::data::{Attached, Entry, ME, Store, Stored, Target, now};
use rusty_gui::prelude::*;
use std::{cell::RefCell, rc::Rc};

pub type Root = WindowRoot<ToastStack<Responsive>>;

/// Something a screen wants from the frame around it.
pub enum Wish {
    Go(Target),
    /// Back from a page to where the person came from.
    Back,
    /// A short message, with what "Undo" takes back.
    Say(String, Option<u64>),
    Trouble(String),
    Ask(&'static str, Box<Dialog>),
    /// Shows one of these files over the page.
    Preview(Vec<Attached>, usize),
    Close,
}
/// Handed to every screen.
#[derive(Clone)]
pub struct Desk {
    pub store: Store,
    wishes: Rc<RefCell<Vec<Wish>>>,
}
impl Desk {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            wishes: Rc::default(),
        }
    }
    pub fn wish(&self, wish: Wish) {
        self.wishes.borrow_mut().push(wish);
    }
    pub fn go(&self, target: Target) {
        self.wish(Wish::Go(target));
    }
    pub fn back(&self) {
        self.wish(Wish::Back);
    }
    /// A preview stands over the page. Saving makes a separate copy in Files.
    pub fn attachment(&self, event: AttachmentEvent, files: &[Attached]) {
        let (name, save) = match event {
            AttachmentEvent::Preview(name) => (name, false),
            AttachmentEvent::Save(name) => (name, true),
            _ => return,
        };
        let Some(at) = files.iter().position(|f| f.name == name) else {
            return;
        };
        if !save {
            return self.wish(Wish::Preview(files.to_vec(), at));
        }
        let known = self
            .store
            .borrow()
            .files
            .iter()
            .find_map(|f| (f.name == name && f.what != Stored::Folder).then(|| f.what.clone()));
        self.keep(&name, known.unwrap_or(Stored::Other), files[at].bytes);
    }
    /// Puts a new file into Files, beside one that has the same name.
    pub fn keep(&self, name: &str, what: Stored, bytes: u64) {
        let mut data = self.store.borrow_mut();
        if !data.can_store(bytes) {
            self.trouble("Free up storage before saving this file.");
            self.go(Target::Page("storage", 0));
            return;
        }
        let (base, extension) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
        let mut copy = name.to_owned();
        let mut n = 2;
        while data.files.iter().any(|f| f.name == copy) {
            copy = format!("{base} ({n}){extension}");
            n += 1;
        }
        let id = data.id();
        data.files.push(Entry {
            id,
            name: copy.clone(),
            parent: None,
            what,
            bytes,
            changed: now(),
            by: ME,
        });
        let undo = data.undoable(move |data| data.files.retain(|file| file.id != id));
        self.say(format!("{copy} saved to Files"), Some(undo));
    }
    pub fn say(&self, words: impl Into<String>, undo: Option<u64>) {
        self.wish(Wish::Say(words.into(), undo));
    }
    pub fn trouble(&self, words: impl Into<String>) {
        self.wish(Wish::Trouble(words.into()));
    }
    pub fn ask(&self, name: &'static str, dialog: Dialog) {
        self.wish(Wish::Ask(name, Box::new(dialog)));
    }
    pub fn close(&self) {
        self.wish(Wish::Close);
    }
    pub fn take(&self) -> Vec<Wish> {
        std::mem::take(&mut *self.wishes.borrow_mut())
    }
}

/// The first answer of the server, however long it takes.
pub fn advance_start(desk: &Desk, root: &mut Root, event: &Event) {
    let mut data = desk.store.borrow_mut();
    if !data.is_starting() {
        return;
    }
    if let Event::Tick { dt_ms } = event {
        data.starting -= dt_ms;
        if !data.is_starting() {
            data.changed();
            root.repaint();
            return;
        }
    }
    root.request_tick();
}
/// Rows that are still on their way, with a face or without.
pub fn coming(rows: usize, face: bool) -> impl Widget + 'static {
    let s = space();
    let mut all = Column::new().with_gap(s.s4);
    for _ in 0..rows {
        let mut row = Row::new().with_gap(s.s3);
        if face {
            row = row.push_sized(Skeleton::new(), Sizing::fixed(s.s8, s.s8));
        }
        all = all.push_sized(row.push_sized(SkeletonText::new(2), rest()), rest());
    }
    all
}

/// A screen keeps handles to its widgets and asks them after each event what happened.
pub trait Screen {
    fn react(&mut self, root: &mut Root, event: &Event);
    /// The data changed.
    fn refresh(&mut self);
    /// A place in the screen is asked for.
    fn open(&mut self, _target: &Target) {}
    /// Whether a phone shows something of its own down here, so the bar with the places goes.
    fn deep(&self) -> bool {
        false
    }
    /// Whether something is still loading in the background.
    fn busy(&self) -> bool {
        false
    }
}

/// A part whose content is made anew.
pub type Slot = Shared<Box<dyn Widget>>;
pub fn slot(widget: impl Widget + 'static) -> Slot {
    shared(Box::new(widget) as Box<dyn Widget>)
}
pub fn put(slot: &Slot, widget: impl Widget + 'static) {
    *slot.borrow_mut() = Box::new(widget);
}

/// A page of [`Target::Page`]: its arrow, and the back gesture of a phone, lead to where the
/// person came from. Ask [`went_back`] in `react`. The title and more columns begin at index 1.
pub fn beyond(column: PageColumn) -> Shared<PageColumns> {
    // Never fits beside another one, so the arrow is always there.
    let origin = PageColumn::new("", Space::fixed(0., 0.)).with_width(f32::MAX, f32::MAX, f32::MAX);
    let mut columns = PageColumns::new().column(origin).column(column);
    columns.show(1);
    shared(columns)
}
/// Goes back when the person asked for it.
pub fn went_back(columns: &Shared<PageColumns>, desk: &Desk) -> bool {
    let back = columns.borrow_mut().take_change() == Some(0);
    if back {
        columns.borrow_mut().show(1);
        desk.back();
    }
    back
}

/// The distances of the theme, which both themes share.
pub fn space() -> Spacing {
    Theme::default_dark().spacing
}
/// Room around a page, and lines no longer than a person likes to read.
pub fn page(content: impl Widget + 'static, widest: f32) -> Container<Column> {
    let s = space();
    Container::new(Column::new().push_sized(content, Sizing::fill()))
        .with_padding(Insets::symmetric(s.s5, s.s4))
        .with_max_width(widest)
        .with_fill()
}
pub fn padded(content: impl Widget + 'static, x: f32, y: f32) -> Container<Box<dyn Widget>> {
    let content: Box<dyn Widget> = Box::new(content);
    Container::new(content)
        .with_padding(Insets::symmetric(x, y))
        .with_fill()
}
pub fn wide(width: Length) -> Sizing {
    Sizing::shrink().with_width(width)
}
/// The one button that matters most on a screen.
pub fn main_button(name: &str) -> Shared<Button> {
    shared(Button::new(name).with_variant(ButtonVariant::Primary))
}
/// Takes what is left of a row and is as high as it needs.
pub fn rest() -> Sizing {
    wide(Length::Fill)
}
