//! A filtered stream of host events for one extension. Never log field contents.
use super::{
    data::{self, *},
    parts::*,
};
use rusty_gui::prelude::*;

#[derive(Clone)]
pub struct Entry {
    pub when: At,
    pub event: &'static str,
    pub problem: bool,
}
impl Entry {
    fn level(&self) -> &'static str {
        if self.problem { "Warning" } else { "Info" }
    }
    fn line(&self) -> String {
        format!("{} · {} · {}", self.when.clock(), self.level(), self.event)
    }
}

pub fn sample(polls: bool) -> Vec<Entry> {
    let mut entries = vec![Entry {
        when: at(0, 8, 10),
        event: "Turned on",
        problem: false,
    }];
    if polls {
        entries.push(Entry {
            when: at(0, 8, 11),
            event: "Chat did not respond",
            problem: true,
        });
    } else {
        for (hour, min, event, problem) in [
            (8, 11, "Harbour selected", false),
            (8, 12, "Forecast saved", false),
            (9, 0, "Signal lost", true),
            (9, 1, "Using saved forecast", false),
            (9, 5, "Connection restored", false),
            (10, 0, "Forecast refreshed", false),
        ] {
            entries.push(Entry {
                when: data::at(0, hour, min),
                event,
                problem,
            });
        }
    }
    entries
}

pub struct ExtensionLog {
    desk: Desk,
    columns: Shared<PageColumns>,
    id: Option<&'static str>,
    heading: Slot,
    search: Shared<SearchField>,
    log: Shared<LogView>,
    records: Slot,
    pending: Option<String>,
}

impl ExtensionLog {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let heading = slot(Space::fill());
        let records = slot(Space::fill());
        let search = shared(
            SearchField::new()
                .with_label("Filter log")
                .with_placeholder("Filter log"),
        );
        let body = Column::new()
            .with_gap(space().s3)
            .push_sized(heading.clone(), rest())
            .push_sized(search.clone(), rest())
            .push_sized(records.clone(), Sizing::fill());
        let columns = beyond(PageColumn::new("Extension log", page(body, 760.)));
        (
            Self {
                desk,
                columns: columns.clone(),
                id: None,
                heading,
                search,
                log: shared(LogView::new()),
                records,
                pending: None,
            },
            columns,
        )
    }

    fn copy(&self, line: &str) {
        #[cfg(test)]
        let mut clipboard = MemoryClipboard::new();
        #[cfg(not(test))]
        let mut clipboard = SystemClipboard::new();
        if clipboard.write_text(line).is_ok() {
            self.desk.say("Entry copied", None);
        } else {
            self.desk.trouble("Could not copy the entry.");
        }
    }
}

impl Screen for ExtensionLog {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        let Target::Page(_, index) = target else {
            return;
        };
        self.id = self
            .desk
            .store
            .borrow()
            .extensions
            .get(*index as usize)
            .filter(|e| e.installed)
            .map(|e| e.id);
        self.search.borrow_mut().set_value("");
        self.log = shared(LogView::new());
        self.pending = None;
        self.refresh();
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if let Some(answer) = root.take_answer("entry") {
            if let (DialogResult::Confirmed, Some(line)) = (answer, self.pending.take()) {
                self.copy(&line);
            }
        }
        if self.search.borrow_mut().take_changed() {
            self.refresh();
        }
        let Some(action) = self.log.borrow_mut().take_action() else {
            return;
        };
        let key = match &action {
            LogAction::Copy(k) | LogAction::Details(k) => k,
        };
        let data = self.desk.store.borrow();
        let Some(line) = self
            .id
            .and_then(|id| {
                data.extension_storage
                    .log(id)
                    .get(key.parse::<usize>().ok()?)
            })
            .map(Entry::line)
        else {
            return;
        };
        if matches!(action, LogAction::Details(_)) {
            self.desk.ask(
                "entry",
                Dialog::new("Log entry")
                    .with_body(&line)
                    .with_actions("Close", "Copy entry"),
            );
            self.pending = Some(line);
        } else {
            self.copy(&line);
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let Some(e) = data
            .extensions
            .iter()
            .find(|e| Some(e.id) == self.id && e.installed)
        else {
            put(&self.records, Space::fill());
            put(&self.heading, Text::new("No extension selected"));
            return;
        };
        let query = self.search.borrow().value().trim().to_lowercase();
        let mut entries = vec![];
        let mut last = String::new();
        for (i, entry) in data.extension_storage.log(e.id).iter().enumerate() {
            if entry.line().to_lowercase().contains(&query) {
                last = i.to_string();
                entries.push(LogRecord::new(
                    &last,
                    entry.when.clock(),
                    entry.level(),
                    entry.event,
                ));
            }
        }
        let count = entries.len();
        let label = if count == 1 {
            "1 entry".to_owned()
        } else {
            format!("{count} entries")
        };
        put(
            &self.heading,
            Row::new()
                .with_align(Alignment::Center)
                .with_gap(space().s2)
                .push_sized(SectionTitle::new(e.name), rest())
                .push(Text::new(label).tone(Tone::Neutral)),
        );
        let mut log = self.log.borrow_mut();
        log.set_records(entries);
        if count == 0 {
            put(
                &self.records,
                EmptyState::new(
                    "No matching entries",
                    "Try another word or clear the filter.",
                ),
            );
        } else {
            if count == 1 {
                log.reveal(&last);
            }
            put(&self.records, self.log.clone());
        }
    }
}
