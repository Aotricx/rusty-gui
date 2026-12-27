//! Access belongs to the item. A move changes inherited access, a rename leaves links intact.
use super::{data::*, parts::*, pictures::picture};
use rusty_gui::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Recipient {
    Person(usize),
    Group(&'static str),
}
use Recipient::*;

impl Recipient {
    fn name(self, data: &Data) -> &str {
        match self {
            Person(i) => data.person(i).name,
            Group(key) => data.chat(key).map_or("", |c| c.title.as_str()),
        }
    }
    fn includes(self, data: &Data, who: usize) -> bool {
        match self {
            Person(i) => i == who,
            Group(key) => data.chat(key).is_some_and(|c| c.people.contains(&who)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    View,
    Edit,
}
impl Role {
    fn from_index(index: usize) -> Self {
        if index == 1 { Self::Edit } else { Self::View }
    }
}
#[derive(Default)]
pub struct Shares {
    direct: BTreeMap<u64, BTreeMap<Recipient, Role>>,
    links: BTreeMap<u64, u64>,
}

pub fn sample(data: &mut Data) {
    for note in &mut data.notes {
        let people = std::mem::take(&mut note.shared);
        data.shares.direct.insert(
            note.id,
            people
                .into_iter()
                .map(|i| (Person(i), Role::Edit))
                .collect(),
        );
    }
    data.shares.direct.insert(
        431,
        BTreeMap::from([(Person(4), Role::Edit), (Person(1), Role::View)]),
    );
    data.shares
        .direct
        .insert(401, BTreeMap::from([(Group("exhibition"), Role::View)]));
}

impl Data {
    pub fn role(&self, id: u64, who: Recipient) -> Option<Role> {
        self.shares.direct.get(&id)?.get(&who).copied()
    }
    pub fn access(&self, id: u64, person: usize) -> Option<Role> {
        let ancestors = self
            .file(id)
            .map(|f| self.path(f.parent))
            .unwrap_or_default();
        std::iter::once(id)
            .chain(ancestors.iter().map(|f| f.id))
            .filter_map(|id| self.shares.direct.get(&id))
            .flatten()
            .filter(|(who, _)| who.includes(self, person))
            .map(|(_, role)| *role)
            .max()
    }
    fn grant(&mut self, id: u64, who: Recipient, role: Option<Role>) {
        let people = self.shares.direct.entry(id).or_default();
        if let Some(role) = role {
            people.insert(who, role);
        } else {
            people.remove(&who);
        }
        self.changed();
    }
    pub fn guest_link(&self, id: u64) -> Option<String> {
        let key = self.shares.links.get(&id)?;
        Some(format!("https://example.com/share/{key}"))
    }
    pub fn linked_item(&self, url: &str) -> Option<u64> {
        let key: u64 = url
            .strip_prefix("https://example.com/share/")?
            .parse()
            .ok()?;
        self.shares.links.iter().find_map(|(&id, &token)| {
            (token == key && (self.file(id).is_some() || self.note(id).is_some())).then_some(id)
        })
    }
    fn publish(&mut self, id: u64, on: bool) {
        if on {
            let token = self.id();
            self.shares.links.insert(id, token);
        } else {
            self.shares.links.remove(&id);
        }
        self.changed();
    }
}

pub fn pick(label: &str, options: [&str; 2], index: usize) -> Shared<PickList> {
    let mut pick = PickList::new(options).with_label(label);
    pick.set_selected(index);
    shared(pick)
}

/// Align the name and portrait with the middle of a touch control.
pub fn centered<W: Widget>(content: W) -> Container<W> {
    let mut wrapper = Container::new(content);
    wrapper.spec.align_y = Alignment::Center;
    wrapper
}

struct Grant {
    who: Recipient,
    role: Shared<PickList>,
    remove: Shared<IconButton>,
}
impl Grant {
    fn row(&self, data: &Data) -> Row {
        let s = space();
        let name = self.who.name(data);
        let avatar = match self.who {
            Person(_) => slot(Avatar::new(name).with_size(AvatarSize::Sm)),
            Group(_) => slot(Icon::new(IconName::People)),
        };
        Row::new()
            .with_gap(s.s2)
            .push_sized(centered(avatar), Sizing::shrink().with_height(Length::Fill))
            .push_sized(
                centered(
                    Text::new(name)
                        .weight(FontWeight::Medium)
                        .with_tab_stop(false),
                ),
                Sizing::fill(),
            )
            .push_sized(self.role.clone(), wide(Length::Fixed(s.s8 * 3.)))
            .push(self.remove.clone())
    }
}

pub struct Sharing {
    id: u64,
    body: Slot,
    choices: Vec<Recipient>,
    name: Shared<ComboBox>,
    role: Shared<PickList>,
    add: Shared<Button>,
    rows: Vec<Grant>,
    link: Shared<Switch>,
    copy: Shared<Button>,
    preview: Shared<Button>,
    back: Shared<Button>,
    guest: bool,
    feedback: Slot,
}
impl Sharing {
    pub fn open(desk: &Desk, id: u64, guest: bool) -> Self {
        let mut data = desk.store.borrow_mut();
        if guest {
            data.publish(id, true);
        }
        let people = (1..data.people.len()).map(Person);
        let groups = data.chats.iter().filter(|c| c.group).map(|c| Group(c.id));
        let choices: Vec<_> = people.chain(groups).collect();
        let names = choices.iter().map(|who| match who {
            Group(_) => format!("{} · Group", who.name(&data)),
            _ => who.name(&data).to_owned(),
        });
        let field = ComboBox::new(names)
            .with_label("Person or group")
            .with_placeholder("Search by name");
        let mut this = Self {
            id,
            choices,
            name: shared(field),
            role: pick("New access", ["View", "Edit"], 0),
            add: main_button("Add"),
            link: shared(
                Switch::new("Anyone with the link")
                    .with_trailing()
                    .with_checked(data.guest_link(id).is_some()),
            ),
            copy: shared(Button::new("Copy link")),
            preview: shared(Button::new("Guest view")),
            back: shared(Button::new("Back to sharing")),
            body: slot(Space::fill()),
            rows: vec![],
            feedback: slot(Space::fixed(0., 0.)),
            guest,
        };
        this.show(&data);
        let first = if guest {
            this.back.id()
        } else {
            this.name.id()
        };
        let title = data
            .file(id)
            .map(|f| f.name.as_str())
            .or_else(|| data.note(id).map(|n| n.title.as_str()))
            .unwrap_or_default();
        desk.ask(
            "sharing",
            Dialog::new(title)
                .with_body_height(456.)
                .with_content(this.body.clone(), Some(first)),
        );
        this
    }
    fn show(&mut self, data: &Data) {
        let s = space();
        if self.guest {
            let content = if data.guest_link(self.id).is_some() {
                Column::new()
                    .with_gap(s.s3)
                    .push(SectionTitle::new("View only"))
                    .push_sized(guest_content(data, self.id), Sizing::fill())
            } else {
                Column::new()
                    .push(SectionTitle::new("Invitation required"))
                    .push(Text::new("Ask the owner to share this item with you."))
            };
            return put(
                &self.body,
                Column::new()
                    .with_gap(s.s3)
                    .push(Row::new().push(self.back.clone()))
                    .push_sized(content, Sizing::fill()),
            );
        }
        let controls = Row::new()
            .with_gap(s.s2)
            .push_sized(self.role.clone(), rest())
            .push(self.add.clone());
        let invite = Column::new()
            .with_gap(s.s2)
            .push(SectionTitle::new("People and groups"))
            .push_sized(self.name.clone(), rest())
            .push_sized(controls, rest())
            .push_sized(self.feedback.clone(), rest());

        let mut links = Column::new()
            .with_gap(s.s2)
            .push_sized(self.link.clone(), rest());
        let mut actions = Row::new().with_gap(s.s2);
        if let Some(url) = data.guest_link(self.id) {
            links = links.push(Text::new(url)).push(
                Text::new("Guests can view this item. Turning this off invalidates the link.")
                    .tone(Tone::Neutral),
            );
            actions = actions.push(self.copy.clone());
        } else {
            links = links
                .push(Text::new("Only invited people can open this item.").tone(Tone::Neutral));
        }
        links = links.push(actions.push(self.preview.clone()));
        let mut roster = Column::new()
            .with_gap(s.s2)
            .push(SectionTitle::new("Direct access"));
        self.rows.clear();
        if let Some(grants) = data.shares.direct.get(&self.id) {
            for (&who, &role) in grants {
                let name = who.name(data);
                let row = Grant {
                    who,
                    role: pick(
                        &format!("Access for {name}"),
                        ["View", "Edit"],
                        role as usize,
                    ),
                    remove: shared(
                        IconButton::new(IconName::Close, format!("Remove {name}"))
                            .with_variant(IconButtonVariant::Ghost),
                    ),
                };
                roster = roster.push_sized(row.row(data), rest());
                self.rows.push(row);
            }
        }
        if self.rows.is_empty() {
            roster = roster.push(Text::new("No direct invitations yet.").tone(Tone::Neutral));
        }
        if let Some(file) = data.file(self.id) {
            if file.what == Stored::Folder {
                roster = roster.push(
                    Text::new("Access applies to everything in this folder.").tone(Tone::Neutral),
                );
            }
            for parent in data.path(file.parent) {
                if let Some(grants) = data.shares.direct.get(&parent.id) {
                    for (who, role) in grants {
                        roster = roster.push(
                            Text::new(format!("{} · {role:?} via {}", who.name(data), parent.name))
                                .tone(Tone::Neutral),
                        );
                    }
                }
            }
        }
        let view = Column::new()
            .with_gap(s.s4)
            .push_sized(invite, rest())
            .push(Rule::horizontal())
            .push_sized(roster, rest())
            .push(Rule::horizontal())
            .push_sized(links, rest());
        put(&self.body, Scrollable::new(padded(view, s.s1, s.s1)));
    }

    pub fn react(state: &mut Option<Self>, desk: &Desk, root: &mut Root) {
        if root.take_answer("sharing").is_some() || !root.is_dialog_open() {
            *state = None;
            return;
        }
        let Some(this) = state else { return };
        let mut data = desk.store.borrow_mut();
        if this.preview.borrow_mut().was_clicked() || this.back.borrow_mut().was_clicked() {
            this.guest = !this.guest;
            this.show(&data);
            root.focus(if this.guest {
                this.back.id()
            } else {
                this.preview.id()
            });
            return;
        }
        if this.guest {
            return;
        }
        if this.add.borrow_mut().was_clicked() {
            let candidate = this
                .name
                .borrow()
                .selected()
                .and_then(|i| this.choices.get(i))
                .copied();
            let Some(who) = candidate else {
                return put(
                    &this.feedback,
                    Text::new("Choose a person or group from the suggestions.").tone(Tone::Warning),
                );
            };
            if data.role(this.id, who).is_some() {
                return put(
                    &this.feedback,
                    Text::new("Already invited. Change their access below.").tone(Tone::Warning),
                );
            }
            let role = Role::from_index(this.role.borrow().selected().unwrap_or_default());
            data.grant(this.id, who, Some(role));
            put(&this.feedback, Space::fixed(0., 0.));
            this.name.borrow_mut().clear();
            this.show(&data);
            root.focus(this.name.id());
            return;
        }
        for row in &this.rows {
            if let Some(i) = row.role.borrow_mut().take_changed() {
                data.grant(this.id, row.who, Some(Role::from_index(i)));
            }
        }
        let remove = this
            .rows
            .iter()
            .find(|row| row.remove.borrow_mut().was_clicked())
            .map(|r| r.who);
        if let Some(who) = remove {
            data.grant(this.id, who, None);
            put(&this.feedback, Space::fixed(0., 0.));
            if let Person(i) = who {
                if let Some(role) = data.access(this.id, i) {
                    put(
                        &this.feedback,
                        Text::new(format!(
                            "{} still has {role:?} access through a group or folder.",
                            data.person(i).first()
                        ))
                        .tone(Tone::Warning),
                    );
                }
            }
            this.show(&data);
            root.focus(this.name.id());
        }
        let enabled = this.link.borrow().is_checked();
        if enabled != data.guest_link(this.id).is_some() {
            this.copy.borrow_mut().set_label("Copy link");
            data.publish(this.id, enabled);
            this.show(&data);
        }
        if this.copy.borrow_mut().was_clicked() {
            if let Some(link) = data.guest_link(this.id) {
                if SystemClipboard::new().write_text(&link).is_ok() {
                    this.copy.borrow_mut().set_label("Copied");
                } else {
                    this.copy.borrow_mut().set_label("Select the link above");
                }
            }
        }
    }
}

pub fn guest_content(data: &Data, id: u64) -> Slot {
    if let Some(note) = data.note(id) {
        return slot(MarkdownView::new(&note.source));
    }
    let Some(file) = data.file(id) else {
        return slot(Text::new("Item unavailable"));
    };
    match file.what {
        Stored::Words(words) => slot(MarkdownView::new(words)),
        Stored::Picture(which) => slot(ImageViewport::new(picture(which)).with_alt(&file.name)),
        Stored::Folder => {
            let mut items = Column::new().with_gap(space().s3);
            let files = data.files_in(Some(id));
            if files.is_empty() {
                items = items.push(Text::new("Empty folder"));
            }
            for item in files {
                let icon = if item.what == Stored::Folder {
                    IconName::Folder
                } else {
                    IconName::File
                };
                items = items.push(
                    Row::new()
                        .push(Icon::new(icon))
                        .push_sized(Text::new(&item.name), rest()),
                );
            }
            slot(Scrollable::new(items))
        }
        Stored::Sheet(rows) => slot(Scrollable::new(Text::new(
            rows.iter()
                .map(|r| r.join(" · "))
                .collect::<Vec<_>>()
                .join("\n"),
        ))),
        Stored::Pdf => slot(super::files::pdf(id)),
        Stored::Other => slot(EmptyState::new("No preview available", size(file.bytes))),
    }
}
