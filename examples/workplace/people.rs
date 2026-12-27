//! Who somebody is, and a chat with people one has not written to.
use super::{chat::status, data::*, parts::*};
use rusty_gui::prelude::*;

/// Choosing the people of a new chat.
pub struct NewChat {
    people: Shared<TagInput>,
    title: Shared<TextBox>,
    error: Slot,
}
impl NewChat {
    pub fn open(root: &mut Root, desk: &Desk) -> Self {
        let s = space();
        let data = desk.store.borrow();
        let names: Vec<_> = data.people.iter().skip(1).map(|p| p.name).collect();
        let people = TagInput::new(Vec::<String>::new())
            .with_label("People")
            .with_placeholder("Add a name")
            .with_suggestions(names.clone())
            .with_check(move |tag| names.iter().any(|name| name.eq_ignore_ascii_case(tag)));
        let form = Self {
            people: shared(people),
            title: shared(TextBox::new().with_label("Name of the group")),
            error: slot(Space::fixed(0., 0.)),
        };
        let body = Column::new()
            .with_gap(s.s4)
            .push(FormRow::new("People", form.people.clone()).with_label_above())
            .push(
                FormRow::new("Name of the group", form.title.clone())
                    .with_description("Only used with two or more people.")
                    .with_label_above(),
            )
            .push(form.error.clone());
        let dialog = Dialog::new("New chat")
            .with_actions("Cancel", "Start chat")
            .with_form(body, Some(form.people.id()));
        root.show("new-chat", dialog);
        form
    }
    /// The chat to show, once it is chosen.
    pub fn react(form: &mut Option<Self>, root: &mut Root, desk: &Desk) -> Option<&'static str> {
        let open = form.as_ref()?;
        let answer = root.take_answer("new-chat");
        if answer != Some(DialogResult::Confirmed) {
            if answer.is_some() {
                *form = None;
                root.close_dialog();
            }
            return None;
        }
        let mut people = open.people.borrow_mut();
        people.commit_draft();
        let mut data = desk.store.borrow_mut();
        let find = |name: &str| {
            let mut all = data.people.iter();
            all.position(|p| p.name.eq_ignore_ascii_case(name))
        };
        let chosen: Option<Vec<_>> = people.tags().map(find).collect();
        let why = match &chosen {
            None => "One of the names is not known here.",
            Some(list) if list.is_empty() => "Add at least one person.",
            _ => "",
        };
        put(&open.error, Text::new(why).tone(Tone::Danger));
        if !why.is_empty() {
            return None;
        }
        let id = data.start_chat(&chosen?, open.title.borrow().value());
        drop((people, data));
        *form = None;
        root.close_dialog();
        id
    }
}

/// Who somebody is, over the page a person comes from.
pub struct Profile {
    who: usize,
    chat: Shared<Button>,
    write: Shared<Button>,
    copy: Shared<Button>,
    list: Shared<List>,
    leads: Vec<Target>,
}
impl Profile {
    pub fn open(root: &mut Root, desk: &Desk, who: usize) -> Self {
        let s = space();
        let data = desk.store.borrow();
        let person = data.person(who);
        let button = |name| shared(Button::new(name).with_variant(ButtonVariant::Secondary));
        let shares: Vec<_> = (data.chats.iter())
            .filter(|c| c.group && c.people.contains(&who))
            .collect();
        let files = data.files.iter();
        let mut files: Vec<_> = files
            .filter(|f| f.by == who && f.what != Stored::Folder)
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.changed));
        files.truncate(3);
        let mut rows = vec![];
        let mut leads = vec![];
        for chat in shares {
            let count = format!("{} people", chat.people.len());
            rows.push(ListRowItem::new(chat.id, &chat.title).with_description(count));
            leads.push(Target::Chat(chat.id, None));
        }
        for file in files {
            let row = ListRowItem::new(file.id.to_string(), &file.name);
            rows.push(row.with_description(format!("Changed {}", file.changed.short())));
            leads.push(Target::File(file.id));
        }
        let mut list = List::new(rows)
            .with_label("In common")
            .with_variant(ListVariant::Plain);
        for lead in &leads {
            let (key, icon) = match lead {
                Target::Chat(id, _) => ((*id).to_owned(), IconName::Chat),
                Target::File(id) => (id.to_string(), IconName::File),
                _ => continue,
            };
            list.set_row_icon(&key, icon);
        }
        let profile = Self {
            who,
            chat: main_button("Chat"),
            write: button("Write a mail"),
            copy: button("Copy address"),
            list: shared(list),
            leads,
        };
        let state = format!("{}, {} for them", person.presence.words(), now().clock());
        let words = Column::new()
            .with_gap(s.s1)
            .push(Text::new(person.role).weight(FontWeight::Medium))
            .push(Text::new(state).tone(Tone::Neutral))
            .push(Text::new(person.mail).tone(Tone::Neutral));
        let face = data
            .face(person.name)
            .with_size(AvatarSize::Lg)
            .with_status(status(person.presence));
        let head = Row::new()
            .with_gap(s.s4)
            .push(face)
            .push_sized(words, rest());
        let actions = WrapRow::new()
            .with_gap(s.s2)
            .push(profile.chat.clone())
            .push(profile.write.clone())
            .push(profile.copy.clone());
        let mut page = Column::new()
            .with_gap(s.s5)
            .push_sized(head, rest())
            .push_sized(actions, rest());
        page = if profile.leads.is_empty() {
            page.push(Text::new("Nothing in common yet.").tone(Tone::Neutral))
        } else {
            page.push(SectionTitle::new("In common"))
                .push_sized(profile.list.clone(), rest())
        };
        let first = profile.chat.id();
        let dialog = Dialog::new(person.name)
            .with_body_height(s.s8 * 12.)
            .with_content(Scrollable::new(page), Some(first));
        root.show("person", dialog);
        profile
    }
    pub fn react(profile: &mut Option<Self>, root: &mut Root, desk: &Desk) {
        let Some(open) = profile else { return };
        if root.take_answer("person").is_some() || !root.is_dialog_open() {
            *profile = None;
            return;
        }
        let row = open.list.borrow_mut().was_activated();
        let row = row.then(|| open.list.borrow().selected_index()).flatten();
        let mut to = row.and_then(|i| open.leads.get(i)).cloned();
        let mut data = desk.store.borrow_mut();
        if open.chat.borrow_mut().was_clicked() {
            to = data
                .start_chat(&[open.who], "")
                .map(|id| Target::Chat(id, None));
        }
        let mail = data.person(open.who).mail;
        if open.write.borrow_mut().was_clicked() {
            let draft = Draft {
                to: vec![mail.into()],
                ..Draft::default()
            };
            to = Some(Target::Mail(data.save_draft(&draft)));
        }
        if open.copy.borrow_mut().was_clicked() {
            let _ = SystemClipboard::new().write_text(mail);
            desk.say("Address copied", None);
        }
        if let Some(to) = to {
            root.close_dialog();
            desk.go(to);
            *profile = None;
        }
    }
}
