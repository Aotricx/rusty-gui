//! What was deleted from the files and the notes, for as many days as the owner chose.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

const KEPT: [i64; 4] = [7, 30, 90, 365];

/// Something that was deleted at once: a file, a folder with all inside, or a note.
pub struct Gone {
    id: u64,
    what: What,
    at: At,
    by: usize,
}
enum What {
    /// The one that was chosen, then what lay in it.
    Files(Vec<Entry>),
    Note(Box<Note>),
}
impl Gone {
    fn name(&self) -> &str {
        match &self.what {
            What::Files(all) => all.first().map_or("", |f| &f.name),
            What::Note(note) => &note.title,
        }
    }
    fn bytes(&self) -> u64 {
        match &self.what {
            What::Files(all) => all.iter().map(|f| f.bytes).sum(),
            What::Note(_) => 0,
        }
    }
    fn icon(&self) -> IconName {
        match &self.what {
            What::Files(all) if all.first().is_some_and(|f| f.what == Stored::Folder) => {
                IconName::Folder
            }
            What::Files(_) => IconName::File,
            What::Note(_) => IconName::Note,
        }
    }
    /// How many days it stays from today.
    fn left(&self, keep: i64) -> i64 {
        self.at.day() + keep - today()
    }
    fn words(&self, data: &Data) -> String {
        let who = data.person(self.by).name;
        let when = day_name(self.at.day());
        match &self.what {
            What::Files(all) if all.len() > 1 => {
                format!("{who}, {when}, with {} inside", all.len() - 1)
            }
            _ => format!("{who}, {when}"),
        }
    }
}
#[derive(Default)]
pub struct Bin {
    items: Vec<Gone>,
    keep: i64,
}
pub fn sample(data: &mut Data) {
    let file = |id, name: &str, what, bytes| Entry {
        id,
        parent: None,
        name: name.into(),
        what,
        bytes,
        changed: at(-60, 9, 0),
        by: ME,
    };
    let inside = |entry: Entry| Entry {
        parent: Some(460),
        ..entry
    };
    data.trash.keep = 30;
    data.trash.items = vec![
        Gone {
            id: 90_001,
            what: What::Files(vec![file(
                463,
                "Floor plan, first idea.pdf",
                Stored::Pdf,
                640_000,
            )]),
            at: at(-5, 16, 20),
            by: 2,
        },
        Gone {
            id: 90_002,
            what: What::Files(vec![
                file(460, "Last year", Stored::Folder, 0),
                inside(file(461, "Poster.png", Stored::Picture(3), 1_900_000)),
                inside(file(462, "Budget.txt", Stored::Other, 4_200)),
            ]),
            at: at(-29, 11, 5),
            by: 4,
        },
    ];
}

