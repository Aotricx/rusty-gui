//! Membership follows the same group in conversations and in the sharing dialog.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Managers(BTreeSet<(&'static str, usize)>);

impl Data {
    pub fn manages(&self, key: &str, person: usize) -> bool {
        person == ME
            || self
                .chat(key)
                .is_some_and(|c| self.managers.0.contains(&(c.id, person)))
    }

    fn invite(&mut self, key: &'static str, person: usize) -> bool {
        let Some(group) = self.chat_mut(key) else {
            return false;
        };
        if group.people.contains(&person) {
            return false;
        }
        group.people.push(person);
        self.changed();
        true
    }

    fn manage(&mut self, key: &'static str, person: usize, on: bool) {
        if on {
            self.managers.0.insert((key, person));
        } else {
            self.managers.0.remove(&(key, person));
        }
        self.changed();
    }

    fn remove_member(&mut self, key: &'static str, person: usize) -> Option<u64> {
        if person == ME {
            return None;
        }
        let group = self.chat_mut(key)?;
        let index = group.people.iter().position(|&p| p == person)?;
        group.people.remove(index);
        let manager = self.managers.0.remove(&(key, person));
        Some(self.undoable(move |data| {
            if let Some(group) = data.chat_mut(key) {
                if !group.people.contains(&person) {
                    group.people.insert(index.min(group.people.len()), person);
                    if manager {
                        data.managers.0.insert((key, person));
                    }
                }
            }
        }))
    }
}

pub struct Members {
    desk: Desk,
    columns: Shared<PageColumns>,
    group: Option<&'static str>,
    name: Shared<ComboBox>,
    add: Shared<Button>,
    roster: Slot,
    permissions: Shared<PermissionMatrix>,
    remove: Shared<Button>,
    person: Shared<PickList>,
    people: Vec<usize>,
}

impl Members {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let name = shared(
            ComboBox::new(desk.store.borrow().people.iter().skip(1).map(|p| p.name))
                .with_label("Find a person")
                .with_placeholder("Find a person"),
        );
        let add = main_button("Invite");
        let roster = slot(Space::fill());
        let form = Row::new()
            .with_gap(s.s2)
            .push_sized(name.clone(), rest())
            .push(add.clone());
        let body = Column::new()
            .with_gap(s.s4)
            .push_sized(form, rest())
            .push_sized(roster.clone(), rest());
        let columns = beyond(PageColumn::new(
            "Members",
            Scrollable::new(page(body, 720.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                group: None,
                name,
                add,
                roster,
                permissions: shared(PermissionMatrix::new(
                    ["Shared files", "Manage members"],
                    [] as [&str; 0],
                )),
                person: shared(PickList::new([] as [&str; 0])),
                remove: shared(Button::new("Remove member")),
                people: vec![],
            },
            columns,
        )
    }
}
impl Screen for Members {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, index) = target {
            self.group = self
                .desk
                .store
                .borrow()
                .chats
                .get(*index as usize)
                .filter(|c| c.group)
                .map(|c| c.id);
            self.name.borrow_mut().clear();
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let Some(chat) = self.group.and_then(|key| data.chat(key)) else {
            return;
        };
        let s = space();
        self.columns
            .borrow_mut()
            .set_title(1, format!("{} members", chat.title));
        let people: Vec<_> = chat.people.iter().copied().filter(|&i| i != ME).collect();
        if self.people == people
            && chat.people.iter().enumerate().all(|(row, &i)| {
                self.permissions.borrow().granted(1, row) == Some(data.manages(chat.id, i))
            })
        {
            return;
        }
        let names = chat.people.iter().map(|&i| data.person(i).name);
        let mut permissions = PermissionMatrix::new(["Shared files", "Manage members"], names);
        for (row, &i) in chat.people.iter().enumerate() {
            permissions = permissions
                .with_grant(0, row, true)
                .with_lock_reason(0, row, "Everyone in this space can see its shared files.")
                .with_grant(1, row, data.manages(chat.id, i));
            if i == ME {
                permissions =
                    permissions.with_lock_reason(1, row, "The owner always manages the space.");
            }
        }
        self.people = people;
        *self.person.borrow_mut() = PickList::new(self.people.iter().map(|&i| data.person(i).name))
            .with_placeholder("Choose a member")
            .with_label("Choose a member");
        *self.permissions.borrow_mut() = permissions;
        let mut content = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new(format!("{} people", chat.people.len())))
            .push(
                Text::new("You own this space. Managers can invite and remove people.")
                    .tone(Tone::Neutral),
            )
            .push_sized(self.permissions.clone(), rest());
        if !self.people.is_empty() {
            content = content.push_sized(Rule::horizontal(), rest()).push_sized(
                Column::new()
                    .with_gap(s.s2)
                    .push_sized(self.person.clone(), rest())
                    .push(self.remove.clone()),
                rest(),
            );
        }
        put(&self.roster, content);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let Some(key) = self.group else { return };
        let mut data = self.desk.store.borrow_mut();
        if self.add.borrow_mut().was_clicked() {
            let Some(i) = self.name.borrow().selected() else {
                return self.desk.trouble("Choose a name first.");
            };
            if !data.invite(key, i + 1) {
                return self.desk.trouble("Already a member.");
            }
            self.name.borrow_mut().clear();
            root.focus(self.name.id());
        }
        let mut permissions = self.permissions.borrow_mut();
        if permissions.take_changed() {
            let members = data.chat(key).map(|c| c.people.clone()).unwrap_or_default();
            for (row, person) in members.into_iter().enumerate() {
                if person != ME {
                    if let Some(on) = permissions.granted(1, row) {
                        if on != data.manages(key, person) {
                            data.manage(key, person, on);
                        }
                    }
                }
            }
        }
        if self.remove.borrow_mut().was_clicked() {
            let Some(&person) = self
                .person
                .borrow()
                .selected()
                .and_then(|i| self.people.get(i))
            else {
                return self.desk.trouble("Choose a member first.");
            };
            let undo = data.remove_member(key, person);
            self.desk
                .say(format!("{} removed", data.person(person).name), undo);
            root.focus(self.name.id());
        }
    }
}
