//! Sample sign-in. Keep the grant and the model choice tentative until review.
use super::{data::*, models, parts::*, providers::NAMES};
use rusty_gui::prelude::*;

pub struct Setup {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    steps: Shared<Stepper>,
    provider: Shared<PickList>,
    account: Shared<PickList>,
    model: Shared<PickList>,
    next: Shared<Button>,
    cancel: Shared<Button>,
    waiting: Option<f32>,
    problem: Option<&'static str>,
}

fn steps() -> Shared<Stepper> {
    shared(Stepper::new(["Account", "Model", "Review"].map(Step::new)).with_label("Provider setup"))
}

impl Setup {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Set up provider",
            Scrollable::new(page(body.clone(), 620.)),
        ));
        let account = shared(PickList::new([
            desk.store.borrow().me().mail,
            "Expired session",
        ]));
        (
            Self {
                desk,
                columns: columns.clone(),
                body,
                steps: steps(),
                provider: shared(PickList::new(NAMES)),
                account,
                model: shared(PickList::new(Vec::<String>::new())),
                next: main_button("Sign in"),
                cancel: shared(Button::new("Cancel")),
                waiting: None,
                problem: None,
            },
            columns,
        )
    }
    fn provider(&self) -> usize {
        self.provider.borrow().selected().unwrap_or_default()
    }
    fn choices(&self) -> impl Iterator<Item = usize> {
        let index = self.provider();
        (0..MODELS.len()).filter(move |&i| models::provider(MODELS[i].0) == index)
    }
    fn model(&self) -> usize {
        self.choices()
            .nth(self.model.borrow().selected().unwrap_or_default())
            .unwrap_or_default()
    }
    fn signed_in(&mut self) {
        let data = self.desk.store.borrow();
        let mut model = self.model.borrow_mut();
        model.set_options(self.choices().map(|i| MODELS[i].1));
        model.set_selected(
            self.choices()
                .position(|i| MODELS[i].0 == data.models.default_model())
                .unwrap_or_default(),
        );
        self.steps.borrow_mut().advance();
    }
}
impl Screen for Setup {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.steps = steps();
        self.waiting = None;
        self.problem = None;
        let data = self.desk.store.borrow();
        let index = (0..NAMES.len())
            .find(|&i| !data.providers.connected(i))
            .unwrap_or_default();
        self.provider.borrow_mut().set_selected(index);
        self.account.borrow_mut().set_selected(0);
        drop(data);
        self.refresh();
    }
    fn react(&mut self, root: &mut Root, event: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.cancel.borrow_mut().was_clicked() {
            self.desk.back();
            return;
        }
        let chosen = self.steps.borrow_mut().take_chosen();
        if chosen == Some(0) {
            // Returning to account selection invalidates the tentative grant.
            self.steps = steps();
            self.problem = None;
        }
        let current = self.steps.borrow().current();
        let advance = self.next.borrow_mut().was_clicked();
        if let Some(left) = &mut self.waiting {
            if let Event::Tick { dt_ms } = event {
                *left -= dt_ms;
            }
            if *left > 0. {
                root.request_tick();
                return;
            }
            self.waiting = None;
            if !self.desk.store.borrow().online {
                self.problem = Some("Go online before trying again.");
            } else if self.account.borrow().selected() == Some(1) {
                self.problem = Some("This session expired. Choose your current account.");
            } else {
                self.signed_in();
            }
        } else if advance {
            match current {
                0 => {
                    self.waiting = Some(1200.);
                    self.problem = None;
                    root.request_tick();
                }
                1 => self.steps.borrow_mut().advance(),
                _ => {
                    let undo = self
                        .desk
                        .store
                        .borrow_mut()
                        .finish_setup(self.provider(), self.model());
                    self.desk.back();
                    self.desk
                        .say(format!("{} is ready", NAMES[self.provider()]), Some(undo));
                    return;
                }
            }
        } else if chosen.is_none() && self.model.borrow_mut().take_changed().is_none() {
            return;
        }
        self.refresh();
        root.repaint();
    }
    fn refresh(&mut self) {
        let s = space();
        let provider = NAMES[self.provider()];
        let account = self.desk.store.borrow().me().mail;
        let waiting = self.waiting.is_some();
        self.provider.borrow_mut().set_disabled(waiting);
        self.account.borrow_mut().set_disabled(waiting);
        self.steps.borrow_mut().set_error(0, self.problem.is_some());
        let mut body = Column::new()
            .with_gap(s.s4)
            .push_sized(self.steps.clone(), rest());
        let label = match self.steps.borrow().current() {
            0 => {
                body = body
                    .push_sized(FormRow::new("Provider", self.provider.clone()), rest())
                    .push_sized(
                        FormRow::new("Sign in as", self.account.clone()),
                        rest(),
                    );
                if let Some(problem) = self.problem {
                    body = body.push_sized(
                        Notice::new("Could not sign in", problem).with_tone(Tone::Warning),
                        rest(),
                    );
                    "Try again"
                } else if waiting {
                    body = body.push_sized(
                        Notice::new("Signing in…", format!("Checking access to {provider}.")),
                        rest(),
                    );
                    ""
                } else {
                    body=body.push_sized(Notice::new("Sample sign-in","The account and key stay in this app. Nothing is sent to the provider."),rest());
                    "Sign in"
                }
            }
            1 => {
                body = body
                    .push_sized(
                        Notice::new(format!("Signed in to {provider}"), account)
                            .with_tone(Tone::Success),
                        rest(),
                    )
                    .push_sized(
                        FormRow::new("Default model", self.model.clone())
                            .with_description(MODELS[self.model()].2),
                        rest(),
                    );
                "Review setup"
            }
            _ => {
                body=body.push(SectionTitle::new("New conversations"))
                    .push_sized(Text::new(format!("{} with {provider} · {account}",MODELS[self.model()].1)),rest())
                    .push_sized(Text::new("Existing conversations keep their model. Select a previous step to change your choices.").tone(Tone::Neutral),rest());
                "Finish setup"
            }
        };
        let mut actions = WrapRow::new().with_gap(s.s2);
        if !waiting {
            self.next.borrow_mut().set_label(label);
            actions = actions.push(self.next.clone());
        }
        put(
            &self.body,
            body.push_sized(actions.push(self.cancel.clone()), rest()),
        );
    }
}
