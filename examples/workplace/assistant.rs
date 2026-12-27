//! The assistant. Each thread owns a draft. Only the visible turns need widgets.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// The frame delivers words even when another place is open. Re-arm after pointer
/// events too, and stop the clock when offline or when the last answer finishes.
pub fn advance(desk: &Desk, root: &mut Root, event: &Event, elapsed: &mut f32) {
    super::autopilot::advance(desk, root, event);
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

pub(super) type Approvals = Rc<RefCell<HashMap<usize, Shared<Confirmation>>>>;

pub(super) fn turn_view(
    thread: &Thread,
    i: usize,
    approvals: Option<&Approvals>,
    stopped: bool,
) -> Box<dyn Widget> {
    let s = space();
    match &thread.turns[i] {
        Turn::Me { text, files, .. } => {
            let mut body = Column::new().with_gap(s.s1).push(Text::new(text));
            if !files.is_empty() {
                body = body.push(AttachmentTray::new(files.iter().enumerate().map(
                    |(index, file)| {
                        AttachmentItem::new(index.to_string(), &file.name).with_size(file.bytes)
                    },
                )));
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
            if *coming && approvals.is_none() {
                reply = reply.push(Text::new("Answer in progress when opened").tone(Tone::Neutral));
            } else if *coming {
                reply = reply.push(StatusPill::new(ActivityState::Working));
            } else if stopped {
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
            let Some(approvals) = approvals else {
                return Box::new(
                    Column::new()
                        .with_gap(s.s1)
                        .push(Text::new(title).weight(FontWeight::Medium))
                        .push(Text::new(about))
                        .push(Text::new(state.label()).tone(Tone::Neutral)),
                );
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
    sessions: Shared<Button>,
    transcript: Shared<IconButton>,
    access: Shared<IconButton>,
    models: Shared<IconButton>,
    autopilot: Shared<Button>,
    search: Shared<SearchField>,
    empty: Slot,
    order: Vec<u64>,
    open: Option<u64>,
    history: Shared<WidgetList<usize>>,
    turns: usize,
    streaming: bool,
    approvals: Approvals,
    stopped: Rc<RefCell<HashSet<(u64, usize)>>>,
    files: HashMap<u64, Attached>,
    again: Shared<Button>,
    offline: Slot,
    warning: Slot,
    connect: Shared<Button>,
    model: Shared<ModelPicker>,
    attach: Shared<MenuButton>,
    input: Shared<PromptInput>,
    draft: Slot,
    staged: HashMap<u64, Vec<Attached>>,
    layers: Rc<RefCell<LayerStack>>,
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
        let autopilot = shared(Button::new("Autopilot"));
        let access = shared(
            IconButton::new(IconName::Lock, "Tool access").with_variant(IconButtonVariant::Ghost),
        );
        let models = shared(IconButton::new(IconName::Settings, "Model settings"));
        let sessions = shared(Button::new("Sessions"));
        let transcript = shared(
            IconButton::new(IconName::Note, "Transcript").with_variant(IconButtonVariant::Ghost),
        );
        let search = shared(
            SearchField::new()
                .with_label("Find a thread")
                .with_placeholder("Search threads"),
        );
        let empty = slot(Space::fixed(0., 0.));
        let threads = Column::new()
            .with_gap(0.)
            .push_sized(
                padded(
                    Row::new()
                        .with_gap(s.s2)
                        .push_sized(sessions.clone(), rest())
                        .push_sized(autopilot.clone(), rest())
                        .push(models.clone()),
                    s.s3,
                    s.s1,
                ),
                rest(),
            )
            .push_sized(padded(search.clone(), s.s3, s.s2), rest())
            .push_sized(empty.clone(), rest())
            .push_sized(list.clone(), Sizing::fill());
        let layers = Rc::new(RefCell::new(LayerStack::default()));
        let model = shared(ModelPicker::new(vec![]).with_layers(layers.clone()));
        let attach = shared(MenuButton::new("Attach", []));
        let approvals = Approvals::default();
        let again = shared(Button::new("Try again").with_variant(ButtonVariant::Ghost));
        let warning = slot(Space::fixed(0., 0.));
        let offline = slot(Space::fixed(0., 0.));
        let draft = slot(Space::fixed(0., 0.));
        let history = shared(WidgetList::new([], |_: &usize| Space::fill()));
        let talk = Column::new()
            .with_gap(0.)
            .push_sized(offline.clone(), rest())
            .push_sized(history.clone(), Sizing::fill())
            .push_sized(warning.clone(), rest())
            .push_sized(padded(draft.clone(), s.s4, s.s3), rest());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Assistant", threads)
                        .with_tools(
                            Row::new()
                                .with_gap(s.s2)
                                .push(access.clone())
                                .push(new.clone()),
                        )
                        .with_width(280., 340., 480.),
                )
                .column(
                    PageColumn::new("", Container::new(talk).with_max_width(820.).with_fill())
                        .with_tools(transcript.clone())
                        .with_width(360., 720., 2000.),
                ),
        );
        let view = Self {
            desk,
            columns: columns.clone(),
            list,
            new,
            sessions,
            transcript,
            access,
            models,
            autopilot,
            search,
            empty,
            order: vec![],
            open: None,
            history,
            turns: 0,
            streaming: false,
            approvals,
            stopped: Rc::default(),
            files: HashMap::new(),
            again,
            offline,
            warning,
            connect: shared(Button::new("Reconnect")),
            model,
            attach,
            layers,
            input: shared(PromptInput::new()),
            draft,
            staged: HashMap::new(),
        };
        (view, columns)
    }

    fn routes(&self, thread: &Thread) {
        let mut model = self.model.borrow_mut();
        model.set_options(self.desk.store.borrow().models.routes(&thread.model));
        model.set_selection(super::models::provider_id(&thread.model), &thread.model, "");
    }

    fn show(&mut self, thread: &Thread) {
        let id = thread.id;
        if self.open == Some(id) {
            return;
        }
        self.open = Some(id);
        put(&self.warning, Space::fixed(0., 0.));
        self.approvals.borrow_mut().clear();
        self.routes(thread);
        self.turns = 0;
        self.streaming = false;
        self.input = shared(
            PromptInput::new()
                .with_label("Ask the assistant")
                .with_placeholder("Ask a question…")
                .with_value(&thread.draft)
                .with_attachments(
                    self.staged
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .map(|file| file.name.clone()),
                )
                .with_tool(self.attach.clone())
                .with_model_selector(self.model.clone()),
        );
        put(&self.draft, self.input.clone());
        let store = self.desk.store.clone();
        let approvals = self.approvals.clone();
        let stopped = self.stopped.clone();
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
                turn_view(
                    thread,
                    i,
                    Some(&approvals),
                    stopped.borrow().contains(&(id, i)),
                )
            };
            Box::new(padded(row, s.s4, s.s1))
        };
        *self.history.borrow_mut() = WidgetList::new([], make)
            .with_label("Conversation")
            .with_reading_position(ReadingPosition::open(None));
        self.sync(thread);
        // Open a saved answer at its question. A live answer follows the end
        // until the reader scrolls back. Pending decisions take priority.
        if let Some(i) = thread.turns.iter().position(waiting) {
            self.history.borrow_mut().scroll_to(&i, RowAlign::End);
        } else if !self.streaming {
            if let Some(i) = thread
                .turns
                .iter()
                .rposition(|turn| matches!(turn, Turn::Me { .. }))
            {
                self.history.borrow_mut().scroll_to(&i, RowAlign::Start);
            }
        }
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
        let files = self.staged.remove(&id).unwrap_or_default();
        if data.online && data.ask_with(id, &question.text, files.clone()) {
            return;
        }
        self.desk.trouble(if data.online {
            "Could not send. Check the thread and try again."
        } else {
            "Question kept. Reconnect to send it."
        });
        let mut input = self.input.borrow_mut();
        input.set_value(question.text);
        for file in &files {
            input.add_attachment(&file.name);
        }
        self.staged.insert(id, files);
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
        if self.autopilot.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("autopilot", 0));
            return;
        }
        if self.access.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("tool-access", 0));
        }
        if self.models.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("models", 0));
            return;
        }
        if self.sessions.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("sessions", 0));
            return;
        }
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
        if self.transcript.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("transcript", id));
            return;
        }
        if let Some(pick) = self.model.borrow_mut().take_changed() {
            let mut data = self.desk.store.borrow_mut();
            if let Some(thread) = data.thread_mut(id) {
                thread.model = pick.model;
                data.changed();
            }
        }
        let picked = self
            .attach
            .borrow_mut()
            .take_activated()
            .and_then(|key| key.parse::<u64>().ok());
        if let Some(key) = picked {
            if let Some(file) = self.files.get(&key) {
                let mut input = self.input.borrow_mut();
                if let Err(why) = file.check(input.attachments().len()) {
                    put(
                        &self.warning,
                        padded(Text::new(why).tone(Tone::Warning), space().s4, 0.),
                    );
                } else if !input.attachments().contains(&file.name) {
                    put(&self.warning, Space::fixed(0., 0.));
                    self.staged.entry(id).or_default().push(file.clone());
                    input.add_attachment(&file.name);
                }
            }
            root.repaint();
        }
        let question = self.input.borrow_mut().take_submitted();
        if let Some(question) = question {
            put(&self.warning, Space::fixed(0., 0.));
            self.send(id, question);
        } else if self.again.borrow_mut().was_clicked() {
            self.retry(id);
        } else if self.input.borrow_mut().take_stop_requested() {
            if let Some(i) = self.turns.checked_sub(1) {
                self.stopped.borrow_mut().insert((id, i));
            }
            self.desk.store.borrow_mut().stop(id);
            root.repaint();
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
        let input = self.input.borrow();
        if let Some(files) = self.staged.get_mut(&id) {
            let before = files.len();
            files.retain(|file| input.attachments().contains(&file.name));
            if before != files.len() {
                put(&self.warning, Space::fixed(0., 0.));
            }
        }
        if let Some(thread) = data.thread_mut(id) {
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
        if current.is_none() && self.open.take().is_some() {
            self.columns.borrow_mut().show(0);
            self.columns.borrow_mut().set_title(1, "");
            self.history.borrow_mut().set_keys([]);
            put(&self.draft, Space::fixed(0., 0.));
        }
        if let Some(thread) = current {
            if self.open != Some(thread.id) {
                self.show(thread);
            } else {
                self.routes(thread);
                self.sync(thread);
            }
        }
    }

    fn open(&mut self, target: &Target) {
        // A file may have been renamed or moved while this screen was away.
        let store = self.desk.store.clone();
        let data = store.borrow();
        let files = data.files.iter().filter(|f| f.what != Stored::Folder);
        let mut names = HashSet::new();
        let duplicates: HashSet<_> = files
            .clone()
            .filter_map(|file| {
                let name = file.name.as_str();
                (!names.insert(name)).then_some(name)
            })
            .collect();
        self.files.clear();
        let items = files.map(|file| {
            let label = if duplicates.contains(file.name.as_str()) {
                data.path(Some(file.id))
                    .iter()
                    .map(|entry| entry.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            } else {
                file.name.clone()
            };
            self.files
                .insert(file.id, Attached::new(&label, file.bytes));
            MenuItem::action(file.id.to_string(), label)
        });
        *self.attach.borrow_mut() =
            MenuButton::new("Attach", items).with_layers(self.layers.clone());
        if let Target::Thread(id) = target {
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
