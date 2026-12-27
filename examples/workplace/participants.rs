//! Automated participants: programs that take part in chats, where they do and what they may see.
//! One that is switched off keeps its name on what it wrote.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

/// Persons with a number from here on are automated.
pub const HELPER: usize = 1_000;

#[derive(Clone, Debug)]
pub struct Helper {
    /// The name, and the handle in place of an address.
    pub who: Person,
    pub about: String,
    /// What it answers when somebody asks it.
    pub answer: &'static str,
    pub on: bool,
    /// Whether guests may ask it too.
    pub everybody: bool,
    pub reads_files: bool,
    pub writes_alone: bool,
    pub chats: Vec<&'static str>,
}
#[derive(Clone, Debug, Default)]
pub struct Helpers(pub Vec<Helper>);

fn helper(name: &'static str, handle: &'static str, about: &str, answer: &'static str) -> Helper {
    Helper {
        who: Person {
            name,
            role: "Automated",
            mail: handle,
            presence: Presence::Here,
            photo: None,
        },
        about: about.into(),
        answer,
        on: true,
        everybody: false,
        reads_files: false,
        writes_alone: false,
        chats: vec![],
    }
}
pub fn sample() -> Helpers {
    let mut daybook = helper(
        "Daybook",
        "@daybook",
        "Tells what is planned for a day, and who is free.",
        "Today: the lighting review at 11:00 in room 3, and the call with the lighting shop at \
         3:00. Nothing overlaps.",
    );
    daybook.writes_alone = true;
    daybook.chats = vec!["exhibition", "workshop"];
    let mut counter = helper(
        "Tally",
        "@tally",
        "Adds up tables from Files and says what changed since last week.",
        "The budget stands at 41,300 of 45,000. The lamps are the largest open item.",
    );
    counter.reads_files = true;
    counter.chats = vec!["exhibition", "katherine"];
    let mut tide = helper(
        "Tide table",
        "@tides",
        "Knows high and low water in the harbour.",
        "Low water today at 6:12 and 18:40.",
    );
    tide.on = false;
    Helpers(vec![daybook, counter, tide])
}

impl Data {
    /// Who can be asked in a chat: the people in it, then the programs.
    pub fn askable(&self, chat: &Chat) -> Vec<usize> {
        let people = chat.people.iter().copied().filter(|&p| p != ME);
        let helpers = self.helpers.0.iter().enumerate();
        let helpers = helpers.filter(|(_, h)| h.on && h.chats.contains(&chat.id));
        people.chain(helpers.map(|(i, _)| HELPER + i)).collect()
    }
    /// Adds one, or gives an existing one a new name and purpose. Its handle stays.
    pub fn save_helper(
        &mut self,
        at: Option<usize>,
        name: &str,
        handle: &str,
        about: &str,
    ) -> Result<usize, &'static str> {
        let (name, about) = (name.trim(), about.trim());
        if name.is_empty() {
            return Err("Give it a name.");
        }
        let at = match at {
            Some(at) => at,
            None => {
                let handle = handle.trim().trim_start_matches('@').to_lowercase();
                let fits = |c: char| c.is_ascii_alphanumeric() || c == '-';
                if handle.is_empty() || !handle.chars().all(fits) {
                    return Err("A handle has only letters, digits and hyphens.");
                }
                let handle = format!("@{handle}");
                if self.helpers.0.iter().any(|h| h.who.mail == handle) {
                    return Err("This handle is taken.");
                }
                // A few names a person types in one session stay until the app ends.
                let new = helper(
                    "",
                    handle.leak(),
                    "",
                    "I am new here and learn from this chat.",
                );
                self.helpers.0.push(new);
                self.helpers.0.len() - 1
            }
        };
        let Some(helper) = self.helpers.0.get_mut(at) else {
            return Err("It was removed.");
        };
        if helper.who.name != name {
            helper.who.name = name.to_owned().leak();
        }
        helper.about = about.into();
        self.changed();
        Ok(at)
    }
}

