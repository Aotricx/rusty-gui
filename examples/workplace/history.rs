//! Compare an earlier text with the one in use. Restoring appends a revision.
use super::{data::*, parts::*};
use rusty_gui::{
    DiffView,
    diff::{DiffModel, DiffOptions},
    prelude::*,
};
use std::{borrow::Cow, collections::BTreeMap};

#[derive(Clone)]
struct FileCopy {
    at: At,
    by: usize,
    words: Cow<'static, str>,
    bytes: u64,
}

#[derive(Default)]
pub struct Versions(BTreeMap<u64, Vec<FileCopy>>);

pub fn sample(data: &mut Data) {
    let mut add = |id, at, by, words: &'static str| {
        data.versions.0.entry(id).or_default().push(FileCopy {
            at,
            by,
            words: words.into(),
            bytes: words.len() as u64,
        });
    };
    add(
        431,
        at(-10, 10, 0),
        1,
        "# The sea\n\nAn exhibition about life at sea opens in June.\n",
    );
    add(
        431,
        at(-6, 14, 15),
        4,
        "# The sea in twelve rooms\n\nFrom 26 June the old customs house shows maps, a harbour bell and a model ship.\n\nTickets are available at the door.\n",
    );
    add(
        406,
        at(-100, 11, 30),
        2,
        "# House rules\n\n- Switch off the lights\n- Food stays in the kitchen\n",
    );
}

struct Texts<'a> {
    name: &'a str,
    current: (At, usize, &'a str),
    older: Vec<(At, usize, &'a str)>,
}

impl Data {
    fn texts(&self, id: u64) -> Option<Texts<'_>> {
        if let Some(note) = self.note(id) {
            return Some(Texts {
                name: &note.title,
                current: (note.changed, note.by, &note.source),
                older: note
                    .versions
                    .iter()
                    .rev()
                    .map(|(at, who, s)| (*at, *who, s.as_str()))
                    .collect(),
            });
        }
        let file = self.file(id)?;
        let Stored::Words(words) = &file.what else {
            return None;
        };
        Some(Texts {
            name: &file.name,
            current: (file.changed, file.by, words),
            older: self
                .versions
                .0
                .get(&id)
                .into_iter()
                .flatten()
                .rev()
                .map(|v| (v.at, v.by, &*v.words))
                .collect(),
        })
    }
    /// A deliberate replacement always gets its own copy, even in the same minute.
    pub fn replace_note(&mut self, id: u64, words: &str) {
        let Some(note) = self.note(id) else { return };
        if words == note.source {
            return;
        }
        let old = (note.changed, note.by, note.source.clone());
        let count = note.versions.len();
        self.write_note(id, words);
        if let Some(note) = self
            .notes
            .iter_mut()
            .find(|n| n.id == id && n.versions.len() == count)
        {
            note.versions.push(old);
        }
    }
    fn restore(&mut self, id: u64, index: usize) -> Option<()> {
        if let Some(note) = self.note(id) {
            let words = note.versions.iter().rev().nth(index)?.2.clone();
            self.replace_note(id, &words);
        } else {
            let past = self.versions.0.get_mut(&id)?;
            let copy = past.iter().rev().nth(index)?.clone();
            let file = self.files.iter_mut().find(|f| f.id == id)?;
            let Stored::Words(words) = file.what.clone() else {
                return None;
            };
            past.push(FileCopy {
                at: file.changed,
                by: file.by,
                words,
                bytes: file.bytes,
            });
            file.what = Stored::Words(copy.words);
            file.bytes = copy.bytes;
            file.changed = now();
            file.by = ME;
            self.changed();
        }
        Some(())
    }
}

pub struct History {
    desk: Desk,
    columns: Shared<PageColumns>,
    id: Option<u64>,
    earlier: Shared<PickList>,
    restore: Shared<Button>,
    body: Slot,
    comparison: Slot,
    legend: Shared<Text>,
    pending: Option<(u64, usize)>,
}

