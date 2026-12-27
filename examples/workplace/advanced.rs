//! Read-only policies and shortcuts to the controls they leave to the team.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

#[derive(Default)]
pub struct Policies {
    owner: &'static str,
    location: &'static str,
}
pub fn sample() -> Policies {
    Policies {
        owner: "Gallery office",
        location: "This device only",
    }
}

pub struct Advanced {
    desk: Desk,
    columns: Shared<PageColumns>,
    policies: Slot,
    links: Vec<(Shared<Button>, Target)>,
}
impl Advanced {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let policies = slot(Space::fill());
        let mut content = Column::new()
            .with_gap(s.s4)
            .push_sized(policies.clone(), rest())
            .push_sized(Rule::horizontal(), rest())
            .push(SectionTitle::new("Tools you control"));
        let mut links = vec![];
        for (title, label, target) in [
            (
                "Chat participants",
                "Manage helpers",
                Target::Page("participants", 0),
            ),
            (
                "Assistant permissions",
                "Autopilot",
                Target::Page("autopilot", 0),
            ),
            ("Provider keys", "Providers", Target::Page("providers", 0)),
            (
                "Diagnostics",
                "Developer console",
                Target::Page("console", 0),
            ),
            ("Installed tools", "Extensions", Target::Place("extensions")),
        ] {
            let button = shared(Button::new(label));
            content = content.push_sized(FormRow::new(title, button.clone()), rest());
            links.push((button, target));
        }
        let columns = beyond(PageColumn::new(
            "Advanced",
            Scrollable::new(page(content, 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                policies,
                links,
            },
            columns,
        )
    }
}
impl Screen for Advanced {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        for (button, target) in &self.links {
            if button.borrow_mut().was_clicked() {
                self.desk.go(target.clone());
            }
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let approval = if data.settings.ask_before_sending {
            "Approval required"
        } else {
            "Automatic"
        };
        let mut content = Column::new()
            .with_gap(space().s3)
            .push(SectionTitle::new(format!(
                "Managed by {}",
                data.advanced.owner
            )))
            .push(
                Text::new("Only your administrator can change these settings.").tone(Tone::Neutral),
            );
        for (label, value) in [
            ("Assistant mail", approval),
            ("Storage for keys", data.advanced.location),
        ] {
            content = content.push_sized(
                Row::new()
                    .with_gap(space().s2)
                    .with_align(Alignment::Center)
                    .push_sized(Text::new(label), rest())
                    .push(Text::new(value).weight(FontWeight::SemiBold)),
                rest(),
            );
        }
        put(&self.policies, content);
    }
}
