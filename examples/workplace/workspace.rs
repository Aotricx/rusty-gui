//! One private working copy. Returning to Sessions leaves a review in place.
use super::{data::*, parts::*};
use rusty_gui::{
    DiffView,
    diff::{DiffModel, DiffOptions},
    prelude::*,
    untrusted::display_text,
};

struct CopyEdit {
    id: u64,
    before: String,
    after: String,
}
impl Data {
    fn apply_copy(&mut self, edit: CopyEdit) -> Option<u64> {
        let CopyEdit { id, before, after } = edit;
        if self.note(id)?.source != before {
            return None;
        }
        self.replace_note(id, &after);
        Some(self.undoable(move |data| {
            if data.note(id).is_some_and(|note| note.source == after) {
                data.replace_note(id, &before);
            }
        }))
    }
}
pub struct Workspace {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    steps: Shared<Stepper>,
    target: Shared<PickList>,
    ids: Vec<u64>,
    question: Shared<TextBox>,
    prepare: Shared<Button>,
    discard: Shared<Button>,
    apply: Shared<Button>,
    draft: Option<CopyEdit>,
}
fn steps() -> Stepper {
    Stepper::new([Step::new("Prepare"), Step::new("Review")]).with_label("Note draft")
}
impl Workspace {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new("Work on a copy", body.clone()));
        (
            Self {
                desk,
                columns: columns.clone(),
                body,
                steps: shared(steps()),
                target: shared(PickList::new(Vec::<String>::new())),
                ids: vec![],
                question: shared(
                    TextBox::new()
                        .with_label("Visitor question")
                        .with_value("What can you see at the waterline?"),
                ),
                prepare: main_button("Prepare draft"),
                discard: shared(Button::new("Discard draft")),
                apply: main_button("Apply changes"),
                draft: None,
            },
            columns,
        )
    }
    fn selected(&self) -> Option<u64> {
        self.ids.get(self.target.borrow().selected()?).copied()
    }
    fn form(&mut self, error: &str) {
        let selected = self.selected().unwrap_or(302);
        let data = self.desk.store.borrow();
        self.ids = data.notes.iter().map(|n| n.id).collect();
        let mut target = self.target.borrow_mut();
        target.set_options(data.notes.iter().map(|n| n.title.clone()));
        target.set_selected(self.ids.iter().position(|&id| id == selected).unwrap_or(0));
        drop(target);
        self.draft = None;
        *self.steps.borrow_mut() = steps();
        let mut form = Column::new()
            .with_gap(space().s4)
            .push_sized(self.steps.clone(), rest())
            .push(PageHeader::new("A question for visitors"));
        if !error.is_empty() {
            form = form.push_sized(Text::new(error).tone(Tone::Danger), rest());
        }
        if self.ids.is_empty() {
            form = form.push_sized(Text::new("Create a note first to prepare a draft."), rest());
        } else {
            let explanation = "Add a question at the end of a note. Only you can see the draft until you apply it.";
            form = form
                .push_sized(Text::new(explanation).tone(Tone::Neutral), rest())
                .push_sized(
                    FormRow::new("Note", self.target.clone()).with_label_above(),
                    rest(),
                )
                .push_sized(
                    FormRow::new("Question", self.question.clone()).with_label_above(),
                    rest(),
                )
                .push(self.prepare.clone());
        }
        put(&self.body, Scrollable::new(page(form, 720.)));
    }
    fn review(&mut self) {
        let question = self.question.borrow().value().trim().to_owned();
        if question.is_empty() {
            self.form("Write a question first.");
            return;
        }
        let store = self.desk.store.clone();
        let data = store.borrow();
        let Some(note) = self.selected().and_then(|id| data.note(id)) else {
            self.form("Choose a different note.");
            return;
        };
        let before = note.source.clone();
        let after = format!("{before}\n## For visitors\n\n{}\n", display_text(&question));
        let mut diff = DiffView::new(DiffModel::from_texts(
            &before,
            &after,
            DiffOptions::default(),
        ))
        .with_context(Some(2));
        diff.set_wrap(true);
        self.draft = Some(CopyEdit {
            id: note.id,
            before,
            after,
        });
        self.steps.borrow_mut().set_current(1);
        let s = space();
        let actions = WrapRow::new()
            .with_gap(s.s2)
            .push(self.discard.clone())
            .push(self.apply.clone());
        let review = Column::new()
            .with_gap(s.s3)
            .push_sized(self.steps.clone(), rest())
            .push_sized(Text::new(&note.title).weight(FontWeight::Medium), rest())
            .push_sized(diff, Sizing::fill())
            .push_sized(actions, rest());
        put(&self.body, page(review, 900.));
    }
}
impl Screen for Workspace {
    fn deep(&self) -> bool {
        true
    }
    fn refresh(&mut self) {}
    fn open(&mut self, _: &Target) {
        if self.draft.is_none() {
            self.form("")
        }
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let previous = self.steps.borrow_mut().take_chosen() == Some(0);
        if previous || self.discard.borrow_mut().was_clicked() {
            self.form("");
        } else if self.prepare.borrow_mut().was_clicked() {
            self.review();
        } else if self.apply.borrow_mut().was_clicked() {
            let Some(edit) = self.draft.take() else {
                return;
            };
            let token = self.desk.store.borrow_mut().apply_copy(edit);
            if let Some(token) = token {
                self.form("");
                self.desk.say("Note updated", Some(token));
            } else {
                self.form("The note changed. Prepare a fresh draft.");
            }
        } else {
            return;
        }
        root.repaint();
    }
}