/// Adding one, or changing its name and purpose.
struct Form {
    of: Option<usize>,
    name: Shared<TextBox>,
    handle: Shared<TextBox>,
    about: Shared<TextBox>,
    error: Slot,
}
struct Detail {
    of: usize,
    on: Shared<Switch>,
    /// Who may ask, files, writing without being asked.
    may: [Shared<Switch>; 3],
    chats: Vec<(&'static str, Shared<Switch>)>,
}

pub struct Participants {
    desk: Desk,
    columns: Shared<PageColumns>,
    list: Shared<List>,
    add: Shared<IconButton>,
    edit: Shared<Button>,
    view: Slot,
    detail: Option<Detail>,
    form: Option<Form>,
}
impl Participants {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let list = shared(
            List::new(vec![])
                .with_label("Automated participants")
                .with_excerpts(true)
                .with_variant(ListVariant::Inset),
        );
        let add = shared(IconButton::new(IconName::Plus, "Add a participant"));
        let view = slot(Space::fill());
        let columns = beyond(
            PageColumn::new("Automated participants", list.clone())
                .with_width(280., 340., 460.)
                .with_tools(add.clone()),
        );
        {
            let mut all = columns.borrow_mut();
            let page = PageColumn::new("", Scrollable::new(view.clone()));
            *all = std::mem::take(&mut *all).column(page.with_width(340., 560., 900.));
        }
        let screen = Self {
            desk,
            columns: columns.clone(),
            list,
            add,
            edit: shared(Button::new("Edit").with_variant(ButtonVariant::Secondary)),
            view,
            detail: None,
            form: None,
        };
        (screen, columns)
    }

    fn show(&mut self, of: usize) {
        let data = self.desk.store.borrow();
        let Some(helper) = data.helpers.0.get(of) else {
            return;
        };
        let s = space();
        let switch = |on| shared(Switch::new("").with_checked(on));
        let detail = Detail {
            of,
            on: switch(helper.on),
            may: [helper.everybody, helper.reads_files, helper.writes_alone].map(switch),
            chats: (data.chats.iter())
                .filter(|c| c.people.len() > 1)
                .map(|c| (c.id, switch(helper.chats.contains(&c.id))))
                .collect(),
        };
        let words = Column::new()
            .with_gap(s.s1)
            .push(Text::new(helper.who.name).weight(FontWeight::SemiBold))
            .push(Text::new(helper.who.mail).tone(Tone::Neutral));
        let head = Row::new()
            .with_gap(s.s3)
            .push(Avatar::new(helper.who.name).with_size(AvatarSize::Lg))
            .push_sized(words, rest())
            .push(self.edit.clone());
        let mut chats = Column::new().with_gap(s.s4);
        for (id, switch) in &detail.chats {
            let title = data.chat(id).map_or("", |c| &c.title);
            chats = chats.push(FormRow::new(title, switch.clone()));
        }
        let [everybody, files, alone] = &detail.may;
        let about = if helper.about.is_empty() {
            "No purpose given yet."
        } else {
            &helper.about
        };
        let page = Column::new()
            .with_gap(s.s5)
            .push_sized(head, rest())
            .push(Text::new(about))
            .push(
                FormRow::new("Takes part", detail.on.clone())
                    .with_description("Switched off, it stops answering. What it wrote stays."),
            )
            .push(SectionTitle::new("What it may do"))
            .push(
                FormRow::new("Answer guests", everybody.clone())
                    .with_description("People from outside the team can ask it too."),
            )
            .push(
                FormRow::new("Read files", files.clone())
                    .with_description("Only files the chat can open."),
            )
            .push(
                FormRow::new("Write without being asked", alone.clone())
                    .with_description("For reminders and daily summaries."),
            )
            .push(SectionTitle::new("Chats"))
            .push(chats);
        put(&self.view, padded(page, s.s5, s.s4));
        drop(data);
        self.detail = Some(detail);
    }
    fn ask(&mut self, of: Option<usize>) {
        let data = self.desk.store.borrow();
        let known = of.and_then(|i| data.helpers.0.get(i));
        let field = |label, hint, value: &str| {
            let field = TextBox::new().with_label(label).with_placeholder(hint);
            shared(field.with_value(value))
        };
        let form = Form {
            of,
            name: field("Name", "Daybook", known.map_or("", |h| h.who.name)),
            handle: field("Handle", "@daybook", ""),
            about: field(
                "Purpose",
                "What it does for the team",
                known.map_or("", |h| &h.about),
            ),
            error: slot(Space::fixed(0., 0.)),
        };
        let s = space();
        let above =
            |label, field: &Shared<TextBox>| FormRow::new(label, field.clone()).with_label_above();
        let mut body = Column::new().with_gap(s.s4).push(above("Name", &form.name));
        body = match known {
            None => body.push(
                above("Handle", &form.handle)
                    .with_description("People call it by this name. It cannot change later."),
            ),
            Some(_) => body,
        };
        let body = body
            .push(above("Purpose", &form.about))
            .push(form.error.clone());
        let title = if of.is_some() {
            "Edit participant"
        } else {
            "Add a participant"
        };
        let dialog = Dialog::new(title)
            .with_actions("Cancel", if of.is_some() { "Save" } else { "Add" })
            .with_form(body, Some(form.name.id()));
        self.desk.ask("participant", dialog);
        drop(data);
        self.form = Some(form);
    }
    fn answered(&mut self, answer: DialogResult) {
        let Some(form) = &self.form else { return };
        if answer == DialogResult::Confirmed {
            let saved = self.desk.store.borrow_mut().save_helper(
                form.of,
                form.name.borrow().value(),
                form.handle.borrow().value(),
                form.about.borrow().value(),
            );
            match saved {
                Err(why) => {
                    put(&form.error, Text::new(why).tone(Tone::Danger));
                    return;
                }
                Ok(at) => {
                    if form.of.is_none() {
                        self.desk
                            .say("Added. Choose the chats it takes part in.", None);
                        self.columns.borrow_mut().show(2);
                    }
                    self.show(at);
                }
            }
        }
        self.form = None;
        self.desk.close();
    }
}

