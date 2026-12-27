//! Keep keyboard shortcuts tied to their original destinations as the rail moves.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

pub struct Preferences {
    pub right: bool,
    pub order: Vec<(&'static str, &'static str)>,
    pub bar: [&'static str; 4],
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            right: false,
            order: PLACES[..8].iter().chain(&PLACES[10..]).copied().collect(),
            bar: ["home", "chat", "mail", "calendar"],
        }
    }
}
impl Data {
    pub fn move_place(&mut self, key: &str, anchor: &str, after: bool) {
        let order = &mut self.navigation.order;
        let index = |key: &str| order.iter().position(|p| p.0 == key);
        let (Some(from), Some(to)) = (index(key), index(anchor)) else {
            return;
        };
        if from == to {
            return;
        }
        let item = order.remove(from);
        order.insert(to + usize::from(after) - usize::from(from < to), item);
        self.changed();
    }
    fn choose_place(&mut self, index: usize, place: &'static str) {
        let bar = &mut self.navigation.bar;
        if let Some(old) = bar.iter().position(|p| *p == place) {
            bar.swap(index, old);
        } else {
            bar[index] = place;
        }
        self.changed();
    }
}

pub struct Navigation {
    desk: Desk,
    columns: Shared<PageColumns>,
    side: Shared<Switch>,
    picks: [Shared<PickList>; 4],
}
impl Navigation {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let side = shared(Switch::new(""));
        let labels = ["First place", "Second place", "Third place", "Fourth place"];
        let picks =
            labels.map(|label| shared(PickList::new(PLACES.iter().map(|p| p.1)).with_label(label)));
        let rail_hint = "Drag a place or focus it and press Alt with ↑ or ↓ to move it. Number shortcuts stay the same.";
        let phone_hint =
            "The other places appear in More. Pick a place already on the bar to swap positions.";
        let mut body = Column::new()
            .with_gap(s.s4)
            .push(SectionTitle::new("Desktop rail"))
            .push_sized(FormRow::new("Rail on the right", side.clone()), rest())
            .push_sized(Text::new(rail_hint).tone(Tone::Neutral), rest())
            .push_sized(Rule::horizontal(), rest())
            .push(SectionTitle::new("Phone bar"))
            .push_sized(Text::new(phone_hint).tone(Tone::Neutral), rest());
        for (label, control) in labels.into_iter().zip(&picks) {
            body = body.push_sized(FormRow::new(label, control.clone()), rest());
        }
        let columns = beyond(PageColumn::new(
            "Navigation",
            Scrollable::new(page(body, 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                picks,
                side,
            },
            columns,
        )
    }
}
impl Screen for Navigation {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.refresh();
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let mut data = self.desk.store.borrow_mut();
        let right = self.side.borrow().is_checked();
        if data.navigation.right != right {
            data.navigation.right = right;
            data.changed();
        }
        for (index, picker) in self.picks.iter().enumerate() {
            if let Some(selected) = picker.borrow_mut().take_changed() {
                data.choose_place(index, PLACES[selected].0);
            }
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        self.side.borrow_mut().set_checked(data.navigation.right);
        for (picker, place) in self.picks.iter().zip(data.navigation.bar) {
            if let Some(index) = PLACES.iter().position(|p| p.0 == place) {
                picker.borrow_mut().set_selected(index);
            }
        }
    }
}
