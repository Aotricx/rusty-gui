//! The assistant. Each thread owns a draft. Only the visible turns need widgets.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The frame delivers words even when another place is open. Re-arm after pointer
/// events too, and stop the clock when offline or when the last answer finishes.
pub fn advance(desk: &Desk, root: &mut Root, event: &Event, elapsed: &mut f32) {
    const WORD_MS: f32 = 80.;
    let mut data = desk.store.borrow_mut();
    if !data.online || !data.threads.iter().any(|t| !t.coming.is_empty()) {
        *elapsed = 0.;
        return;
    }
    if let Event::Tick { dt_ms } = event {
        *elapsed += dt_ms;
        if *elapsed >= WORD_MS {
            let more = data.hear((*elapsed / WORD_MS) as usize);
            root.repaint();
            *elapsed %= WORD_MS;
            if !more {
                *elapsed = 0.;
                return;
            }
        }
    }
    root.request_tick();
}

fn waiting(turn: &Turn) -> bool {
    matches!(
        turn,
        Turn::Ask {
            verdict: Verdict::Waiting,
            ..
        }
    )
}

type Approvals = Rc<RefCell<HashMap<usize, Shared<Confirmation>>>>;

fn turn_view(thread: &Thread, i: usize, approvals: &Approvals) -> Box<dyn Widget> {
    let s = space();
    match &thread.turns[i] {
        Turn::Me { text, files, .. } => {
            let mut body = Column::new().with_gap(s.s1).push(Text::new(text));
            if !files.is_empty() {
                for file in files {
                    body = body.push(
                        Text::new(format!("{} · {}", file.name, size(file.bytes)))
                            .tone(Tone::Neutral),
                    );
                }
            }
            Box::new(MessageBubble::new(BubbleSide::Outgoing, body))
        }
        Turn::Thought(text, secs) => {
            Box::new(Reasoning::new().with_text(text).with_duration_secs(*secs))
        }
        Turn::Tool {
            name,
            about,
            output,
            done,
        } => {
            let state = if *done {
                ToolState::Completed
            } else {
                ToolState::Error
            };
            let tool = ToolCall::new(*name, state).with_summary(about);
            Box::new(if *done {
                tool.with_output(output)
            } else {
                tool.with_error(output).with_open(true)
            })
        }
        Turn::Reply(text, coming) => {
            let mut reply = Column::new().with_gap(s.s2);
            if !text.is_empty() {
                reply = reply.push_sized(MarkdownView::new(text).with_natural_size(true), rest());
            }
            if *coming {
                reply = reply.push(StatusPill::new(ActivityState::Working));
            } else if text.is_empty() {
                reply = reply.push(Text::new("Stopped").tone(Tone::Neutral));
            }
            Box::new(reply)
        }
        Turn::Ask {
            title,
            about,
            verdict,
            ..
        } => {
            let state = match verdict {
                Verdict::Waiting => ConfirmationState::Pending,
                Verdict::Approved => ConfirmationState::Approved,
                Verdict::Denied => ConfirmationState::Denied,
            };
            let card = shared(
                Confirmation::new(title, about)
                    .with_risk(RiskLevel::High)
                    .with_always_allowed(false)
                    .with_state(state),
            );
            if waiting(&thread.turns[i]) {
                approvals.borrow_mut().insert(i, card.clone());
            }
            Box::new(card)
        }
    }
}

pub struct Assistant {
    desk: Desk,
    columns: Shared<PageColumns>,
    list: Shared<List>,
    new: Shared<Button>,
    search: Shared<SearchField>,
    empty: Slot,
    order: Vec<u64>,
    open: Option<u64>,
    history: Shared<WidgetList<usize>>,
    turns: usize,
    streaming: bool,
    approvals: Approvals,
    again: Shared<Button>,
    offline: Slot,
    connect: Shared<Button>,
    model: Shared<ModelPicker>,
    attach: Shared<MenuButton>,
    input: Shared<PromptInput>,
    draft: Slot,
    staged: HashMap<u64, Vec<String>>,
}

