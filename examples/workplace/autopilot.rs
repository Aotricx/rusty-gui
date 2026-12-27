//! A simulated background job. Only the person reviewing the draft can create a note.
use super::{data::*, parts::*};
use rusty_gui::{prelude::*, untrusted::display_text};

const CHECKLIST: u64 = 301;
const JOB_MS: f32 = 3500.;

#[derive(Default, PartialEq, Eq)]
enum Run {
    Running,
    Paused,
    #[default]
    Stopped,
}

#[derive(Default)]
enum Schedule {
    #[default]
    Ask,
    Checking(f32),
    Declined,
    Found(String),
}

#[derive(Default)]
enum Draft {
    #[default]
    Cancelled,
    Revising(f32),
    Ready(String),
    Saved(u64),
    Missing,
}

#[derive(Default)]
pub struct Work {
    run: Run,
    schedule: Schedule,
    draft: Draft,
    checklist: String,
    read: bool,
    write: bool,
}

pub fn sample() -> Work {
    Work {
        run: Run::Running,
        schedule: Schedule::Ask,
        draft: Draft::Ready("The frames are up and the lighting check is complete. Before opening, pick up the bell and check the remaining wall texts.".into()),
        checklist: "Two items remain. The bell is at gate 4 and two wall texts still need a final read.".into(),
        read: true,
        write: true,
    }
}

impl Work {
    fn pending(&self) -> bool {
        self.run == Run::Running
            && (matches!(self.schedule, Schedule::Checking(_))
                || self.read && self.write && matches!(self.draft, Draft::Revising(_)))
    }
    fn draft_status(&self) -> &'static str {
        match self.draft {
            Draft::Saved(_) => "Saved",
            Draft::Cancelled => "Cancelled",
            Draft::Missing => "Checklist unavailable",
            Draft::Revising(_) if !self.read || !self.write => "Access needed",
            Draft::Revising(_) if self.run == Run::Paused => "Paused",
            Draft::Revising(_) => "Revising",
            Draft::Ready(_) => "Ready for review",
        }
    }
    fn stop(&mut self) {
        self.run = Run::Stopped;
        if matches!(self.draft, Draft::Revising(_)) {
            self.draft = Draft::Cancelled;
        }
        if matches!(self.schedule, Schedule::Checking(_)) {
            self.schedule = Schedule::Ask;
        }
    }
    fn toggle(&mut self) {
        if self.run == Run::Running {
            self.run = Run::Paused;
        } else {
            if matches!(self.draft, Draft::Cancelled | Draft::Missing) {
                self.draft = Draft::Revising(JOB_MS);
            }
            self.run = Run::Running;
        }
    }
}

impl Data {
    fn check_schedule(&mut self) {
        let entries: Vec<_> = self
            .events_between(today(), today())
            .into_iter()
            .filter(|event| event.calendar == 0)
            .map(|event| {
                let time = if event.all_day {
                    "All day".into()
                } else {
                    event.from.short()
                };
                format!("{time}  ·  {}", display_text(&event.title))
            })
            .collect();
        self.autopilot.schedule = Schedule::Found(if entries.is_empty() {
            "No visible work events today.".into()
        } else {
            entries.join("\n")
        });
        self.changed();
    }

    fn revise_handover(&mut self) {
        let Some(note) = self.note(CHECKLIST) else {
            self.autopilot.draft = Draft::Missing;
            self.changed();
            return;
        };
        let open: Vec<_> = note
            .source
            .lines()
            .filter_map(|l| l.trim().strip_prefix("- [ ] "))
            .map(|line| format!("- {}", display_text(line)))
            .collect();
        let finding = if open.is_empty() {
            "No unchecked items remain.".to_owned()
        } else {
            open.join("\n")
        };
        self.autopilot.draft = Draft::Ready(format!("Still to do before opening\n\n{finding}"));
        self.autopilot.checklist = finding;
        self.changed();
    }

