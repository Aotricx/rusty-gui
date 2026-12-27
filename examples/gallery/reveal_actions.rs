use super::stage::{Parts, Stage};
use rusty_gui::prelude::*;

struct Draft {
    row: RevealActions<Text, Row>,
    archive: Shared<IconButton>,
    confirm: Shared<IconButton>,
    pending: bool,
    archived: bool,
}
impl Parts for Draft {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.row]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.row]
    }
}
impl Draft {
    fn update(&mut self, _: f32) -> bool {
        if self.archive.borrow_mut().was_clicked() {
            self.pending = !self.pending;
        } else if self.confirm.borrow_mut().was_clicked() {
            if self.pending {
                self.archived = !self.archived;
                self.pending = false;
            } else {
                self.pending = true;
            }
        } else {
            return false;
        }
        self.row.set_pinned(self.pending);
        self.row
            .content
            .set_text(match (self.pending, self.archived) {
                (true, false) => "Archive field notes?",
                (true, true) => "Restore field notes?",
                (false, false) => "Field notes",
                (false, true) => "Field notes archived",
            });
        true
    }
}
pub fn sample() -> Box<dyn Widget> {
    let archive = shared(IconButton::new(IconName::Archive, "Toggle archive request"));
    let confirm = shared(IconButton::new(IconName::Check, "Confirm change"));
    let mut row = RevealActions::new(
        Text::new("Archive field notes?").weight(FontWeight::Medium),
        Row::new().push(archive.clone()).push(confirm.clone()),
    );
    row.set_pinned(true);
    let draft = Draft {
        row,
        archive,
        confirm,
        pending: true,
        archived: false,
    };
    Box::new(Stage::new(draft, Draft::update, |_| false))
}
