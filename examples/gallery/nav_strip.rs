use super::stage::{Parts, Stage};
use rusty_gui::prelude::*;

const PLACES: [(&str, IconName); 7] = [
    ("Messages", IconName::Chat),
    ("Calendar", IconName::Calendar),
    ("Files", IconName::Folder),
    ("Favorites", IconName::Star),
    ("Notes", IconName::File),
    ("Projects", IconName::Columns),
    ("Pictures", IconName::Picture),
];
struct Places {
    strip: NavStrip,
    order: Vec<&'static str>,
    status: Text,
    reset: Button,
}
impl Parts for Places {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.status, &self.strip, &self.reset]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.status, &mut self.strip, &mut self.reset]
    }
}
impl Places {
    fn sync(&mut self) {
        self.strip.set_items(self.order.iter().map(|&name| {
            let icon = PLACES
                .iter()
                .find(|p| p.0 == name)
                .map_or(IconName::File, |p| p.1);
            let item = NavItem::new(name, name, icon);
            match name {
                "Messages" => item.with_count(128),
                "Files" => item.with_dot(),
                _ => item,
            }
        }));
    }
    fn update(&mut self, _: f32) -> bool {
        if self.reset.was_clicked() {
            self.order = PLACES.map(|p| p.0).to_vec();
            self.sync();
            self.status.set_text("Original order restored");
            return true;
        }
        match self.strip.take_action() {
            Some(NavIntent::Activate(name)) => {
                self.strip.set_selected(&name);
                self.status.set_text(name);
            }
            Some(NavIntent::Move { key, anchor, after }) => {
                if let Some(i) = self.order.iter().position(|&n| n == key) {
                    let moved = self.order.remove(i);
                    let j = self
                        .order
                        .iter()
                        .position(|&n| n == anchor)
                        .map_or(i, |j| j + usize::from(after));
                    self.order.insert(j, moved);
                    self.sync();
                    self.status
                        .set_text(format!("{key} moved to position {}", j + 1));
                }
            }
            Some(NavIntent::Context { key, .. }) => self
                .status
                .set_text(format!("Drag {key} or reset the order")),
            None => return false,
        }
        true
    }
}
pub fn sample() -> Box<dyn Widget> {
    let mut places = Places {
        strip: NavStrip::new([]),
        order: PLACES.map(|p| p.0).to_vec(),
        status: Text::new("Calendar"),
        reset: Button::new("Reset order").with_variant(ButtonVariant::Secondary),
    };
    places.sync();
    places.strip.set_selected("Calendar");
    Box::new(Stage::new(places, Places::update, |_| false))
}
