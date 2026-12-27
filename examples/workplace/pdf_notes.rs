//! All notes in a document, to search in, to narrow to some people and to go to.
use super::parts::*;
use rusty_gui::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// The people whose notes are not shown, neither in the list nor on the pages.
pub type Hidden = BTreeSet<String>;

fn author(mark: &PdfMark) -> &str {
    mark.author.as_deref().unwrap_or("Unknown")
}
/// The notes to draw on the pages.
pub fn shown(notes: &[PdfMark], hidden: &Hidden) -> Vec<PdfMark> {
    let seen = notes.iter().filter(|m| !hidden.contains(author(m)));
    seen.cloned().collect()
}
fn amount(n: usize) -> String {
    if n == 1 {
        "1 note".into()
    } else {
        format!("{n} notes")
    }
}
/// A selection over two pages is one note with two marks.
fn single(notes: &[PdfMark]) -> Vec<&PdfMark> {
    let mut seen = BTreeSet::new();
    let mut notes: Vec<_> = notes.iter().filter(|m| seen.insert(m.key)).collect();
    notes.sort_by_key(|m| m.page);
    notes
}

pub struct PdfNotes {
    find: Shared<SearchField>,
    people: Vec<(String, Shared<Checkbox>)>,
    list: Shared<List>,
    order: Vec<u64>,
    body: Slot,
    below: Slot,
    all: Shared<Button>,
}

impl PdfNotes {
    pub fn open(root: &mut Root, notes: &[PdfMark], hidden: &Hidden, me: &str) -> Self {
        let mut authors: BTreeMap<&str, usize> = BTreeMap::new();
        for mark in single(notes) {
            *authors.entry(author(mark)).or_default() += 1;
        }
        // A person always sees the own notes.
        let others = authors.into_iter().filter(|(name, _)| *name != me);
        let person = |(name, n): (&str, usize)| {
            let shown = Checkbox::new(format!("{name}, {}", amount(n)));
            let shown = shown.with_checked(!hidden.contains(name));
            (name.to_owned(), shared(shown))
        };
        let mut panel = Self {
            find: shared(
                SearchField::new()
                    .with_label("Find in the notes")
                    .with_placeholder("Words, names or pages"),
            ),
            people: others.map(person).collect(),
            list: shared(
                List::new(vec![])
                    .with_label("Notes in this document")
                    .with_variant(ListVariant::Inset),
            ),
            order: vec![],
            body: slot(Space::fill()),
            below: slot(Space::fixed(0., 0.)),
            all: shared(Button::new("Show all")),
        };
        panel.refresh(notes, hidden, me);
        let s = space();
        let mut people = Column::new().with_gap(s.s1);
        for (_, shown) in &panel.people {
            people = people.push_sized(shown.clone(), rest());
        }
        let page = Column::new()
            .with_gap(s.s3)
            .push_sized(panel.find.clone(), rest())
            .push_sized(people, rest())
            .push_sized(panel.body.clone(), Sizing::fill())
            .push_sized(panel.below.clone(), rest());
        let first = if notes.is_empty() {
            panel.find.id()
        } else {
            panel.list.id()
        };
        let dialog = Dialog::new("Notes in this document")
            .with_size(DialogSize::Md)
            .with_body_height(s.s8 * 14.)
            .with_content(page, Some(first));
        root.show("pdf-notes", dialog);
        panel
    }

    fn refresh(&mut self, notes: &[PdfMark], hidden: &Hidden, me: &str) {
        let notes = single(notes);
        let query = self.find.borrow().value().trim().to_lowercase();
        let left_out = notes.iter().filter(|m| hidden.contains(author(m))).count();
        let found: Vec<_> = notes
            .iter()
            .filter(|m| !hidden.contains(author(m)))
            .filter(|m| {
                let page = format!("page {}", m.page + 1);
                let all = format!("{}\n{}\n{page}", m.label, author(m)).to_lowercase();
                all.contains(&query)
            })
            .collect();
        self.order = found.iter().map(|m| m.key).collect();
        let row = |m: &&&PdfMark| {
            let who = if author(m) == me { "You" } else { author(m) };
            ListRowItem::new(m.key.to_string(), m.label.as_str())
                .with_description(who)
                .with_meta(format!("Page {}", m.page + 1))
        };
        self.list
            .borrow_mut()
            .set_items(found.iter().map(row).collect());
        if !found.is_empty() {
            put(&self.body, self.list.clone());
        } else if notes.is_empty() {
            let hint = "Select words in the document and choose Mark.";
            put(&self.body, EmptyState::new("No notes yet", hint));
        } else if query.is_empty() {
            let hint = "The notes in this document are by people you have hidden.";
            put(&self.body, EmptyState::new("Nothing to show", hint));
        } else {
            let hint = "Try another word, a name or a page.";
            put(&self.body, EmptyState::new("No matching notes", hint));
        }
        if left_out == 0 {
            put(&self.below, Space::fixed(0., 0.));
        } else {
            let words = Text::new(format!("{} hidden", amount(left_out))).tone(Tone::Neutral);
            let row = Row::new()
                .with_gap(space().s3)
                .with_align(Alignment::Center)
                .push_sized(words, rest())
                .push(self.all.clone());
            put(&self.below, row);
        }
    }

    /// Takes the changes of the choice of people, and the key of a note to go to.
    pub fn react(
        panel: &mut Option<Self>,
        root: &mut Root,
        notes: &[PdfMark],
        hidden: &mut Hidden,
        me: &str,
    ) -> Option<u64> {
        let open = panel.as_mut()?;
        if root.take_answer("pdf-notes").is_some() || !root.is_dialog_open() {
            *panel = None;
            return None;
        }
        let was = hidden.clone();
        if open.all.borrow_mut().was_clicked() {
            hidden.clear();
            for (_, shown) in &open.people {
                shown.borrow_mut().set_checked(true);
            }
        }
        for (name, shown) in &open.people {
            if shown.borrow().is_checked() {
                hidden.remove(name);
            } else {
                hidden.insert(name.clone());
            }
        }
        if open.find.borrow_mut().take_changed() || was != *hidden {
            open.refresh(notes, hidden, me);
            root.repaint();
        }
        let chosen = open.list.borrow_mut().was_activated();
        let at = open.list.borrow().selected_index().filter(|_| chosen)?;
        let key = open.order.get(at).copied()?;
        root.close_dialog();
        Some(key)
    }
}
