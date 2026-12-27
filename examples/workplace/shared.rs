//! Incoming invitations keep the sender even after somebody else edits the item.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

#[derive(Default)]
pub struct Invitations(Vec<(u64, usize)>);

pub fn sample(data: &mut Data) {
    data.invitations.0 = vec![(401, 1), (404, 3), (302, 1), (304, 4), (432, 5)];
}

pub struct Incoming {
    desk: Desk,
    columns: Shared<PageColumns>,
    query: Shared<SearchField>,
    results: Shared<List>,
    body: Slot,
    targets: Vec<Target>,
}

impl Incoming {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let query = shared(
            SearchField::new()
                .with_label("Search shared items")
                .with_placeholder("Item or person"),
        );
        let results = shared(
            List::new(vec![])
                .with_label("Invitations")
                .with_variant(ListVariant::Plain),
        );
        let body = slot(Space::fill());
        let content = Column::new()
            .with_gap(space().s4)
            .push_sized(query.clone(), rest())
            .push_sized(body.clone(), Sizing::fill());
        let columns = beyond(PageColumn::new("Shared with me", page(content, 780.)));
        (
            Self {
                desk,
                columns: columns.clone(),
                query,
                results,
                body,
                targets: vec![],
            },
            columns,
        )
    }
}
impl Screen for Incoming {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.query.borrow_mut().set_value("");
        self.refresh();
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let filter = self.query.borrow().value().trim().to_lowercase();
        let mut rows = vec![];
        for &(id, from) in &data.invitations.0 {
            let who = data.person(from).name;
            let (name, icon, when, kind, to) = if let Some(note) = data.note(id) {
                (
                    &note.title,
                    IconName::Note,
                    note.changed,
                    "Note",
                    Target::Note(id),
                )
            } else if let Some(file) = data.file(id) {
                let (icon, kind) = match file.what {
                    Stored::Folder => (IconName::Folder, "Folder"),
                    Stored::Picture(_) => (IconName::Picture, "Picture"),
                    _ => (IconName::File, "File"),
                };
                (&file.name, icon, file.changed, kind, Target::File(id))
            } else {
                continue;
            };
            if !format!("{name} {who} {kind}")
                .to_lowercase()
                .contains(&filter)
            {
                continue;
            }
            let row = ListRowItem::new(id.to_string(), name)
                .with_description(format!("{kind} from {who}"))
                .with_meta(when.short());
            rows.push((when, id, row, icon, to));
        }
        rows.sort_by_key(|(when, id, ..)| std::cmp::Reverse((*when, *id)));
        self.targets.clear();
        if rows.is_empty() {
            put(
                &self.body,
                EmptyState::new(
                    "No shared items",
                    if filter.is_empty() {
                        "Invitations will appear here."
                    } else {
                        "Try a different name."
                    },
                ),
            );
        } else {
            let mut list = self.results.borrow_mut();
            list.set_items(rows.iter().map(|r| r.2.clone()).collect());
            for (_, id, _, icon, to) in rows {
                list.set_row_icon(&id.to_string(), icon);
                self.targets.push(to);
            }
            put(&self.body, self.results.clone());
        }
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.query.borrow_mut().take_changed() {
            self.refresh();
        }
        if self.results.borrow_mut().was_activated() {
            if let Some(to) = self
                .results
                .borrow()
                .selected_index()
                .and_then(|i| self.targets.get(i))
            {
                self.desk.go(to.clone());
            }
        }
    }
}
