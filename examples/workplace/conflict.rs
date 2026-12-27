//! Two edits to a shared note meet on reconnect.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

pub struct IncomingEdit {
    pub id: u64,
    by: usize,
    at: At,
    source: String,
}

pub fn sample(data: &mut Data) {
    data.incoming_edit = data.note(304).map(|note| IncomingEdit {
        id: note.id,
        by: 1,
        at: at(-2, 12, 15),
        source: note
            .source
            .replace("Grace collects the bell", "Bring a trolley for the bell"),
    });
}

// Offer the changed passage only. Keep the common beginning and end once,
// including the line breaks needed to reproduce either original exactly.
fn passages(local: &str, edit: &IncomingEdit, name: &str) -> Vec<ConflictPart> {
    let remote = &edit.source;
    let prefix: usize = local
        .split_inclusive('\n')
        .zip(remote.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    let a = &local[prefix..];
    let b = &remote[prefix..];
    let mut tail = 0;
    for (x, y) in a
        .split_inclusive('\n')
        .rev()
        .zip(b.split_inclusive('\n').rev())
    {
        if x != y {
            break;
        }
        tail += x.len();
    }

    vec![
        ConflictPart::clean(&local[..prefix]),
        ConflictPart::new("passage", &a[..a.len() - tail], &b[..b.len() - tail])
            .with_labels("This device", name),
        ConflictPart::clean(&a[a.len() - tail..]),
    ]
}

impl Data {
    fn settle_edit(&mut self, id: u64, text: &str) {
        if !self.online
            || self.note(id).is_none()
            || self.incoming_edit.as_ref().is_none_or(|e| e.id != id)
        {
            return;
        }
        if let Some(edit) = self.incoming_edit.take() {
            if edit.source != text {
                if let Some(note) = self.notes.iter_mut().find(|n| n.id == id) {
                    note.versions.push((edit.at, edit.by, edit.source));
                }
            }
            self.replace_note(id, text);
            self.changed();
        }
    }
}

pub struct Conflict {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    choices: Shared<ConflictChoices>,
    save: Shared<Button>,
    id: Option<u64>,
}
impl Conflict {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new("Offline edits", page(body.clone(), 760.)));
        let this = Self {
            desk,
            columns: columns.clone(),
            body,
            choices: shared(ConflictChoices::new(vec![])),
            save: main_button("Save note"),
            id: None,
        };
        (this, columns)
    }
    fn update_save(&self) {
        self.save.borrow_mut().set_disabled(
            !self.desk.store.borrow().online
                || self
                    .choices
                    .borrow()
                    .decisions()
                    .iter()
                    .any(|(_, side)| *side == ConflictSide::Deferred),
        );
    }
}
impl Screen for Conflict {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, id) = target {
            self.id = Some(*id);
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        let Some(id) = self.id else { return };
        let data = self.desk.store.borrow();
        let Some((local, edit)) = data
            .note(id)
            .zip(data.incoming_edit.as_ref().filter(|e| e.id == id))
        else {
            return put(&self.body, Text::new("No edits to resolve."));
        };
        let author = data.person(edit.by).name;
        self.choices
            .borrow_mut()
            .set_parts(passages(&local.source, edit, author));
        self.update_save();
        let s = space();
        let message = if data.online {
            "Earlier text stays in version history."
        } else {
            "Reconnect to save your choice."
        };
        let footer = Row::new()
            .with_gap(s.s3)
            .push_sized(
                super::sharing::centered(Text::new(message).tone(Tone::Neutral)),
                Sizing::fill(),
            )
            .push(self.save.clone());
        put(
            &self.body,
            Column::new()
                .with_gap(s.s3)
                .push(SectionTitle::new("Choose what to keep"))
                .push(Text::new(format!(
                    "{author} changed this note while you were offline."
                )))
                .push_sized(self.choices.clone(), Sizing::fill())
                .push_sized(footer, rest()),
        );
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            self.id = None;
            return;
        }
        self.update_save();
        if self.save.borrow_mut().was_clicked() {
            if let Some((id, mut words)) = self.id.zip(self.choices.borrow().result()) {
                // If the local edit ends mid-line, separate the two passages.
                if self
                    .choices
                    .borrow()
                    .decisions()
                    .first()
                    .is_some_and(|d| d.1 == ConflictSide::Both)
                {
                    if let Some(local) = self.desk.store.borrow().note(id) {
                        let end = local.source.len();
                        if end > 0
                            && !local.source.ends_with('\n')
                            && words.starts_with(&local.source)
                            && words.len() > end
                        {
                            words.insert(end, '\n');
                        }
                    }
                }
                self.desk.store.borrow_mut().settle_edit(id, &words);
                self.desk.go(Target::Note(id));
                self.id = None;
            }
        }
    }
}