impl Assistant {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let list = shared(
            List::new(vec![])
                .with_label("Threads")
                .with_variant(ListVariant::Inset),
        );
        let new = shared(Button::new("New thread"));
        let search = shared(
            SearchField::new()
                .with_label("Find a thread")
                .with_placeholder("Find a thread"),
        );
        let empty = slot(Space::fixed(0., 0.));
        let threads = Column::new()
            .with_gap(0.)
            .push_sized(padded(search.clone(), s.s3, s.s2), rest())
            .push_sized(empty.clone(), rest())
            .push_sized(list.clone(), Sizing::fill());
        let layers = Rc::new(RefCell::new(LayerStack::default()));
        let model = shared(
            ModelPicker::new(
                MODELS
                    .iter()
                    .map(|&(key, name, _)| ModelRoute::new("acme", "Acme", key, name))
                    .collect(),
            )
            .with_layers(layers.clone()),
        );
        let attach = shared(
            MenuButton::new(
                "Attach",
                desk.store
                    .borrow()
                    .files
                    .iter()
                    .filter(|f| f.what != Stored::Folder)
                    .map(|f| MenuItem::action(&f.name, &f.name)),
            )
            .with_layers(layers),
        );
        let approvals = Approvals::default();
        let again = shared(Button::new("Try again").with_variant(ButtonVariant::Ghost));
        let offline = slot(Space::fixed(0., 0.));
        let draft = slot(Space::fixed(0., 0.));
        let history = shared(WidgetList::new([], |_: &usize| Space::fill()));
        let talk = Column::new()
            .with_gap(0.)
            .push_sized(offline.clone(), rest())
            .push_sized(history.clone(), Sizing::fill())
            .push_sized(padded(draft.clone(), s.s4, s.s3), rest());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Assistant", threads)
                        .with_tools(new.clone())
                        .with_width(280., 340., 480.),
                )
                .column(
                    PageColumn::new("", Container::new(talk).with_max_width(820.).with_fill())
                        .with_width(360., 720., 2000.),
                ),
        );
        let view = Self {
            desk,
            columns: columns.clone(),
            list,
            new,
            search,
            empty,
            order: vec![],
            open: None,
            history,
            turns: 0,
            streaming: false,
            approvals,
            again,
            offline,
            connect: shared(Button::new("Reconnect")),
            model,
            attach,
            input: shared(PromptInput::new()),
            draft,
            staged: HashMap::new(),
        };
        (view, columns)
    }

    fn show(&mut self, thread: &Thread) {
        let id = thread.id;
        if self.open == Some(id) {
            return;
        }
        if let Some(old) = self.open.replace(id) {
            self.staged
                .insert(old, self.input.borrow().attachments().to_vec());
        }
        self.approvals.borrow_mut().clear();
        self.model
            .borrow_mut()
            .set_selection("acme", thread.model, "");
        self.turns = 0;
        self.streaming = false;
        self.input = shared(
            PromptInput::new()
                .with_label("Ask the assistant")
                .with_placeholder("Ask the assistant")
                .with_value(&thread.draft)
                .with_attachments(self.staged.remove(&id).unwrap_or_default())
                .with_tool(self.attach.clone())
                .with_model_selector(self.model.clone()),
        );
        put(&self.draft, self.input.clone());
        let store = self.desk.store.clone();
        let approvals = self.approvals.clone();
        let again = self.again.clone();
        let make = move |&i: &usize| -> Box<dyn Widget> {
            let data = store.borrow();
            let Some(thread) = data.threads.iter().find(|t| t.id == id) else {
                return Box::new(Space::fill());
            };
            let s = space();
            let row: Box<dyn Widget> = if thread.turns.is_empty() {
                Box::new(EmptyState::new(
                    "What would you like to know?",
                    "Ask about today’s calendar, draft a mail or request a code example.",
                ))
            } else if i == thread.turns.len() {
                Box::new(Row::new().push(again.clone()))
            } else {
                turn_view(thread, i, &approvals)
            };
            Box::new(padded(row, s.s4, s.s1))
        };
        *self.history.borrow_mut() = WidgetList::new([], make)
            .with_label("Conversation")
            .with_reading_position(ReadingPosition::open(None));
        self.sync(thread);
        self.list
            .borrow_mut()
            .set_selected_id(Some(&id.to_string()));
    }

    fn sync(&mut self, thread: &Thread) {
        let count = thread.turns.len();
        let coming = !thread.coming.is_empty();
        self.columns.borrow_mut().set_title(1, &thread.title);
        self.input.borrow_mut().set_generating(coming);
        let mut history = self.history.borrow_mut();
        if count != self.turns || !coming {
            let retry = !coming && !thread.turns.iter().any(waiting);
            history.set_keys(0..count + usize::from(retry));
            if count != self.turns {
                history.invalidate(&self.turns);
                history.jump_to_latest();
            }
        }
        if self.streaming && count > 0 {
            history.invalidate(&(count - 1));
        }
        self.turns = count;
        self.streaming = coming;
    }

    fn send(&mut self, id: u64, question: Submission) {
        let mut data = self.desk.store.borrow_mut();
        let files: Vec<_> = question
            .attachments
            .iter()
            .filter_map(|name| {
                data.files
                    .iter()
                    .find(|f| f.name == *name)
                    .map(|f| Attached::new(name, f.bytes))
            })
            .collect();

        if !data.online
            || files.len() != question.attachments.len()
            || !data.ask_with(id, &question.text, files)
        {
            self.desk.trouble(if !data.online {
                "Reconnect to ask the assistant."
            } else {
                "Could not send. Check the thread and attachments."
            });
            {
                let mut input = self.input.borrow_mut();
                input.set_value(question.text);
                for name in question.attachments {
                    input.add_attachment(name);
                }
            }
        }
    }

    fn retry(&self, id: u64) {
        let mut data = self.desk.store.borrow_mut();
        let Some(thread) = data.thread_mut(id) else {
            return;
        };
        let Some((text, files)) = thread.turns.iter().rev().find_map(|t| match t {
            Turn::Me { text, files, .. } => Some((text.clone(), files.clone())),
            _ => None,
        }) else {
            return;
        };
        if !data.online || !data.ask_with(id, &text, files) {
            self.desk
                .trouble("Could not try again. Check your connection.");
        }
    }
}