    fn save_handover(&mut self, body: &str) -> u64 {
        let source = format!("# Opening handover\n\n{body}");
        let id = self.new_note("Private");
        self.write_note(id, &source);
        self.autopilot.draft = Draft::Saved(id);
        let previous = body.to_owned();
        self.undoable(move |data| {
            // A later edit belongs to the person who made it.
            if data
                .note(id)
                .is_some_and(|note| note.source == source && note.shared.is_empty())
            {
                data.notes.retain(|note| note.id != id);
                if matches!(data.autopilot.draft, Draft::Saved(saved) if saved == id) {
                    data.autopilot.draft = Draft::Ready(previous);
                }
            }
        })
    }
}

/// The assistant's clock also reaches us when the user leaves the page.
pub fn advance(desk: &Desk, root: &mut Root, event: &Event) {
    let mut data = desk.store.borrow_mut();
    if !data.online || !data.autopilot.pending() {
        return;
    }
    if let Event::Tick { dt_ms } = event {
        if let Schedule::Checking(left) = &mut data.autopilot.schedule {
            *left -= dt_ms;
            if *left <= 0. {
                data.check_schedule();
                root.repaint();
            }
        }
        if data.autopilot.read && data.autopilot.write {
            if let Draft::Revising(left) = &mut data.autopilot.draft {
                *left -= dt_ms;
                if *left <= 0. {
                    data.revise_handover();
                    root.repaint();
                }
            }
        }
    }
    if data.autopilot.pending() {
        root.request_tick();
    }
}

pub struct Autopilot {
    desk: Desk,
    columns: Shared<PageColumns>,
    tabs: Shared<Tabs>,
    toggle: Shared<Button>,
    stop: Shared<Button>,
    header: Slot,
    body: Slot,
    question: Shared<Confirmation>,
    editor: Shared<TextEditor>,
    loaded: bool,
    accept: Shared<Button>,
    revise: Shared<Button>,
    open: Shared<Button>,
    read: Shared<Switch>,
    write: Shared<Switch>,
    details: Shared<Button>,
    expanded: bool,
}

fn calendar_question() -> Confirmation {
    Confirmation::new(
        "Check today’s calendar?",
        "Read the times and titles of visible Work events once, then list them in Findings.",
    )
    .with_always_allowed(false)
}

