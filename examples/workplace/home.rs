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
    fn wait(&mut self) {
        self.set(vec![]);
        put(&self.empty, coming(3, false));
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
    offline: Slot,
    connect: Shared<Button>,
    /// An update that waits for an answer.
    update: Slot,
    get: Shared<Button>,
    later: Shared<Button>,
    next: Slot,
    join: Shared<Button>,
    /// The event that `next` shows.
    coming: Option<u64>,
    today: Block,
    mail: Block,
    chats: Block,
    files: Block,
    tomorrow: Block,
    work: Block,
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
            offline: slot(Space::fixed(0., 0.)),
            connect: secondary("Reconnect"),
            update: slot(Space::fixed(0., 0.)),
            get: secondary("See update"),
            later: shared(
                Button::new("Later")
                    .with_variant(ButtonVariant::Ghost)
                    .with_size(ButtonSize::Md),
            ),
            next: slot(Space::fixed(0., 0.)),
            join: secondary("Join"),
            coming: None,
            today: Block::new("Today", "Nothing more today.", false),
            mail: Block::new("Unread mail", "Everything is read.", true),
            chats: Block::new("Unread messages", "Nobody is waiting for you.", false),
            tomorrow: Block::new("Tomorrow", "Nothing planned.", false),
            work: Block::new("Assistant", "No conversations yet.", false),
            files: Block::new("Changed files", "No file was changed lately.", false),
            desk,
        };
        let title = format!("Good morning, {}", home.desk.store.borrow().me().first());
        let head = Column::new()
            .with_gap(s.s1)
            .push(PageHeader::new(title))
            .push(home.summary.clone())
            .push_sized(home.offline.clone(), rest())
            .push_sized(home.update.clone(), rest());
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
            .push(home.files.view("Changed files"))
            .push(home.tomorrow.view("Tomorrow"))
            .push(home.work.view("Assistant"));
        let all = Column::new()
            .with_gap(s.s6)
            .push(head)
            .push(buttons)
            .push_sized(home.next.clone(), rest())
            .push_sized(blocks, rest());
        let view = Scrollable::new(page(all, 1_080.));
        (home, view)
    }
}
impl Home {
    /// What a person has to be ready for next, with the way into it.
    fn show_next(&mut self, event: Option<&Appointment>, data: &Data) {
        self.coming = event.map(|e| e.id);
        let Some(event) = event else {
            return put(&self.next, Space::fixed(0., 0.));
        };
        let s = space();
        let start = match event.from.0 - now().0 {
            ..=0 => "Now".to_owned(),
            1 => "In one minute".to_owned(),
            n @ 2..60 => format!("In {n} minutes"),
            _ => format!("At {}", event.from.clock()),
        };
        let label = if event.online && data.online {
            "Join"
        } else {
            "Details"
        };
        self.join.borrow_mut().set_label(label);
        let place = match event.place.as_str() {
            "" => "Online",
            place => place,
        };
        let words = Column::new()
            .with_gap(s.s0_5)
            .push(Text::new(format!("{start}: {}", event.title)).weight(FontWeight::SemiBold))
            .push(Text::new(format!("{}, {place}", event.hours())).tone(Tone::Neutral));
        let row = Row::new()
            .with_gap(s.s3)
            .with_align(Alignment::Center)
            .push(Icon::new(IconName::Calendar))
            .push_sized(words, rest())
            .push(self.join.clone());
        let row = Column::new().push_sized(row, rest());
        let line = Container::new(row)
            .with_surface()
            .with_padding(Insets::symmetric(s.s4, s.s3))
            .with_fill();
        put(&self.next, line);
    }
}
impl Screen for Home {
    fn react(&mut self, _root: &mut Root, _event: &Event) {
        for block in [
            &self.today,
            &self.mail,
            &self.chats,
            &self.files,
            &self.tomorrow,
            &self.work,
        ] {
            if let Some(target) = block.chosen() {
                self.desk.go(target.clone());
            }
        }
        if self.connect.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().set_online(true);
        }
        if self.get.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("updates", 0));
        }
        if self.later.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().defer_update();
            self.desk.say("You find the update in Settings", None);
        }
        if self.join.borrow_mut().was_clicked() {
            let store = self.desk.store.borrow();
            let event = self.coming.and_then(|id| store.event(id));
            match event {
                Some(event) if event.online && store.online => {
                    self.desk.say(format!("Joining “{}”", event.title), None);
                }
                Some(event) => self.desk.go(Target::Event(event.id)),
                None => {}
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
        if data.is_starting() {
            self.summary.borrow_mut().set_text("Loading your day…");
            for block in [
                &mut self.today,
                &mut self.mail,
                &mut self.chats,
                &mut self.files,
                &mut self.tomorrow,
                &mut self.work,
            ] {
                block.wait();
            }
            return;
        }
        match data.updates.offer() {
            None => put(&self.update, Space::fixed(0., 0.)),
            Some(words) => {
                let s = space();
                let row = || Row::new().with_gap(s.s2).with_align(Alignment::Center);
                let (get, later) = (self.get.clone(), self.later.clone());
                let narrow = Column::new()
                    .with_gap(s.s2)
                    .push_sized(Text::new(&words), rest())
                    .push(row().push(get.clone()).push(later.clone()));
                let wide = row().push(Text::new(words)).push(get).push(later);
                put(&self.update, Responsive::new(narrow, wide));
            }
        }
        let events = data.events_between(today(), today());
        let left = events.iter().filter(|e| !e.all_day && e.to > now()).count();
        self.summary.borrow_mut().set_text(format!(
            "{}, {left} events still to come",
            rusty_gui::locale::current().long_weekday_month_day(now().civil())
        ));
        let row = |e: &Appointment| {
            let row = ListRowItem::new(e.id.to_string(), &e.title);
            let row = if e.all_day {
                row.with_meta("All day")
            } else {
                row.with_meta(e.hours())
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
        };
        self.today.set(events.iter().map(row).collect());
        let next = data.events_between(today() + 1, today() + 1);
        self.tomorrow.set(next.iter().map(row).collect());
        let mut threads: Vec<_> = data.threads.iter().collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.at));
        let rows = threads.into_iter().take(4).map(|t| {
            let row = ListRowItem::new(t.id.to_string(), &t.title)
                .with_description(super::sessions::state(t))
                .with_meta(t.at.short());
            (row, Target::Thread(t.id))
        });
        self.work.set(rows.collect());
        self.show_next(events.iter().find(|e| !e.all_day && e.to > now()), &data);
        if data.online {
            put(&self.offline, Space::fixed(0., 0.));
        } else {
            let words = Text::new("No connection. This is what was loaded last.");
            let row = Row::new()
                .with_gap(space().s2)
                .with_align(Alignment::Center)
                .push(Icon::new(IconName::Warning))
                .push_sized(words, rest())
                .push(self.connect.clone());
            put(&self.offline, row);
        }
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
