//! Decisions apply to one tool in one folder. A one-off action never becomes a grant.
use super::{chat::day_and_time, data::*, parts::*};
use rusty_gui::{prelude::*, untrusted::display_text};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Read,
    Write,
    Mail,
}
impl Tool {
    fn title(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Write => "Write",
            Self::Mail => "Send mail",
        }
    }
}
struct Record {
    tool: Tool,
    folder: Option<u64>,
    name: String,
    decision: Decision,
    by: usize,
    when: At,
    revoked: Option<At>,
}
impl Record {
    fn applies(&self) -> bool {
        self.folder.is_some() && self.decision != Decision::Approve && self.revoked.is_none()
    }
}
#[derive(Default)]
pub struct Permissions(Vec<Record>);
pub fn sample() -> Permissions {
    Permissions(vec![
        Record {
            tool: Tool::Read,
            folder: Some(403),
            name: "Templates".into(),
            decision: Decision::AlwaysAllow,
            by: ME,
            when: at(-2, 14, 10),
            revoked: None,
        },
        Record {
            tool: Tool::Write,
            folder: Some(402),
            name: "Press".into(),
            decision: Decision::Deny,
            by: ME,
            when: at(-1, 9, 14),
            revoked: None,
        },
        Record {
            tool: Tool::Read,
            folder: Some(401),
            name: "Exhibition".into(),
            decision: Decision::Approve,
            by: ME,
            when: at(0, 9, 51),
            revoked: None,
        },
    ])
}
fn path_name(data: &Data, id: u64) -> String {
    data.path(Some(id))
        .iter()
        .map(|p| display_text(&p.name))
        .collect::<Vec<_>>()
        .join(" / ")
}
impl Data {
    pub(super) fn record_mail_decision(&mut self, yes: bool) {
        self.tool_access.0.push(Record {
            tool: Tool::Mail,
            folder: None,
            name: String::new(),
            decision: if yes {
                Decision::Approve
            } else {
                Decision::Deny
            },
            by: ME,
            when: now(),
            revoked: None,
        });
    }
    fn permission(&self, id: u64, tool: Tool) -> Option<Decision> {
        self.tool_access
            .0
            .iter()
            .rev()
            .find(|r| r.folder == Some(id) && r.tool == tool && r.applies())
            .map(|r| r.decision)
    }
    fn revoke(&mut self, index: usize) {
        if let Some(r) = self.tool_access.0.get_mut(index).filter(|r| r.applies()) {
            r.revoked = Some(now());
            self.changed();
        }
    }
    fn save_checklist(&mut self, folder: u64) -> Option<u64> {
        const TEXT: &str =
            "Opening checklist\n\n- Check the lights\n- Put out the maps\n- Open the doors";
        if !self.can_store(TEXT.len() as u64) {
            return None;
        }
        let id = self.id();
        let mut name = "Opening checklist.txt".to_string();
        let mut n = 1;
        while self
            .files
            .iter()
            .any(|f| f.parent == Some(folder) && f.name == name)
        {
            n += 1;
            name = format!("Opening checklist {n}.txt");
        }
        self.files.push(Entry {
            id,
            parent: Some(folder),
            name,
            what: Stored::Words(TEXT.into()),
            bytes: TEXT.len() as u64,
            by: ME,
            changed: now(),
        });
        Some(self.undoable(move |data| data.files.retain(|f| f.id != id)))
    }
}
pub struct Access {
    desk: Desk,
    columns: Shared<PageColumns>,
    folders: Vec<(u64, String)>,
    picker: Shared<PickList>,
    actions: [Shared<Button>; 2],
    details: Slot,
    history: Slot,
    revoke: Vec<(usize, Shared<Button>)>,
    pending: Option<(u64, Tool, Shared<Confirmation>)>,
}
impl Access {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let picker = shared(PickList::new(Vec::<String>::new()).with_label("Folder"));
        let details = slot(Space::fixed(0., 0.));
        let history = slot(Space::fixed(0., 0.));
        let body = Column::new()
            .with_gap(s.s4)
            .push(SectionTitle::new("Folder permissions"))
            .push_sized(
                Text::new(
                    "Choose what the assistant can do here. Subfolders need their own permission.",
                )
                .tone(Tone::Neutral),
                rest(),
            )
            .push_sized(FormRow::new("Folder", picker.clone()), rest())
            .push_sized(details.clone(), rest())
            .push_sized(Rule::horizontal(), rest())
            .push(SectionTitle::new("Decision history"))
            .push_sized(history.clone(), rest());
        let columns = beyond(PageColumn::new(
            "Tool access",
            Scrollable::new(page(body, 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                folders: vec![],
                picker,
                details,
                history,
                actions: [
                    shared(Button::new("List files")),
                    shared(Button::new("Save checklist")),
                ],
                revoke: vec![],
                pending: None,
            },
            columns,
        )
    }
    fn selected(&self) -> Option<u64> {
        self.folders
            .get(self.picker.borrow().selected()?)
            .map(|p| p.0)
    }
    fn request(&mut self, tool: Tool) {
        let Some(id) = self.selected() else {
            return;
        };
        let data = self.desk.store.borrow();
        if data.permission(id, tool).is_some() {
            drop(data);
            self.run(id, tool, None);
            return;
        }
        let action = if tool == Tool::Read {
            "List file names"
        } else {
            "Create a new opening checklist"
        };
        let choices = "Approve once, always allow this action here, or deny it until you change your decision.";
        let question = format!("{action} in {}?", path_name(&data, id));
        let card = shared(Confirmation::new(question, choices).with_autofocus(true));
        self.desk.ask(
            "folder-access",
            Dialog::new("Assistant request").with_fitted_content(card.clone(), Some(card.id())),
        );
        self.pending = Some((id, tool, card));
    }
    fn run(&self, id: u64, tool: Tool, answer: Option<Decision>) {
        let mut data = self.desk.store.borrow_mut();
        if data.file(id).is_none_or(|f| f.what != Stored::Folder) {
            self.desk.trouble("This folder is no longer available.");
            return;
        }
        let name = path_name(&data, id);
        match (data.permission(id, tool), answer) {
            (Some(Decision::AlwaysAllow), _) => {}
            (None, Some(decision)) => {
                data.tool_access.0.push(Record {
                    tool,
                    folder: Some(id),
                    name: name.clone(),
                    decision,
                    by: ME,
                    when: now(),
                    revoked: None,
                });
                data.changed();
                if decision == Decision::Deny {
                    return;
                }
            }
            _ => return,
        }
        if !data.online {
            self.desk.trouble("Reconnect to use this folder.");
            return;
        }
        if tool == Tool::Read {
            let mut names = Column::new().with_gap(space().s3);
            let entries = data.files_in(Some(id));
            if entries.is_empty() {
                names = names.push(Text::new("This folder is empty."));
            }
            for f in entries {
                names = names.push_sized(Text::new(display_text(&f.name).into_owned()), rest());
            }
            self.desk.ask(
                "tool-files",
                Dialog::new(name).with_fitted_content(names, None),
            );
        } else if let Some(undo) = data.save_checklist(id) {
            self.desk
                .say(format!("Checklist saved in {name}"), Some(undo));
        } else {
            self.desk.trouble("There is no room for a checklist.");
        }
    }
}
impl Screen for Access {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.refresh();
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if let Some((id, tool, card)) = self.pending.take() {
            let answer = card.borrow_mut().take_decision();
            if answer.is_some() {
                root.close_dialog();
                self.run(id, tool, answer);
            } else if root.take_answer("folder-access").is_none() {
                self.pending = Some((id, tool, card));
            }
            return;
        }
        if self.picker.borrow_mut().take_changed().is_some() {
            self.refresh();
        }
        for (index, button) in &self.revoke {
            if button.borrow_mut().was_clicked() {
                self.desk.store.borrow_mut().revoke(*index);
                return;
            }
        }
        if self.actions[0].borrow_mut().was_clicked() {
            self.request(Tool::Read);
        } else if self.actions[1].borrow_mut().was_clicked() {
            self.request(Tool::Write);
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let mut folders: Vec<_> = data
            .files
            .iter()
            .filter(|f| f.what == Stored::Folder)
            .map(|f| (f.id, path_name(&data, f.id)))
            .collect();
        folders.sort_by(|a, b| a.1.cmp(&b.1));
        if folders != self.folders {
            let keep = self.selected();
            let mut picker = self.picker.borrow_mut();
            picker.set_options(folders.iter().map(|p| &p.1));
            picker.set_disabled(folders.is_empty());
            if !folders.is_empty() {
                picker.set_selected(folders.iter().position(|p| Some(p.0) == keep).unwrap_or(0));
            }
            self.folders = folders;
        }
        let s = space();
        let mut details = Column::new().with_gap(s.s3);
        if let Some(id) = self.selected() {
            for (tool, button) in [Tool::Read, Tool::Write].into_iter().zip(&self.actions) {
                let grant = data.permission(id, tool);
                button
                    .borrow_mut()
                    .set_disabled(grant == Some(Decision::Deny));
                let status = match grant {
                    Some(Decision::AlwaysAllow) => "Always allowed",
                    Some(Decision::Deny) => "Denied",
                    _ => "Ask each time",
                };
                details = details.push_sized(
                    FormRow::new(tool.title(), button.clone()).with_description(status),
                    rest(),
                );
            }
        } else {
            details = details.push_sized(
                Text::new("Create a folder in Files to get started."),
                rest(),
            );
        }
        put(&self.details, details);
        self.revoke.clear();
        let mut history = Column::new().with_gap(s.s4);
        for (index, r) in data.tool_access.0.iter().enumerate().rev() {
            let status = match r.decision {
                Decision::Approve => "Allowed once",
                Decision::Deny => "Denied",
                Decision::AlwaysAllow => "Always allowed",
            };
            let mut title = r.tool.title().to_owned();
            if r.folder.is_some() {
                title.push_str(&format!(" · {}", r.name));
            }
            let mut words = Column::new()
                .with_gap(0.)
                .push_sized(Text::new(title).weight(FontWeight::SemiBold), rest())
                .push_sized(
                    Text::new(format!("{status} by {}", data.person(r.by).name)),
                    rest(),
                )
                .push_sized(Text::new(day_and_time(r.when)).tone(Tone::Neutral), rest());
            if let Some(at) = r.revoked {
                words = words.push_sized(
                    Text::new(format!("Revoked · {}", day_and_time(at))).tone(Tone::Neutral),
                    rest(),
                );
            }
            let mut line = Row::new()
                .with_gap(s.s3)
                .with_align(Alignment::Center)
                .push_sized(words, rest());
            if r.applies() {
                let revoke = shared(Button::new("Revoke"));
                line = line.push(revoke.clone());
                self.revoke.push((index, revoke));
            }
            history = history.push_sized(line, rest());
        }
        put(&self.history, history);
    }
}