impl Screen for Participants {
    fn react(&mut self, root: &mut Root, _event: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.list.borrow_mut().was_activated() {
            let row = self.list.borrow().selected_index();
            if let Some(row) = row {
                self.show(row);
                self.columns.borrow_mut().show(2);
                self.refresh();
            }
        }
        if self.add.borrow_mut().was_clicked() {
            self.ask(None);
        }
        if self.edit.borrow_mut().was_clicked() {
            self.ask(self.detail.as_ref().map(|d| d.of));
        }
        if let Some(answer) = root.take_answer("participant") {
            self.answered(answer);
        }
        let Some(detail) = &self.detail else { return };
        let mut data = self.desk.store.borrow_mut();
        let Some(helper) = data.helpers.0.get_mut(detail.of) else {
            return;
        };
        let mut changed = false;
        let mut take = |kept: &mut bool, switch: &Shared<Switch>| {
            let now = switch.borrow().is_checked();
            changed |= *kept != now;
            *kept = now;
        };
        take(&mut helper.on, &detail.on);
        take(&mut helper.everybody, &detail.may[0]);
        take(&mut helper.reads_files, &detail.may[1]);
        take(&mut helper.writes_alone, &detail.may[2]);
        for (chat, switch) in &detail.chats {
            let mut inside = helper.chats.contains(chat);
            let was = inside;
            take(&mut inside, switch);
            if inside && !was {
                helper.chats.push(chat);
            } else if was && !inside {
                helper.chats.retain(|c| c != chat);
            }
        }
        if changed {
            data.changed();
        }
    }
    fn refresh(&mut self) {
        if self.detail.is_none() {
            self.show(0);
        }
        let of = self.detail.as_ref().map(|d| d.of);
        let data = self.desk.store.borrow();
        let rows = data.helpers.0.iter().enumerate().map(|(i, h)| {
            let row = ListRowItem::new(h.who.mail, h.who.name)
                .with_description(&h.about)
                .with_selected(of == Some(i));
            if h.on { row } else { row.with_badge("Off") }
        });
        let mut list = self.list.borrow_mut();
        list.set_items(rows.collect());
        for helper in &data.helpers.0 {
            list.set_row_avatar(helper.who.mail, Avatar::new(helper.who.name));
        }
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, of) = *target {
            self.show(of as usize);
            self.refresh();
        }
    }
    fn deep(&self) -> bool {
        true
    }
}
