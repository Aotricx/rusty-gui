//! Only invented keys are available. There is no text entry, persistence or network client.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

pub(super) const NAMES: [&str; 2] = ["Acme", "Lighthouse"];
const SAMPLES: [&str; 4] = ["sample-7F2C", "sample-90AD", "sample-C41E", "sample-3B68"];

#[derive(Default)]
pub struct Keys {
    active: [Option<usize>; NAMES.len()],
}
pub fn sample() -> Keys {
    Keys {
        active: [Some(0), None],
    }
}
impl Keys {
    pub fn connected(&self, index: usize) -> bool {
        self.active[index].is_some()
    }
}
impl Data {
    pub(super) fn finish_setup(&mut self, provider: usize, model: usize) -> u64 {
        let old = self.providers.active[provider];
        let prefs = self.models.clone();
        self.providers.active[provider].get_or_insert(provider);
        self.models.select_standard(model);
        self.undoable(move |data| {
            data.providers.active[provider] = old;
            data.models = prefs;
        })
    }
    fn change_key(&mut self, index: usize, remove: bool) -> u64 {
        let old = self.providers.active[index];
        self.providers.active[index] = if remove {
            None
        } else {
            Some(old.map_or(index, |i| (i + NAMES.len()) % SAMPLES.len()))
        };
        self.undoable(move |data| data.providers.active[index] = old)
    }
}

pub struct Providers {
    desk: Desk,
    columns: Shared<PageColumns>,
    provider: Shared<PickList>,
    details: Slot,
    change: Shared<Button>,
    remove: Shared<Button>,
}
impl Providers {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let provider = shared(PickList::new(NAMES).with_label("Provider"));
        provider.borrow_mut().set_selected(0);
        let details = slot(Space::fill());
        let note = "These sample keys stay in memory until you close Workplace. No key leaves this device.";
        let body = Column::new()
            .with_gap(space().s4)
            .push_sized(FormRow::new("Provider", provider.clone()), rest())
            .push_sized(details.clone(), rest())
            .push_sized(Rule::horizontal(), rest())
            .push(Text::new(note).tone(Tone::Neutral));
        let columns = beyond(PageColumn::new(
            "Provider keys",
            Scrollable::new(page(body, 620.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                provider,
                details,
                change: main_button("Create sample key"),
                remove: shared(Button::new("Remove key")),
            },
            columns,
        )
    }
    fn index(&self) -> usize {
        self.provider.borrow().selected().unwrap_or_default()
    }
}
impl Screen for Providers {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.provider.borrow_mut().take_changed().is_some() {
            self.refresh();
            root.repaint();
        }
        let remove = self.remove.borrow_mut().was_clicked();
        if self.change.borrow_mut().was_clicked() || remove {
            let index = self.index();
            let mut data = self.desk.store.borrow_mut();
            let action = if remove {
                "removed"
            } else if data.providers.connected(index) {
                "replaced"
            } else {
                "created"
            };
            let token = data.change_key(index, remove);
            self.desk
                .say(format!("{} key {action}", NAMES[index]), Some(token));
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let index = self.index();
        let s = space();
        let mut content = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new(format!("{} access", NAMES[index])));
        if let Some(key) = data.providers.active[index] {
            // Only the end is shown, enough to tell two keys apart.
            let end = &SAMPLES[key][SAMPLES[key].len() - 4..];
            let field = Row::new()
                .with_gap(s.s2)
                .with_align(Alignment::Center)
                .push(Icon::new(IconName::Lock))
                .push(Text::new(format!("Saved key, ends in {end}")));
            self.change.borrow_mut().set_label("Replace key");
            content = content.push(field).push_sized(
                WrapRow::new()
                    .with_gap(s.s2)
                    .push(self.change.clone())
                    .push(self.remove.clone()),
                rest(),
            );
        } else {
            self.change.borrow_mut().set_label("Create sample key");
            content = content
                .push(Text::new("No key saved."))
                .push(self.change.clone());
        }
        put(&self.details, content);
    }
}