impl Data {
    pub fn trash_count(&self) -> usize {
        self.trash.items.len()
    }
    /// Puts what was deleted into the trash. Undo takes it out again.
    fn throw(&mut self, what: What) -> u64 {
        let id = self.id();
        self.trash.items.push(Gone {
            id,
            what,
            at: now(),
            by: ME,
        });
        self.undoable(move |data| {
            data.bring_back(id);
        })
    }
    /// The first of the files is the one that was chosen.
    pub(super) fn throw_files(&mut self, files: Vec<Entry>) -> u64 {
        self.throw(What::Files(files))
    }
    pub(super) fn throw_note(&mut self, note: Note) -> u64 {
        self.throw(What::Note(Box::new(note)))
    }
    /// Back to where it was, or to the top if that folder is gone. Returns the name of the place.
    fn bring_back(&mut self, id: u64) -> Option<String> {
        let i = self.trash.items.iter().position(|g| g.id == id)?;
        let place = match self.trash.items.remove(i).what {
            What::Note(note) => {
                let folder = note.folder.to_owned();
                self.notes.push(*note);
                folder
            }
            What::Files(mut all) => {
                let first = all.first_mut()?;
                let above = first.parent.and_then(|id| self.file(id));
                let place = above.map_or("Files".to_owned(), |f| f.name.clone());
                first.parent = above.map(|f| f.id);
                // Another one may have taken the name since.
                let taken = |name: &str| {
                    let mut beside = self.files.iter().filter(|f| f.parent == first.parent);
                    beside.any(|f| f.name.eq_ignore_ascii_case(name))
                };
                let whole = first.name.clone();
                let dot = whole.rfind('.').filter(|i| *i > 0).unwrap_or(whole.len());
                let (stem, end) = whole.split_at(dot);
                let free = (2..).map(|n| format!("{stem} ({n}){end}"));
                if let Some(name) = std::iter::once(whole.clone())
                    .chain(free)
                    .find(|name| !taken(name))
                {
                    first.name = name;
                }
                self.files.extend(all);
                place
            }
        };
        self.changed();
        Some(place)
    }
    /// How many would go at once if things were kept for so long.
    fn too_old(&self, keep: i64) -> usize {
        let items = self.trash.items.iter();
        items.filter(|g| g.left(keep) <= 0).count()
    }
    fn keep_trash(&mut self, keep: i64) {
        self.trash.keep = keep;
        self.trash.items.retain(|g| g.left(keep) > 0);
        self.changed();
    }
    fn destroy(&mut self, id: Option<u64>) {
        self.trash.items.retain(|g| id.is_some_and(|id| id != g.id));
        self.changed();
    }
}