impl Screen for Assistant {
    fn react(&mut self, root: &mut Root, _event: &Event) {
        if self.new.borrow_mut().was_clicked() {
            let id = self.desk.store.borrow_mut().new_thread();
            self.search.borrow_mut().set_value("");
            self.refresh();
            self.desk.go(Target::Thread(id));
            return;
        }
        if self.search.borrow_mut().take_changed() {
            self.refresh();
            root.repaint();
        }
        if self.list.borrow_mut().was_activated() {
            if let Some(&id) = self
                .list
                .borrow()
                .selected_index()
                .and_then(|i| self.order.get(i))
            {
                self.desk.go(Target::Thread(id));
            }
        }
        if self.connect.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().set_online(true);
            root.repaint();
        }
        let Some(id) = self.open else { return };
        if let Some(pick) = self.model.borrow_mut().take_changed() {
            if let Some(&(key, _, _)) = MODELS.iter().find(|m| m.0 == pick.model) {
                if let Some(thread) = self.desk.store.borrow_mut().thread_mut(id) {
                    thread.model = key;
                }
            }
        }
        if let Some(name) = self.attach.borrow_mut().take_activated() {
            let mut input = self.input.borrow_mut();
            if !input.attachments().contains(&name) {
                input.add_attachment(name);
            }
            root.repaint();
        }
        let question = self.input.borrow_mut().take_submitted();
        if let Some(question) = question {
            self.send(id, question);
        } else if self.again.borrow_mut().was_clicked() {
            self.retry(id);
        } else if self.input.borrow_mut().take_stop_requested() {
            self.desk.store.borrow_mut().stop(id);
            self.desk.say("Stopped", None);
        }
        let mut data = self.desk.store.borrow_mut();
        self.approvals.borrow_mut().retain(|&i, card| {
            let Some(decision) = card.borrow_mut().take_decision() else {
                return true;
            };
            let yes = decision == Decision::Approve;
            if yes && !data.online {
                self.desk.trouble("Reconnect before sending mail.");
                self.history.borrow_mut().invalidate(&i);
            } else if data.decide(id, i, yes) {
                if yes {
                    self.desk.say("Mail sent", None);
                }
            } else {
                self.desk.trouble("This request is no longer available.");
                self.history.borrow_mut().invalidate(&i);
            }
            root.repaint();
            false
        });
        if let Some(thread) = data.thread_mut(id) {
            let input = self.input.borrow();
            if thread.draft != input.value() {
                thread.draft = input.value().to_owned();
            }
        }
    }

    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        let current = data
            .threads
            .iter()
            .find(|t| Some(t.id) == self.open)
            .or_else(|| data.threads.first());
        let query = self.search.borrow().value().to_lowercase();
        let mut threads: Vec<_> = data
            .threads
            .iter()
            .filter(|t| t.title.to_lowercase().contains(&query))
            .collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.at));
        self.order = threads.iter().map(|t| t.id).collect();
        let rows = threads
            .iter()
            .map(|t| {
                let detail = if t.turns.iter().any(waiting) {
                    "Needs approval".into()
                } else if !t.coming.is_empty() {
                    "Writing…".into()
                } else {
                    t.at.short()
                };
                ListRowItem::new(t.id.to_string(), &t.title)
                    .with_description(detail)
                    .with_selected(Some(t.id) == self.open)
            })
            .collect();
        self.list.borrow_mut().set_items(rows);
        let s = space();
        if threads.is_empty() {
            let words = if data.threads.is_empty() {
                "Start your first thread."
            } else {
                "No matching threads."
            };
            put(
                &self.empty,
                padded(Text::new(words).tone(Tone::Neutral), s.s4, s.s3),
            );
        } else {
            put(&self.empty, Space::fixed(0., 0.));
        }
        if data.online {
            put(&self.offline, Space::fixed(0., 0.));
        } else {
            let line = Row::new()
                .with_gap(s.s2)
                .push_sized(Text::new("Offline · Drafts are kept"), rest())
                .push(self.connect.clone());
            put(&self.offline, padded(line, s.s4, s.s2));
        }
        if let Some(thread) = current {
            if self.open != Some(thread.id) {
                self.show(thread);
            } else {
                self.sync(thread);
            }
        }
    }

    fn open(&mut self, target: &Target) {
        if let Target::Thread(id) = target {
            let store = self.desk.store.clone();
            let data = store.borrow();
            if let Some(thread) = data.threads.iter().find(|t| t.id == *id) {
                self.show(thread);
                self.columns.borrow_mut().show(1);
            } else {
                self.desk.trouble("This thread is no longer available.");
            }
        }
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() > 0
    }
}
