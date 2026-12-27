//! Preview a small in-memory archive. Matching titles stay untouched.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

const ARCHIVE: [(&str, &str, &str); 3] = [
    (
        "Harbour sounds",
        "How can visitors hear the harbour without headphones?",
        "Set a listening bench near the window and aim a small speaker at the seat.",
    ),
    (
        "Names for the evening",
        "Can you suggest a title for the late opening?",
        "The harbour after dark",
    ),
    (
        "Quiet hour",
        "When could we offer a quieter visit?",
        "Try the first hour on Wednesday, before the school groups arrive.",
    ),
];

impl Data {
    fn has_session(&self, title: &str) -> bool {
        self.threads.iter().any(|t| t.title == title)
    }
    fn import_sessions(&mut self) -> Option<u64> {
        let mut added = vec![];
        for (title, question, answer) in ARCHIVE {
            if self.has_session(title) {
                continue;
            }
            let id = self.id();
            added.push(id);
            let model = MODELS[1].0.to_owned();
            self.threads.push(Thread {
                id,
                title: title.into(),
                at: at(-7, 10, 0),
                turns: vec![
                    Turn::Me {
                        text: question.into(),
                        files: vec![],
                        model: model.clone(),
                    },
                    Turn::Reply(answer.into(), false),
                ],
                coming: vec![],
                draft: String::new(),
                model,
            });
        }
        if added.is_empty() {
            return None;
        }
        Some(self.undoable(move |data| {
            // Keep any conversation the person has continued since the import.
            data.threads
                .retain(|t| !added.contains(&t.id) || t.turns.len() != 2 || !t.draft.is_empty());
        }))
    }
}

pub struct Transfer {
    desk: Desk,
    columns: Shared<PageColumns>,
    preview: Shared<Table>,
    action: Slot,
    import: Shared<Button>,
}
impl Transfer {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let preview = shared(
            Table::new(
                vec![
                    TableColumn::new("title", "Session")
                        .with_width_fraction(2.)
                        .with_sortable(true),
                    TableColumn::new("action", "Action").with_sortable(true),
                ],
                vec![],
            )
            .with_label("Archived conversations"),
        );
        let action = slot(Space::fill());
        let body=Column::new().with_gap(space().s4)
            .push(PageHeader::new("Archive contents"))
            .push_sized(Text::new("Open a row to read the conversation. Sessions with matching titles will be skipped.").tone(Tone::Neutral),rest())
            .push_sized(preview.clone(),rest()).push_sized(action.clone(),rest());
        let columns = beyond(PageColumn::new(
            "Import sessions",
            Scrollable::new(page(body, 720.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                preview,
                action,
                import: main_button("Import"),
            },
            columns,
        )
    }
}
impl Screen for Transfer {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.refresh()
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let mut count = 0;
        let rows = ARCHIVE
            .iter()
            .enumerate()
            .map(|(i, &(title, _, _))| {
                let action = if data.has_session(title) {
                    "Skip"
                } else {
                    count += 1;
                    "Import"
                };
                TableRow::new(i.to_string(), vec![title.into(), action.into()])
            })
            .collect();
        self.preview.borrow_mut().set_rows(rows);
        if count == 0 {
            put(&self.action, Text::new("Nothing new to import"));
        } else {
            let suffix = if count == 1 { "" } else { "s" };
            self.import
                .borrow_mut()
                .set_label(&format!("Import {count} session{suffix}"));
            put(&self.action, Row::new().push(self.import.clone()));
        }
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if let Some(&(title, q, a)) = self
            .preview
            .borrow_mut()
            .take_activated_id()
            .and_then(|key| key.parse::<usize>().ok())
            .and_then(|i| ARCHIVE.get(i))
        {
            self.desk.ask(
                "archive",
                Dialog::new(title).with_body(format!("{q}\n\n{a}")),
            );
        }
        if self.import.borrow_mut().was_clicked() {
            if let Some(token) = self.desk.store.borrow_mut().import_sessions() {
                self.desk.say("Sessions imported", Some(token));
            }
        }
    }
}
