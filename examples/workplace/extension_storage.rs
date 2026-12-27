//! Temporary files and local preferences belong to one extension.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;
use std::collections::BTreeMap;

#[derive(Default, Clone, Copy)]
struct Files {
    cache: u64,
    preferences: u64,
}
#[derive(Default)]
pub struct Storage(BTreeMap<&'static str, Files>);
pub fn sample() -> Storage {
    Storage(BTreeMap::from([
        (
            "timer",
            Files {
                cache: 3_400_000,
                preferences: 240_000,
            },
        ),
        (
            "polls",
            Files {
                cache: 860_000,
                preferences: 80_000,
            },
        ),
    ]))
}
impl Storage {
    pub fn bytes(&self, id: &str) -> u64 {
        self.0.get(id).map_or(0, |f| f.cache + f.preferences)
    }
}
impl Data {
    fn clear_files(&mut self, id: &'static str, all: bool) -> Option<u64> {
        let files = self.extension_storage.0.get_mut(id)?;
        let old = *files;
        files.cache = 0;
        if all {
            files.preferences = 0;
        }
        Some(self.undoable(move |data| {
            data.extension_storage.0.insert(id, old);
        }))
    }
}
pub struct ExtensionStorage {
    desk: Desk,
    columns: Shared<PageColumns>,
    selected: usize,
    details: Slot,
    cache: Shared<Button>,
    all: Shared<Button>,
    pending: Option<(&'static str, bool)>,
}
impl ExtensionStorage {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let details = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Extension storage",
            Scrollable::new(page(details.clone(), 640.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                selected: 0,
                details,
                cache: shared(Button::new("Clear cache")),
                all: shared(Button::new("Clear all data")),
                pending: None,
            },
            columns,
        )
    }
}
impl Screen for ExtensionStorage {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, index) = target {
            self.selected = *index as usize;
            self.refresh();
        }
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if let Some(answer) = root.take_answer("clear-files") {
            if let (DialogResult::Confirmed, Some((id, all))) = (answer, self.pending.take()) {
                let token = self.desk.store.borrow_mut().clear_files(id, all);
                self.desk.say(
                    if all {
                        "Extension data cleared"
                    } else {
                        "Cache cleared"
                    },
                    token,
                );
            }
            return;
        }
        let all = self.all.borrow_mut().was_clicked();
        if all || self.cache.borrow_mut().was_clicked() {
            let data = self.desk.store.borrow();
            let Some(ext) = data.extensions.get(self.selected) else {
                return;
            };
            self.pending = Some((ext.id, all));
            let body = if all {
                "This removes cached files and resets local preferences."
            } else {
                "Only downloaded files will be removed. Your preferences will stay."
            };
            self.desk.ask(
                "clear-files",
                Dialog::new(format!("Clear {} files?", ext.name))
                    .with_body(body)
                    .with_actions("Cancel", "Clear files")
                    .with_danger(),
            );
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let Some(ext) = data.extensions.get(self.selected) else {
            return;
        };
        let s = space();
        let used = data.extension_storage.bytes(ext.id);
        let files = data
            .extension_storage
            .0
            .get(ext.id)
            .copied()
            .unwrap_or_default();
        let mut content = Column::new()
            .with_gap(s.s4)
            .push(SectionTitle::new(ext.name))
            .push(Text::new(format!("{} on this device", size(used))));
        if used > 0 {
            let percent = 100. * files.cache as f32 / used as f32;
            let line = |name: &str, bytes| {
                Row::new()
                    .with_gap(s.s2)
                    .with_align(Alignment::Center)
                    .push_sized(Text::new(name), rest())
                    .push(Text::new(size(bytes)))
            };
            content = content
                .push_sized(
                    ProgressBar::new(percent, 100.).with_label("Cache share"),
                    rest(),
                )
                .push_sized(
                    line(&format!("Cached files ({percent:.0}%)"), files.cache),
                    rest(),
                )
                .push_sized(line("Preferences", files.preferences), rest())
                .push_sized(Rule::horizontal(), rest());
            let mut buttons = WrapRow::new().with_gap(s.s2);
            if files.cache > 0 {
                content = content.push(
                    Text::new("Clear the cache to free space and keep your preferences.")
                        .tone(Tone::Neutral),
                );
                buttons = buttons.push(self.cache.clone());
            }
            content = content.push_sized(buttons.push(self.all.clone()), rest());
        } else {
            content = content.push(Text::new("No local files to clear.").tone(Tone::Neutral));
        }
        put(&self.details, content);
    }
}
