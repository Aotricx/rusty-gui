//! What today brings: events, unread mail and chats, and the files somebody changed.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

/// A list whose rows lead somewhere.
struct Block {
    list: Shared<List>,
    empty: Slot,
    none: &'static str,
    leads: Vec<Target>,
}
impl Block {
    fn new(name: &str, none: &'static str, excerpts: bool) -> Self {
        let list = List::new(vec![])
            .with_label(name)
            .with_excerpts(excerpts)
            .with_variant(ListVariant::Plain);
        Self {
            list: shared(list),
            empty: slot(Space::fixed(0., 0.)),
            none,
            leads: vec![],
        }
    }
    fn view(&self, name: &str) -> Column {
        Column::new()
            .with_gap(space().s2)
            .push(SectionTitle::new(name))
            .push_sized(self.empty.clone(), rest())
            .push_sized(self.list.clone(), rest())
    }
    fn set(&mut self, rows: Vec<(ListRowItem, Target)>) {
        if rows.is_empty() {
            put(&self.empty, Text::new(self.none).tone(Tone::Neutral));
        } else {
            put(&self.empty, Space::fixed(0., 0.));
        }
        let (rows, leads) = rows.into_iter().unzip();
        self.leads = leads;
        self.list.borrow_mut().set_items(rows);
    }
    fn chosen(&self) -> Option<&Target> {
        let mut list = self.list.borrow_mut();
        let row = list.was_activated().then(|| list.selected_index())??;
        self.leads.get(row)
    }
}

pub struct Home {
    desk: Desk,
    search: Shared<Button>,
    write: Shared<Button>,
    plan: Shared<Button>,
    summary: Shared<Text>,
    today: Block,
    mail: Block,
    chats: Block,
    files: Block,
}
impl Home {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let secondary = |name: &str| {
            shared(
                Button::new(name)
                    .with_variant(ButtonVariant::Secondary)
                    .with_size(ButtonSize::Md),
            )
        };
        let home = Self {
            search: secondary("Search"),
            write: main_button("Write a mail"),
            plan: secondary("Plan an event"),
            summary: shared(Text::new("").tone(Tone::Neutral)),
            today: Block::new("Today", "Nothing more today.", false),
            mail: Block::new("Unread mail", "Everything is read.", true),
            chats: Block::new("Unread messages", "Nobody is waiting for you.", false),
            files: Block::new("Changed files", "No file was changed lately.", false),
            desk,
        };
        let title = format!("Good morning, {}", home.desk.store.borrow().me().first());
        let head = Column::new()
            .with_gap(s.s1)
            .push(PageHeader::new(title))
            .push(home.summary.clone());
        let buttons = Row::new()
            .with_gap(s.s2)
            .push(home.write.clone())
            .push(home.plan.clone())
            .push(home.search.clone());
        let blocks = Grid::fitting(420.)
            .with_gap(s.s8)
            .push(home.today.view("Today"))
            .push(home.mail.view("Unread mail"))
            .push(home.chats.view("Unread messages"))
            .push(home.files.view("Changed files"));
        let all = Column::new()
            .with_gap(s.s6)
            .push(head)
            .push(buttons)
            .push_sized(blocks, rest());
        let view = Scrollable::new(page(all, 1_080.));
        (home, view)
    }
}
impl Screen for Home {
    fn react(&mut self, _root: &mut Root, _event: &Event) {
        for block in [&self.today, &self.mail, &self.chats, &self.files] {
            if let Some(target) = block.chosen() {
                self.desk.go(target.clone());
            }
        }
        for (button, command) in [
            (&self.search, "search"),
            (&self.write, "compose"),
            (&self.plan, "event"),
        ] {
            if button.borrow_mut().was_clicked() {
                self.desk.go(Target::Command(command));
            }
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.clone();
        let data = data.borrow();
        let events = data.events_between(today(), today());
        let left = events.iter().filter(|e| !e.all_day && e.to > now()).count();
        self.summary.borrow_mut().set_text(format!(
            "{}, {left} events still to come",
            rusty_gui::locale::current().long_weekday_month_day(now().civil())
        ));
        let rows = events.iter().map(|e| {
            let row = ListRowItem::new(e.id.to_string(), &e.title);
            let row = if e.all_day {
                row.with_meta("All day")
            } else {
                row.with_meta(format!("{} – {}", e.from.clock(), e.to.clock()))
            };
            let place = if e.place.is_empty() && e.online {
                "Online"
            } else {
                &e.place
            };
            let row = match place {
                "" => row,
                place => row.with_description(place),
            };
            (row, Target::Event(e.id))
        });
        self.today.set(rows.collect());
        let mut mails: Vec<_> = data
            .mails
            .iter()
            .filter(|m| m.unread && m.folder == "inbox")
            .collect();
        mails.sort_by_key(|m| std::cmp::Reverse(m.at));
        let rows = mails.into_iter().take(5).map(|m| {
            let row = ListRowItem::new(m.id.to_string(), &m.from.0)
                .with_description(format!("{}\n{}", m.subject, m.excerpt()))
                .with_meta(m.at.short());
            (row, Target::Mail(m.id))
        });
        self.mail.set(rows.collect());
        let chats = data.chats_in_order();
        let rows = chats.into_iter().filter(|c| c.unread > 0).map(|c| {
            let row = ListRowItem::new(c.id, &c.title)
                .with_description(preview(&data, c))
                .with_meta(c.last().map_or_else(String::new, |s| s.at.short()))
                .with_badge(c.unread.to_string());
            (row, Target::Chat(c.id, None))
        });
        self.chats.set(rows.collect());
        let mut files: Vec<_> = data
            .files
            .iter()
            .filter(|f| f.what != Stored::Folder)
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.changed));
        let rows = files.into_iter().take(5).map(|f| {
            let who = if f.by == ME {
                "you"
            } else {
                data.person(f.by).name
            };
            let row = ListRowItem::new(f.id.to_string(), &f.name)
                .with_description(format!("Changed by {who}"))
                .with_meta(f.changed.short());
            (row, Target::File(f.id))
        });
        self.files.set(rows.collect());
    }
}

/// The last message of a chat on one line.
pub fn preview(data: &Data, chat: &Chat) -> String {
    let Some(last) = chat.last() else {
        return "No messages yet".into();
    };
    let words = parse_markdown(&last.text).plain_text(140);
    let words = match last.files.first() {
        Some(file) if words.is_empty() => file.name.clone(),
        _ => words,
    };
    match last.from {
        ME => format!("You: {words}"),
        who if chat.group => format!("{}: {words}", data.person(who).first()),
        _ => words,
    }
}