impl Autopilot {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let tabs = shared(
            Tabs::new(
                [
                    "Overview",
                    "Questions",
                    "Tasks",
                    "Review",
                    "Findings",
                    "Access",
                ]
                .map(|name| TabItem::new(name, name))
                .to_vec(),
            )
            .with_label("Autopilot sections")
            .with_natural_widths(),
        );
        let header = slot(Space::fill());
        let body = slot(Space::fill());
        let content = Column::new()
            .with_gap(space().s5)
            .push_sized(header.clone(), rest())
            .push_sized(tabs.clone(), rest())
            .push_sized(body.clone(), rest());
        let columns = beyond(PageColumn::new(
            "Autopilot",
            Scrollable::new(page(content, 800.)),
        ));
        let screen = Self {
            desk,
            columns: columns.clone(),
            tabs,
            header,
            body,
            toggle: shared(Button::new("Pause")),
            stop: shared(Button::new("Stop")),
            question: shared(calendar_question()),
            loaded: false,
            editor: shared(TextEditor::new().with_label("Handover draft")),
            accept: main_button("Accept"),
            revise: shared(Button::new("Send back")),
            open: shared(Button::new("Open note")),
            read: shared(Switch::new("Read opening checklist").with_trailing()),
            expanded: false,
            details: shared(Button::new("Show access details").with_variant(ButtonVariant::Ghost)),
            write: shared(Switch::new("Draft private notes").with_trailing()),
        };
        (screen, columns)
    }

    fn review(&self, data: &Data) -> Column {
        let s = space();
        let work = &data.autopilot;
        let mut page = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new("Opening handover"));
        match &work.draft {
            Draft::Ready(_) => {
                page = page.push_sized(
                    self.editor.clone(),
                    rest().with_height(Length::Fixed(s.s8 * 5.)),
                );
                let hint = if work.run == Run::Stopped {
                    "Accept saves your edits as a private note."
                } else {
                    "Accept saves a private note. Send back replaces your draft with unchecked items."
                };
                page = page.push(Text::new(hint).tone(Tone::Neutral));
                let mut actions = Row::new().with_gap(s.s2).push(self.accept.clone());
                if work.run != Run::Stopped {
                    actions = actions.push(self.revise.clone());
                }
                page.push(actions)
            }
            Draft::Saved(id) if data.note(*id).is_some() => page
                .push(Text::new("Saved to Notes"))
                .push(self.open.clone()),
            Draft::Saved(_) => page.push(Text::new("The saved note was removed.")),
            _ => page.push(Text::new(work.draft_status())),
        }
    }

    fn tasks(&self, data: &Data) -> Column {
        use ActivityState::*;
        let work = &data.autopilot;
        let active = if data.online && work.run == Run::Running {
            Working
        } else {
            Queued
        };
        let draft = match work.draft {
            Draft::Revising(_) if work.read && work.write => active,
            Draft::Cancelled => Idle,
            Draft::Missing => Failed,
            Draft::Saved(_) => Done,
            _ => NeedsInput,
        };
        let schedule = match work.schedule {
            Schedule::Ask => NeedsInput,
            Schedule::Checking(_) => active,
            Schedule::Declined => Idle,
            Schedule::Found(_) => Done,
        };
        let tasks = TaskList::new(vec![
            TaskItem::new("Read the opening checklist", Done),
            TaskItem::new("Prepare the handover", draft),
            TaskItem::new("Check today’s work events", schedule),
        ])
        .with_title("Opening preparations");
        Column::new()
            .with_gap(space().s3)
            .push_sized(tasks, rest())
            .push(SectionTitle::new("Handover"))
            .push(Text::new(work.draft_status()))
    }
}

