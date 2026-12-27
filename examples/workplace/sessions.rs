//! A second way into the assistant's threads. Keep filters when switching layouts.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

pub fn state(thread: &Thread) -> &'static str {
    if thread.turns.iter().any(|turn| {
        matches!(
            turn,
            Turn::Ask {
                verdict: Verdict::Waiting,
                ..
            }
        )
    }) {
        "Waiting"
    } else if !thread.coming.is_empty() {
        "Running"
    } else if !thread.draft.is_empty() || thread.turns.is_empty() {
        "Draft"
    } else {
        "Done"
    }
}

pub struct Sessions {
    desk: Desk,
    columns: Shared<PageColumns>,
    search: Shared<SearchField>,
    layout: Shared<SegmentedControl>,
    filter: Shared<Tabs>,
    new: Shared<Button>,
    import: Shared<Button>,
    workspace: Shared<Button>,
    results: Slot,
    list: Shared<List>,
    order: Vec<u64>,
    cards: Vec<Shared<Card>>,
}
impl Sessions {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let search = shared(
            SearchField::new()
                .with_label("Find a session")
                .with_placeholder("Search by title or model"),
        );
        let layout = shared(
            SegmentedControl::new(vec![
                SegmentOption::new("list", "Rows"),
                SegmentOption::new("cards", "Cards"),
            ])
            .with_label("Layout"),
        );
        let filter = shared(
            Tabs::new(
                ["All", "Waiting", "Active", "Done"]
                    .map(|name| TabItem::new(name, name))
                    .to_vec(),
            )
            .with_label("Status")
            .with_natural_widths(),
        );
        let new = main_button("New session");
        let import = shared(Button::new("Import sessions"));
        let workspace = shared(Button::new("Work on a copy"));
        let results = slot(Space::fill());
        let tools = Grid::fitting(300.)
            .with_gap(s.s3)
            .push(search.clone())
            .push(layout.clone());
        let body = Column::new()
            .with_gap(s.s4)
            .push_sized(
                WrapRow::new()
                    .with_gap(s.s2)
                    .push(import.clone())
                    .push(workspace.clone()),
                rest(),
            )
            .push_sized(tools, rest())
            .push_sized(filter.clone(), rest())
            .push_sized(results.clone(), rest());
        let columns = beyond(
            PageColumn::new("Sessions", Scrollable::new(page(body, 900.))).with_tools(new.clone()),
        );
        (
            Self {
                desk,
                columns: columns.clone(),
                search,
                layout,
                filter,
                new,
                import,
                workspace,
                results,
                list: shared(
                    List::new(vec![])
                        .with_label("Work sessions")
                        .with_variant(ListVariant::Plain),
                ),
                order: vec![],
                cards: vec![],
            },
            columns,
        )
    }
}

impl Screen for Sessions {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.workspace.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("workspace", 0));
            return;
        }
        if self.import.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("transfer", 0));
            return;
        }
        if self.new.borrow_mut().was_clicked() {
            let id = self.desk.store.borrow_mut().new_thread();
            self.desk.go(Target::Thread(id));
            return;
        }
        if self.search.borrow_mut().take_changed()
            || self.layout.borrow_mut().take_changed()
            || self.filter.borrow_mut().take_changed()
        {
            self.refresh();
            root.repaint();
        }
        let tapped = if self.list.borrow_mut().was_activated() {
            self.list.borrow().selected_index()
        } else {
            self.cards
                .iter()
                .position(|card| card.borrow_mut().was_clicked())
        };
        if let Some(&id) = tapped.and_then(|i| self.order.get(i)) {
            self.desk.go(Target::Thread(id));
        }
    }
    fn open(&mut self, _: &Target) {
        self.refresh();
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let query = self.search.borrow().value().trim().to_lowercase();
        let filter = self.filter.borrow();
        let status = filter.selected().unwrap_or("All");
        let as_cards = self.layout.borrow().selected() == Some("cards");
        let mut threads: Vec<_> = data
            .threads
            .iter()
            .filter(|thread| {
                (status == "All"
                    || status == state(thread)
                    || (status == "Active" && matches!(state(thread), "Running" | "Draft")))
                    && (thread.title.to_lowercase().contains(&query)
                        || thread.model.to_lowercase().contains(&query))
            })
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.at));
        self.order.clear();
        self.cards.clear();
        if threads.is_empty() {
            put(
                &self.results,
                EmptyState::new("No matching sessions", "Try another title or status."),
            );
            return;
        }
        let mut rows = vec![];
        let mut grid = Grid::fitting(320.).with_gap(space().s4);
        for thread in threads {
            self.order.push(thread.id);
            let model = MODELS
                .iter()
                .find(|m| m.0 == thread.model)
                .map_or(thread.model.as_str(), |m| m.1);
            let detail = format!("{}  ·  {model}", thread.at.short());
            if as_cards {
                let preview = thread
                    .turns
                    .iter()
                    .rev()
                    .find_map(|turn| match turn {
                        Turn::Me { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .unwrap_or(&thread.draft);
                let card = shared(
                    Card::new()
                        .with_action(true)
                        .with_title(&thread.title)
                        .with_subtitle(preview)
                        .with_subtitle_lines(3)
                        .with_footer_text(format!("{}  ·  {detail}", state(thread))),
                );
                grid = grid.push(card.clone());
                self.cards.push(card);
            } else {
                rows.push(
                    ListRowItem::new(thread.id.to_string(), &thread.title)
                        .with_meta(state(thread))
                        .with_description(detail),
                );
            }
        }
        if as_cards {
            put(&self.results, grid);
        } else {
            self.list.borrow_mut().set_items(rows);
            put(&self.results, self.list.clone());
        }
    }
}
