//! Read a session from the beginning without a prompt or live approval buttons.
use super::{assistant::turn_view, data::*, parts::*};
use rusty_gui::prelude::*;

pub struct Transcript {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
}
impl Transcript {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Transcript",
            Container::new(body.clone())
                .with_max_width(820.)
                .with_fill(),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                body,
            },
            columns,
        )
    }
}
impl Screen for Transcript {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        went_back(&self.columns, &self.desk);
    }
    fn refresh(&mut self) {}
    fn open(&mut self, target: &Target) {
        let Target::Page(_, id) = target else {
            return;
        };
        let data = self.desk.store.borrow();
        let Some(thread) = data.threads.iter().find(|t| t.id == *id).cloned() else {
            self.columns.borrow_mut().set_title(1, "Transcript");
            put(
                &self.body,
                EmptyState::new("Session unavailable", "Go back to choose another session."),
            );
            return;
        };
        self.columns
            .borrow_mut()
            .set_title(1, format!("Transcript · {}", thread.title));
        if thread.turns.is_empty() {
            put(
                &self.body,
                EmptyState::new(
                    "No messages yet",
                    "Ask a question in this session to start the transcript.",
                ),
            );
            return;
        }
        let s = space();
        let mut history = WidgetList::new(0..thread.turns.len(), move |&i: &usize| {
            padded(turn_view(&thread, i, None, false), s.s4, s.s2)
        })
        .with_label("Session transcript")
        .with_reading_position(ReadingPosition::open(None));
        history.scroll_to(&0, RowAlign::Start);
        put(&self.body, history);
    }
}