impl Screen for Autopilot {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let explain = self.details.borrow_mut().was_clicked();
        if explain {
            self.expanded = !self.expanded;
            self.details.borrow_mut().set_label(if self.expanded {
                "Hide access details"
            } else {
                "Show access details"
            });
        }
        if self.tabs.borrow_mut().take_changed() || explain {
            self.refresh();
            root.repaint();
            return;
        }
        let mut data = self.desk.store.borrow_mut();
        let work = &mut data.autopilot;
        let read = self.read.borrow().is_checked();
        let write = self.write.borrow().is_checked();
        if self.toggle.borrow_mut().was_clicked() {
            work.toggle();
        } else if self.stop.borrow_mut().was_clicked() {
            work.stop();
            if matches!(work.schedule, Schedule::Ask) {
                *self.question.borrow_mut() = calendar_question();
            }
        } else if let Some(answer) = self.question.borrow_mut().take_decision() {
            work.schedule = if answer == Decision::Approve {
                Schedule::Checking(JOB_MS)
            } else {
                Schedule::Declined
            };
        } else if (read, write) != (work.read, work.write) {
            work.read = read;
            work.write = write;
        } else if self.revise.borrow_mut().was_clicked() {
            work.draft = Draft::Revising(JOB_MS);
        } else if self.accept.borrow_mut().was_clicked() {
            let editor = self.editor.borrow();
            let body = editor.value().trim();
            if body.is_empty() {
                self.desk.trouble("Write a handover before saving.");
            } else if matches!(work.draft, Draft::Ready(_)) {
                let undo = data.save_handover(body);
                self.desk.say("Handover saved to Notes", Some(undo));
            }
            return;
        } else if self.open.borrow_mut().was_clicked() {
            if let Draft::Saved(id) = work.draft {
                self.desk.go(Target::Note(id));
            }
            return;
        } else {
            return;
        }
        data.changed();
        root.repaint();
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let work = &data.autopilot;
        let s = space();
        // Keep local edits and the caret through section changes and background updates.
        if let Draft::Ready(text) = &work.draft {
            if !self.loaded {
                self.editor.borrow_mut().set_value(text);
                self.loaded = true;
            }
        } else {
            self.loaded = false;
        }
        self.read.borrow_mut().set_checked(work.read);
        self.write.borrow_mut().set_checked(work.write);
        let (state, action) = match work.run {
            Run::Running if !data.online => ("Offline", "Pause"),
            Run::Running => ("Running", "Pause"),
            Run::Paused => ("Paused", "Resume"),
            Run::Stopped => ("Stopped", "Start"),
        };
        self.toggle.borrow_mut().set_label(action);
        let mut header = Row::new()
            .with_gap(s.s2)
            .push_sized(SectionTitle::new(state), rest())
            .push(self.toggle.clone());
        if work.run != Run::Stopped {
            header = header.push(self.stop.clone());
        }
        put(&self.header, header);
        let page = Column::new().with_gap(s.s3);
        let tabs = self.tabs.borrow();
        let section = match tabs.selected().unwrap_or("Overview") {
            "Questions" => match work.schedule {
                Schedule::Ask if work.run == Run::Stopped => {
                    page.push(Text::new("Start Autopilot to answer questions."))
                }
                Schedule::Ask => page.push_sized(self.question.clone(), rest()),
                Schedule::Declined => page.push(Text::new("Calendar access declined.")),
                Schedule::Checking(_) => {
                    page.push(Text::new("Calendar check approved for this run."))
                }
                Schedule::Found(_) => page.push(Text::new(
                    "Calendar checked. See Findings for today’s events.",
                )),
            },
            "Tasks" => self.tasks(&data),
            "Review" => self.review(&data),
            "Findings" => {
                let page = page
                    .push(SectionTitle::new("Opening checklist"))
                    .push(Text::new(&work.checklist));
                if let Schedule::Found(events) = &work.schedule {
                    page.push(SectionTitle::new("Today's schedule"))
                        .push(Text::new(events))
                } else {
                    page
                }
            }
            "Access" => {
                let page = page
                    .push(SectionTitle::new("Allowed in the background"))
                    .push_sized(self.read.clone(), rest())
                    .push_sized(self.write.clone(), rest())
                    .push(Text::new(
                        "Turn either off to hold revisions. You decide when to save a note.",
                    ))
                    .push(self.details.clone());
                if self.expanded {
                    page.push(SectionTitle::new("Work calendar"))
                        .push(Text::new(
                            "Each check needs approval. Only times and titles appear in Findings.",
                        ))
                        .push(SectionTitle::new("Notes"))
                        .push(Text::new(
                            "Only unchecked items are copied. The checklist stays intact.",
                        ))
                } else {
                    page
                }
            }
            _ => {
                let asked = matches!(work.schedule, Schedule::Ask) && work.run != Run::Stopped;
                let ready = matches!(work.draft, Draft::Ready(_));
                let counts = Grid::fitting(132.)
                    .with_gap(s.s3)
                    .push(StatTile::new("Questions", usize::from(asked).to_string()))
                    .push(StatTile::new("For review", usize::from(ready).to_string()));
                let mut page = page
                    .push(SectionTitle::new("Exhibition opening"))
                    .push(Text::new(
                        "Prepare a handover for the next shift using the opening checklist.",
                    ))
                    .push_sized(counts, rest())
                    .push(SectionTitle::new("Opening handover"))
                    .push(Text::new(work.draft_status()));
                if asked {
                    page = page
                        .push(SectionTitle::new("Calendar permission"))
                        .push(Text::new(
                            "Open Questions to decide whether to include today’s work events.",
                        ));
                }
                page
            }
        };
        put(&self.body, section);
    }
}