impl History {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Version history",
            page(body.clone(), 1080.),
        ));
        let this = Self {
            desk,
            columns: columns.clone(),
            id: None,
            earlier: shared(PickList::new(Vec::<String>::new()).with_label("Earlier version")),
            restore: main_button("Restore"),
            body,
            legend: shared(Text::new("").tone(Tone::Neutral)),
            comparison: slot(Space::fill()),
            pending: None,
        };
        (this, columns)
    }

    fn compare(&self, versions: &Texts<'_>) {
        let selected = self
            .earlier
            .borrow()
            .selected()
            .and_then(|i| versions.older.get(i));
        let Some(&(_, by, old)) = selected else {
            return;
        };
        self.legend.borrow_mut().set_text(format!(
            "− {}     + Current",
            self.desk.store.borrow().person(by).name
        ));
        let current = versions.current.2;
        self.restore.borrow_mut().set_disabled(old == current);
        if old == current {
            return put(
                &self.comparison,
                EmptyState::new("No differences", "This text matches the current version."),
            );
        }
        let mut diff = DiffView::new(DiffModel::from_texts(old, current, DiffOptions::default()));
        diff.set_wrap(true);
        put(&self.comparison, diff);
    }
}
impl Screen for History {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, id) = target {
            self.id = Some(*id);
            self.pending = None;
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        let Some(id) = self.id else { return };
        let data = self.desk.store.borrow();
        let Some(versions) = data.texts(id) else {
            return put(&self.body, Text::new("This item is no longer available."));
        };
        let s = space();
        let stamp = |at: At| {
            format!(
                "{} · {}",
                rusty_gui::locale::current().month_day(at.civil()),
                at.clock()
            )
        };
        let (at, by, _) = versions.current;
        let header = Column::new()
            .with_gap(s.s1)
            .push(SectionTitle::new(versions.name))
            .push(
                Text::new(format!("{} · {}", data.person(by).name, stamp(at))).tone(Tone::Neutral),
            );
        if versions.older.is_empty() {
            return put(
                &self.body,
                header.push(Text::new("No earlier versions yet.")),
            );
        }
        let mut earlier = self.earlier.borrow_mut();
        earlier.set_options(versions.older.iter().map(|&(at, _, _)| stamp(at)));
        earlier.set_selected(0);
        drop(earlier);
        self.compare(&versions);
        let controls = Row::new()
            .with_gap(s.s2)
            .push_sized(self.earlier.clone(), rest())
            .push(self.restore.clone());
        put(
            &self.body,
            Column::new()
                .with_gap(s.s3)
                .push_sized(header, rest())
                .push(Text::new("Compare with an earlier version").weight(FontWeight::Medium))
                .push_sized(controls, rest())
                .push(self.legend.clone())
                .push_sized(self.comparison.clone(), Sizing::fill()),
        );
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            self.id = None;
            return;
        }
        let Some(id) = self.id else { return };
        if let Some(result) = root.take_answer("restore-version") {
            if let Some((item, index)) = self
                .pending
                .take()
                .filter(|_| result == DialogResult::Confirmed)
            {
                if self.desk.store.borrow_mut().restore(item, index).is_some() {
                    self.desk.say("Restored as the current version", None);
                } else {
                    self.desk.trouble("This version is no longer available.");
                }
            }
            return;
        }
        if self.earlier.borrow_mut().take_changed().is_some() {
            if let Some(versions) = self.desk.store.borrow().texts(id) {
                self.compare(&versions);
            }
        }
        if self.restore.borrow_mut().was_clicked() {
            if let Some(i) = self.earlier.borrow().selected() {
                self.pending = Some((id, i));
                self.desk.ask("restore-version",Dialog::new("Make this version current?")
                    .with_body("Everyone will see the earlier text. The current text will stay in version history.")
                    .with_actions("Cancel","Restore version"));
            }
        }
    }
}