/// What a person is asked before something is gone for good.
enum Asked {
    One(u64),
    All,
    Keep(i64),
}
pub struct Trash {
    desk: Desk,
    columns: Shared<PageColumns>,
    keep: Shared<PickList>,
    empty: Shared<Button>,
    body: Slot,
    rows: Vec<(u64, Shared<Button>, Shared<IconButton>)>,
    asked: Option<Asked>,
}
impl Trash {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let content = Scrollable::new(page(body.clone(), 720.));
        let columns = beyond(PageColumn::new("Trash", content));
        let names = KEPT.map(|days| format!("{days} days"));
        let trash = Self {
            desk,
            columns: columns.clone(),
            keep: shared(PickList::new(names)),
            empty: shared(Button::new("Empty the trash").with_variant(ButtonVariant::Danger)),
            body,
            rows: vec![],
            asked: None,
        };
        (trash, columns)
    }
    fn ask(&mut self, asked: Asked, title: String, words: &str, action: &str) {
        let dialog = Dialog::new(title).with_body(words);
        let dialog = dialog.with_actions("Cancel", action).with_danger();
        self.desk.ask("trash", dialog);
        self.asked = Some(asked);
    }
    fn answered(&mut self, asked: Asked) {
        let mut data = self.desk.store.borrow_mut();
        match asked {
            Asked::One(id) => data.destroy(Some(id)),
            Asked::All => data.destroy(None),
            Asked::Keep(days) => data.keep_trash(days),
        }
        self.desk.say("Deleted for good", None);
    }
}
fn things(n: usize) -> String {
    match n {
        1 => "1 item".into(),
        n => format!("{n} items"),
    }
}
impl Screen for Trash {
    fn deep(&self) -> bool {
        true
    }
    fn refresh(&mut self) {
        let s = space();
        let data = self.desk.store.borrow();
        let keep = data.trash.keep;
        let place = KEPT.iter().position(|days| *days == keep);
        self.keep.borrow_mut().set_selected(place.unwrap_or(1));
        let kept = FormRow::new("Keep for", self.keep.clone())
            .with_description("After that, deleted files and notes are gone for good.");
        let mut body = Column::new().with_gap(s.s4).push_sized(kept, rest());
        self.rows.clear();
        let mut items: Vec<_> = data.trash.items.iter().collect();
        items.sort_by_key(|g| std::cmp::Reverse((g.at, g.id)));
        if items.is_empty() {
            let words = EmptyState::new("The trash is empty", "Deleted files and notes come here.");
            body = body.push(Rule::horizontal()).push_sized(words, rest());
        }
        for gone in items {
            let name = gone.name();
            let restore = Button::new("Restore").with_variant(ButtonVariant::Secondary);
            let restore = shared(restore);
            let remove = IconButton::new(IconName::Trash, format!("Delete {name} for good"));
            let remove = shared(remove.with_variant(IconButtonVariant::Ghost));
            let left = gone.left(keep);
            let (left, tone) = match left {
                ..=1 => ("Last day".to_owned(), Tone::Danger),
                2..=7 => (format!("{left} days left"), Tone::Warning),
                _ => (format!("{left} days left"), Tone::Neutral),
            };
            let mut detail = left;
            if gone.bytes() > 0 {
                detail = format!("{detail}, {}", size(gone.bytes()));
            }
            let words = Column::new()
                .with_gap(s.s0_5)
                .push(Text::new(name).weight(FontWeight::SemiBold))
                .push(Text::new(gone.words(&data)).tone(Tone::Neutral))
                .push(Text::new(detail).tone(tone));
            let row = Row::new()
                .with_gap(s.s3)
                .with_align(Alignment::Center)
                .push(Icon::new(gone.icon()))
                .push_sized(words, rest())
                .push(restore.clone())
                .push(remove.clone());
            body = body.push(Rule::horizontal()).push_sized(row, rest());
            self.rows.push((gone.id, restore, remove));
        }
        if !self.rows.is_empty() {
            body = body.push(Rule::horizontal()).push(self.empty.clone());
        }
        put(&self.body, body);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if let Some(answer) = root.take_answer("trash") {
            let asked = self.asked.take();
            match asked.filter(|_| answer == DialogResult::Confirmed) {
                Some(asked) => self.answered(asked),
                // The list says again what is true.
                None => self.desk.store.borrow_mut().changed(),
            }
            return;
        }
        let chosen = self.keep.borrow_mut().take_changed();
        if let Some(&days) = chosen.and_then(|i| KEPT.get(i)) {
            let gone = self.desk.store.borrow().too_old(days);
            if gone == 0 {
                self.desk.store.borrow_mut().keep_trash(days);
                return self.desk.say(format!("Kept for {days} days"), None);
            }
            let title = format!("Keep for {days} days?");
            let words = format!("{} in the trash would be gone for good now.", things(gone));
            return self.ask(Asked::Keep(days), title, &words, "Delete older ones");
        }
        if self.empty.borrow_mut().was_clicked() {
            let all = self.desk.store.borrow().trash_count();
            let title = format!("Delete {} for good?", things(all));
            let words = "Nobody can bring them back after that.";
            return self.ask(Asked::All, title, words, "Delete all for good");
        }
        let restored = |row: &&(u64, Shared<Button>, _)| row.1.borrow_mut().was_clicked();
        if let Some(id) = self.rows.iter().find(restored).map(|row| row.0) {
            let mut data = self.desk.store.borrow_mut();
            let bytes = data.trash.items.iter().find(|g| g.id == id);
            if !data.can_store(bytes.map_or(0, Gone::bytes)) {
                self.desk.trouble("Not enough storage to bring this back.");
                return self.desk.go(Target::Page("storage", 0));
            }
            if let Some(place) = data.bring_back(id) {
                self.desk.say(format!("Back in {place}"), None);
            }
            return;
        }
        let removed = |row: &&(u64, _, Shared<IconButton>)| row.2.borrow_mut().was_clicked();
        if let Some(id) = self.rows.iter().find(removed).map(|row| row.0) {
            let data = self.desk.store.borrow();
            let gone = data.trash.items.iter().find(|g| g.id == id);
            let title = gone.map(|g| format!("Delete {} for good?", g.name()));
            drop(data);
            if let Some(title) = title {
                let words = "Nobody can bring it back after that.";
                self.ask(Asked::One(id), title, words, "Delete for good");
            }
        }
    }
}
