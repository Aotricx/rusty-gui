//! Membership follows the same group in conversations and in the sharing dialog.
use super::{data::*, parts::*, sharing::pick};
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

struct Member {
    person: usize,
    role: Shared<PickList>,
    remove: Shared<IconButton>,
}

pub struct Members {
    desk: Desk,
    columns: Shared<PageColumns>,
    group: Option<&'static str>,
    name: Shared<ComboBox>,
    add: Shared<Button>,
    roster: Slot,
    rows: Vec<Member>,
    view: Shared<SegmentedControl>,
    permissions: Option<Shared<PermissionMatrix>>,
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
        let view = shared(
            SegmentedControl::new(vec![
                SegmentOption::new("people", "People"),
                SegmentOption::new("permissions", "Permissions"),
            ])
            .with_label("Membership"),
        );

        let body = Column::new()
            .with_gap(s.s4)
            .push_sized(view.clone(), rest())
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
                rows: vec![],
                view,
                permissions: None,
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
            self.permissions = None;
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
        self.rows.clear();
        if self.view.borrow().selected() == Some("permissions") {
            if self.permissions.as_ref().is_some_and(|matrix| {
                let matrix = matrix.borrow();
                matrix.granted(1, chat.people.len()).is_none()
                    && chat
                        .people
                        .iter()
                        .enumerate()
                        .all(|(row, &i)| matrix.granted(1, row) == Some(data.manages(chat.id, i)))
            }) {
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

            let matrix = shared(permissions);
            put(&self.roster, matrix.clone());
            self.permissions = Some(matrix);
            return;
        }
        self.permissions = None;
        let form = Row::new()
            .with_gap(s.s2)
            .push_sized(self.name.clone(), rest())
            .push(self.add.clone());
        let mut content = Column::new()
            .with_gap(s.s3)
            .push_sized(form, rest())
            .push(SectionTitle::new(format!("{} people", chat.people.len())))
            .push(
                Text::new(
                    "Members can see shared files. Managers can also invite and remove people.",
                )
                .tone(Tone::Neutral),
            )
            .push(Rule::horizontal());
        for &i in &chat.people {
            let person = data.person(i);
            let avatar = data
                .face(person.name)
                .with_status(super::chat::status(person.presence));
            let words = Column::new()
                .with_gap(0.)
                .push(
                    Text::new(person.name)
                        .weight(FontWeight::Medium)
                        .with_tab_stop(false),
                )
                .push(
                    Text::new(person.role)
                        .tone(Tone::Neutral)
                        .with_tab_stop(false),
                );
            let mut row = Row::new()
                .with_gap(s.s2)
                .with_align(Alignment::Center)
                .push(avatar)
                .push_sized(words, rest());
            if i == ME {
                row = row.push(Text::new("You · Owner").tone(Tone::Neutral));
            } else {
                let role = pick(
                    &format!("Role for {}", person.name),
                    ["Member", "Manager"],
                    usize::from(data.manages(chat.id, i)),
                );
                let remove = shared(
                    IconButton::new(IconName::Close, format!("Remove {}", person.name))
                        .with_variant(IconButtonVariant::Ghost),
                );
                row = row
                    .push_sized(role.clone(), wide(Length::Fixed(s.s8 * 4.)))
                    .push(remove.clone());
                self.rows.push(Member {
                    person: i,
                    role,
                    remove,
                });
            }
            content = content.push_sized(row, rest());
        }
        put(&self.roster, content);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.view.borrow_mut().take_changed() {
            self.refresh();
            root.repaint();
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
        if let Some(matrix) = &self.permissions {
            let mut permissions = matrix.borrow_mut();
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
        }
        for member in &self.rows {
            if let Some(choice) = member.role.borrow_mut().take_changed() {
                data.manage(key, member.person, choice == 1);
            }
            if member.remove.borrow_mut().was_clicked() {
                let undo = data.remove_member(key, member.person);
                self.desk
                    .say(format!("{} removed", data.person(member.person).name), undo);
                root.focus(self.name.id());
            }
        }
    }
}
