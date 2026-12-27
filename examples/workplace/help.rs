//! The guide and its destinations are local to this example.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

struct Topic {
    title: &'static str,
    keywords: &'static str,
    instructions: &'static str,
    action: &'static str,
    target: Target,
}
#[derive(Default)]
pub struct Guide(Vec<Topic>);
pub fn sample() -> Guide {
    Guide(vec![
        Topic {
            title: "Send a picture",
            keywords: "share photo feedback",
            instructions: "In Support, choose New request. Describe what happened, add a picture and check the preview before sending.",
            action: "Open support",
            target: Target::Place("support"),
        },
        Topic {
            title: "Review assistant work",
            keywords: "agent automation",
            instructions: "Open Review in Autopilot. Read the result and accept it or send it back for another pass.",
            action: "Open Autopilot",
            target: Target::Page("autopilot", 0),
        },
        Topic {
            title: "Check your limits",
            keywords: "usage reset quota",
            instructions: "Choose a period in Usage to compare services and people. The reset times show when capacity returns.",
            action: "Open usage",
            target: Target::Page("usage", 0),
        },
        Topic {
            title: "Teach a new word",
            keywords: "spelling dictionary language",
            instructions: "Choose the language first, then type the word and press Enter. Your other dictionaries stay as they are.",
            action: "Open spelling",
            target: Target::Page("spelling", 0),
        },
        Topic {
            title: "Resume a download",
            keywords: "offline app updates",
            instructions: "Reconnect in Settings, then return to Updates and choose Try again. You can keep working while the download finishes.",
            action: "Open updates",
            target: Target::Page("updates", 0),
        },
    ])
}

pub struct Help {
    desk: Desk,
    columns: Shared<PageColumns>,
    search: Shared<SearchField>,
    results: Slot,
    topics: Vec<Shared<Card>>,
    expanded: Option<usize>,
    action: Shared<Button>,
}
impl Help {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let search = shared(
            SearchField::new()
                .with_label("Search help")
                .with_placeholder("Search help"),
        );
        let results = slot(Space::fill());
        let topics = desk
            .store
            .borrow()
            .help
            .0
            .iter()
            .map(|topic| {
                shared(
                    Card::new()
                        .with_title(topic.title)
                        .with_variant(CardVariant::Dense)
                        .with_action(true),
                )
            })
            .collect();
        let body = Column::new()
            .with_gap(space().s4)
            .push_sized(search.clone(), rest())
            .push_sized(results.clone(), rest());
        let columns = beyond(PageColumn::new("Help", Scrollable::new(page(body, 680.))));
        (
            Self {
                desk,
                columns: columns.clone(),
                search,
                topics,
                results,
                expanded: None,
                action: shared(Button::new("")),
            },
            columns,
        )
    }
}
impl Screen for Help {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.action.borrow_mut().was_clicked() {
            if let Some(i) = self.expanded {
                self.desk
                    .go(self.desk.store.borrow().help.0[i].target.clone());
            }
            return;
        }
        if self.search.borrow_mut().take_changed() {
            self.expanded = None;
        } else if let Some(i) = self
            .topics
            .iter()
            .position(|card| card.borrow_mut().was_clicked())
        {
            self.expanded = (self.expanded != Some(i)).then_some(i);
        } else {
            return;
        }
        self.refresh();
        root.repaint();
    }
    fn refresh(&mut self) {
        let query = self.search.borrow().value().to_lowercase();
        let data = self.desk.store.borrow();
        let mut body = Column::new().with_gap(space().s3);
        let mut found = false;
        for (i, topic) in data.help.0.iter().enumerate() {
            let words = format!(
                "{} {} {} {}",
                topic.title, topic.keywords, topic.instructions, topic.action
            )
            .to_lowercase();
            if !query.split_whitespace().all(|word| words.contains(word)) {
                continue;
            }
            found = true;
            body = body.push_sized(self.topics[i].clone(), rest());
            if self.expanded == Some(i) {
                self.action.borrow_mut().set_label(topic.action);
                body = body
                    .push(Text::new(topic.instructions))
                    .push(self.action.clone());
            }
        }
        if !found {
            body = body.push_sized(
                EmptyState::new(
                    "No matching topics",
                    "Try another word or clear the search.",
                ),
                rest(),
            );
        }
        put(&self.results, body);
    }
}
