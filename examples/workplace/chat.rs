//! Chats: who wrote lately, the conversation with its whole history, and who takes part.
use super::{data::*, home::preview, parts::*};
use rusty_gui::prelude::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Messages of one person belong together until this many minutes went by.
const GAP: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Line {
    Day(i64),
    Said(u64),
}
type Bubble = Shared<ContextMenu<MessageBubble>>;
/// What a person can press on one message.
struct Controls {
    menu: Bubble,
    like: Shared<IconButton>,
    reply: Shared<IconButton>,
    files: Shared<AttachmentTray>,
    signs: Shared<ReactionStrip>,
    words: Option<Shared<MarkdownView>>,
}
type Rows = Rc<RefCell<HashMap<u64, Controls>>>;

/// Whether the words need more than plain text to look right.
fn marked(text: &str) -> bool {
    text.contains(['*', '`', '[', '#']) || text.contains("\n- ") || text.contains("://")
}

fn day_line(day: i64) -> Box<dyn Widget> {
    let s = space();
    Box::new(padded(
        Rule::horizontal().with_label(day_name(day)),
        s.s4,
        s.s2,
    ))
}

fn message(data: &Data, chat: &Chat, id: u64, rows: &Rows) -> Option<Box<dyn Widget>> {
    let s = space();
    let at = chat.said.binary_search_by_key(&id, |m| m.id).ok();
    let at = at.or_else(|| chat.said.iter().position(|m| m.id == id))?;
    let said = &chat.said[at];
    let near = |other: Option<&Said>| {
        other.is_some_and(|o| {
            o.from == said.from && o.at.day() == said.at.day() && (o.at.0 - said.at.0).abs() <= GAP
        })
    };
    let before = at.checked_sub(1).and_then(|i| chat.said.get(i));
    let group = match (near(before), near(chat.said.get(at + 1))) {
        (false, false) => BubbleGroup::Single,
        (false, true) => BubbleGroup::First,
        (true, true) => BubbleGroup::Middle,
        (true, false) => BubbleGroup::Last,
    };
    let first = matches!(group, BubbleGroup::Single | BubbleGroup::First);
    let mine = said.from == ME;
    let who = data.person(said.from);

    let words =
        marked(&said.text).then(|| shared(MarkdownView::new(&said.text).with_natural_size(true)));
    let files = shared(AttachmentTray::new(said.files.iter().map(|f| {
        AttachmentItem::new(&f.name, &f.name)
            .with_size(f.bytes)
            .with_actions([AttachmentAction::Preview, AttachmentAction::Save])
    })));
    let mut body = Column::new().with_gap(s.s2);
    body = match &words {
        Some(words) => body.push(words.clone()),
        None => body.push(Text::new(&said.text)),
    };
    if !said.files.is_empty() {
        body = body.push(files.clone());
    }
    let side = if mine {
        BubbleSide::Outgoing
    } else {
        BubbleSide::Incoming
    };
    let mut bubble = MessageBubble::new(side, body)
        .with_group(group)
        .with_width_cap(0.86);
    if first && !mine {
        bubble = bubble.with_header(RichText::new([
            TextSpan::new(who.name).weight(FontWeight::SemiBold),
            TextSpan::new(format!("   {}", said.at.clock())).tone(Tone::Neutral),
        ]));
    }
    if let Some(quoted) = said
        .reply_to
        .and_then(|id| chat.said.iter().find(|m| m.id == id))
    {
        let words = parse_markdown(&quoted.text).plain_text(90);
        bubble = bubble.with_quote(RichText::new([
            TextSpan::new(format!("{}: ", data.person(quoted.from).first()))
                .weight(FontWeight::SemiBold),
            TextSpan::new(words).tone(Tone::Neutral),
        ]));
    }
    let mut foot = vec![];
    if said.edited {
        foot.push("Edited".into());
    }
    match said.delivery {
        Delivery::Waiting => foot.push("Waits for the connection".into()),
        Delivery::Failed => foot.push("Not sent".into()),
        Delivery::Sent if mine && matches!(group, BubbleGroup::Single | BubbleGroup::Last) => {
            foot.push(said.at.clock());
        }
        Delivery::Sent => {}
    }
    let signs = shared(ReactionStrip::new(said.reactions.iter().map(
        |(sign, who)| {
            let names = who.iter().map(|&p| data.person(p).name);
            ReactionItem::new(sign, sign, who.len() as u64, who.contains(&ME))
                .with_participants(names)
        },
    )));
    if !said.reactions.is_empty() {
        bubble = bubble.with_actions(signs.clone());
    }
    if !foot.is_empty() {
        bubble = bubble.with_footer(Text::new(foot.join("   ")).tone(Tone::Neutral));
    }
    let mut items = vec![
        MenuItem::action("reply", "Reply"),
        MenuItem::action("like", "React with 👍"),
        MenuItem::action("copy", "Copy text"),
    ];
    if mine {
        items.push(MenuItem::action("edit", "Edit"));
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("unsend", "Delete for everybody"));
    }
    let menu = shared(ContextMenu::new(bubble, items));
    let button =
        |icon, name: &str| shared(IconButton::new(icon, name).with_size(IconButtonSize::Sm));
    let like = button(IconName::Smile, "React with 👍");
    let reply = button(IconName::Reply, "Reply");
    let tools = Row::new()
        .with_gap(s.s0_5)
        .push(like.clone())
        .push(reply.clone());
    let side = |menu: Bubble| -> Row {
        let row = Row::new().with_gap(s.s2);
        if mine {
            return row.push_sized(menu, rest());
        }
        let row = if first {
            row.push(Avatar::new(who.name).with_size(AvatarSize::Sm))
        } else {
            row.push(Space::fixed(s.s6, s.s1))
        };
        row.push_sized(menu, rest())
    };
    let wide = RevealActions::new(side(menu.clone()), tools);
    let line = Responsive::new(side(menu.clone()), wide);
    let gap = if first { s.s1_5 } else { s.s0_5 };
    let controls = Controls {
        menu,
        like,
        reply,
        files,
        signs,
        words,
    };
    rows.borrow_mut().insert(id, controls);
    let line = Container::new(line).with_padding(Insets {
        top: gap,
        right: s.s4,
        bottom: s.s0_5,
        left: s.s4,
    });
    Some(Box::new(line))
}

fn lines(chat: &Chat) -> Vec<Line> {
    let mut lines = Vec::with_capacity(chat.said.len() + 64);
    let mut day = None;
    for said in &chat.said {
        if day.replace(said.at.day()) != Some(said.at.day()) {
            lines.push(Line::Day(said.at.day()));
        }
        lines.push(Line::Said(said.id));
    }
    lines
}

/// What the text field is used for.
#[derive(Clone, Copy, PartialEq)]
enum Writing {
    New,
    Answer(u64),
    Change(u64),
}

fn composer() -> Composer {
    Composer::new(ComposerStyle::Minimal)
        .with_placeholder("Write a message")
        .with_audio(false)
        .with_footer(false)
}

pub struct Chats {
    desk: Desk,
    columns: Shared<PageColumns>,
    search: Shared<TextBox>,
    list: Shared<List>,
    nothing: Slot,
    order: Vec<&'static str>,
    open: &'static str,
    history: Option<Shared<WidgetList<Line>>>,
    history_slot: Slot,
    rows: Rows,
    offline: Slot,
    connect: Shared<Button>,
    writing: Writing,
    about: Slot,
    stop: Shared<IconButton>,
    composer: Shared<Composer>,
    drafts: HashMap<&'static str, (Composer, Writing)>,
    before_edit: HashMap<&'static str, (Composer, Writing)>,
    info: Shared<IconButton>,
    details: Slot,
    mute: Shared<Switch>,
    pin: Shared<Switch>,
    shown_settings: (bool, bool),
    known: usize,
    query: String,
}
impl Chats {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let search = shared(
            TextBox::new()
                .with_placeholder("Name")
                .with_label("Find a chat")
                .with_leading_icon(IconName::Search),
        );
        let list = shared(
            List::new(vec![])
                .with_label("Chats")
                .with_excerpts(true)
                .with_variant(ListVariant::Inset),
        );
        let nothing = slot(Space::fixed(0., 0.));
        let history_slot = slot(Space::fill());
        let offline = slot(Space::fixed(0., 0.));
        let about = slot(Space::fixed(0., 0.));
        let composer = shared(composer());
        let details = slot(Space::fill());
        let info = shared(IconButton::new(IconName::Info, "Show who takes part"));
        let chats = Column::new()
            .with_gap(0.)
            .push_sized(padded(search.clone(), s.s3, s.s2), rest())
            .push_sized(nothing.clone(), rest())
            .push_sized(list.clone(), Sizing::fill());
        let below = Column::new()
            .with_gap(s.s2)
            .push_sized(about.clone(), rest())
            .push_sized(composer.clone(), rest());
        let talk = Column::new()
            .with_gap(0.)
            .push_sized(offline.clone(), rest())
            .push_sized(history_slot.clone(), Sizing::fill())
            .push_sized(padded(below, s.s4, s.s3), rest());
        let columns = shared(
            PageColumns::new()
                .column(PageColumn::new("Chat", chats).with_width(260., 320., 440.))
                .column(
                    PageColumn::new("", talk)
                        .with_width(360., 640., 1_200.)
                        .with_tools(info.clone()),
                )
                .column(
                    PageColumn::new("Details", Scrollable::new(details.clone()))
                        .with_width(260., 300., 400.),
                ),
        );
        columns.borrow_mut().set_hidden(2, true);
        let chats = Self {
            columns: columns.clone(),
            search,
            list,
            nothing,
            order: vec![],
            open: "",
            history: None,
            history_slot,
            rows: Rc::default(),
            offline,
            connect: shared(
                Button::new("Connect")
                    .with_variant(ButtonVariant::Secondary)
                    .with_size(ButtonSize::Sm),
            ),
            writing: Writing::New,
            about,
            stop: shared(
                IconButton::new(IconName::Close, "Write something new")
                    .with_size(IconButtonSize::Sm),
            ),
            composer,
            drafts: HashMap::new(),
            before_edit: HashMap::new(),
            info,
            details,
            mute: shared(Switch::new("")),
            pin: shared(Switch::new("")),
            shown_settings: (false, false),
            known: 0,
            query: String::new(),
            desk,
        };
        (chats, columns)
    }

    fn show(&mut self, id: &'static str, at: Option<u64>) {
        let store = self.desk.store.clone();
        if self.open != id {
            // The composer also owns the attachments, selection and undo history.
            let (next, writing) = self
                .drafts
                .remove(id)
                .unwrap_or_else(|| (composer(), Writing::New));
            let previous = std::mem::replace(&mut *self.composer.borrow_mut(), next);
            if !self.open.is_empty() {
                self.drafts.insert(self.open, (previous, self.writing));
            }
            self.open = id;
            self.rows.borrow_mut().clear();
            let data = store.borrow();
            let Some(chat) = data.chat(id) else { return };
            let (from, rows) = (store.clone(), self.rows.clone());
            let make = move |line: &Line| -> Box<dyn Widget> {
                let data = from.borrow();
                match *line {
                    Line::Day(day) => day_line(day),
                    Line::Said(message_id) => data
                        .chat(id)
                        .and_then(|chat| message(&data, chat, message_id, &rows))
                        .unwrap_or_else(|| Box::new(Space::fixed(0., 0.))),
                }
            };
            let unread = chat.first_unread().filter(|_| chat.unread > 0);
            let history = WidgetList::new(lines(chat), make)
                .with_label(format!("Messages in {}", chat.title))
                .with_reading_position(ReadingPosition::open(unread.map(Line::Said)));
            let history = shared(history);
            put(&self.history_slot, history.clone());
            self.history = Some(history);
            self.known = chat.said.len();
            let mut columns = self.columns.borrow_mut();
            columns.set_title(1, &chat.title);
            drop((columns, data));
            self.write(writing);
        }
        if let (Some(message), Some(history)) = (at, &self.history) {
            history
                .borrow_mut()
                .scroll_to(&Line::Said(message), RowAlign::Center);
        }
        store.borrow_mut().changed();
    }
    /// A chat counts as read once it is on the screen, not when it is only ready behind another.
    fn read_what_is_shown(&self) {
        if self.columns.borrow().visible().contains(&1) {
            self.desk.store.borrow_mut().read_chat(self.open);
        }
    }
    /// Says above the field what the next message is.
    fn write(&mut self, writing: Writing) {
        self.writing = writing;
        let data = self.desk.store.borrow();
        let (Writing::Answer(id) | Writing::Change(id)) = writing else {
            put(&self.about, Space::fixed(0., 0.));
            return;
        };
        let said = data
            .chat(self.open)
            .and_then(|c| c.said.iter().find(|m| m.id == id));
        let Some(said) = said else { return };
        let words = match writing {
            Writing::Change(_) => "Change your message".to_owned(),
            _ => format!("Answer to {}", data.person(said.from).first()),
        };
        let line = RichText::new([
            TextSpan::new(words).weight(FontWeight::SemiBold),
            TextSpan::new(format!("   {}", parse_markdown(&said.text).plain_text(80)))
                .tone(Tone::Neutral),
        ]);
        let row = Row::new()
            .with_gap(space().s2)
            .push_sized(line, rest())
            .push(self.stop.clone());
        put(&self.about, row);
    }
    fn finish_edit(&mut self) {
        if let Some((draft, writing)) = self.before_edit.remove(self.open) {
            *self.composer.borrow_mut() = draft;
            self.write(writing);
        }
    }
    fn act(&mut self, message: u64, action: &str) {
        let store = self.desk.store.clone();
        let text = || {
            let data = store.borrow();
            let chat = data.chat(self.open)?;
            let said = chat.said.iter().find(|m| m.id == message)?;
            Some(said.text.clone())
        };
        match action {
            "reply" => {
                self.finish_edit();
                self.write(Writing::Answer(message));
            }
            "like" => store.borrow_mut().react(self.open, message, "👍"),
            "copy" => {
                if let Some(text) = text() {
                    let _ = SystemClipboard::new().write_text(&text);
                    self.desk.say("Copied", None);
                }
            }
            "edit" => {
                if let Some(text) = text() {
                    if !matches!(self.writing, Writing::Change(_)) {
                        let draft = std::mem::replace(&mut *self.composer.borrow_mut(), composer());
                        self.before_edit.insert(self.open, (draft, self.writing));
                    }
                    self.composer.borrow_mut().set_value(text);
                    self.write(Writing::Change(message));
                }
            }
            "unsend" => {
                if self.writing == Writing::Change(message) {
                    self.finish_edit();
                }
                let undo = store.borrow_mut().unsend(self.open, message);
                self.desk.say("Message deleted", undo);
            }
            other => {
                if let Some(sign) = other.strip_prefix("sign ") {
                    store.borrow_mut().react(self.open, message, sign);
                }
            }
        }
    }
    fn send(&mut self, submission: Submission) {
        let mut data = self.desk.store.borrow_mut();
        let sent = match self.writing {
            Writing::Change(id) => {
                data.edit(self.open, id, &submission.text);
                drop(data);
                return self.finish_edit();
            }
            writing => {
                let answers = match writing {
                    Writing::Answer(id) => Some(id),
                    _ => None,
                };
                let files = submission.attachments.iter();
                let files = files.map(|f| Attached::new(f, 240_000)).collect();
                data.send(self.open, &submission.text, answers, files)
            }
        };
        drop(data);
        self.composer.borrow_mut().set_value("");
        self.write(Writing::New);
        if let (Some(_), Some(history)) = (sent, self.history.clone()) {
            self.refresh_history(&history);
            history.borrow_mut().jump_to_latest();
        }
    }
    fn refresh_history(&mut self, history: &Shared<WidgetList<Line>>) {
        let data = self.desk.store.borrow();
        let Some(chat) = data.chat(self.open) else {
            return;
        };
        let mut history = history.borrow_mut();
        history.set_keys(lines(chat));
        let seen: Vec<_> = self.rows.borrow().keys().copied().collect();
        for id in seen {
            history.invalidate(&Line::Said(id));
        }
        if chat.said.len() > self.known {
            let new = chat.said[self.known..].iter().filter(|m| m.from != ME);
            history.arrived(new.map(|m| Line::Said(m.id)));
        }
        self.known = chat.said.len();
    }
    fn details(&self, data: &Data, chat: &Chat) -> impl Widget + 'static {
        let s = space();
        let mut people = Column::new().with_gap(s.s3);
        for &i in &chat.people {
            let person = data.person(i);
            let words = Column::new()
                .with_gap(0.)
                .push(Text::new(person.name).weight(FontWeight::Medium))
                .push(
                    Text::new(format!("{}, {}", person.role, person.presence.words()))
                        .tone(Tone::Neutral),
                );
            people = people.push(
                Row::new()
                    .with_gap(s.s3)
                    .push(Avatar::new(person.name).with_status(status(person.presence)))
                    .push_sized(words, rest()),
            );
        }
        let all = Column::new()
            .with_gap(s.s5)
            .push(Text::new(chat.topic).tone(Tone::Neutral))
            .push(FormRow::new("Quiet", self.mute.clone()).with_description("No alerts, no number"))
            .push(FormRow::new("Keep at the top", self.pin.clone()))
            .push(SectionTitle::new(format!("{} people", chat.people.len())))
            .push(people);
        padded(all, s.s4, s.s2)
    }
}
/// "Today, 9:31" for the line of a mail.
pub fn day_and_time(at: At) -> String {
    format!("{}, {}", day_name(at.day()), at.clock())
}
pub fn status(presence: Presence) -> AvatarStatus {
    match presence {
        Presence::Here => AvatarStatus::Online,
        Presence::Away => AvatarStatus::Idle,
        Presence::Busy => AvatarStatus::Busy,
        Presence::Offline => AvatarStatus::Offline,
    }
}

impl Screen for Chats {
    fn react(&mut self, _root: &mut Root, _event: &Event) {
        self.read_what_is_shown();
        if self.list.borrow_mut().was_activated() {
            let row = self.list.borrow().selected_index();
            if let Some(&id) = row.and_then(|i| self.order.get(i)) {
                self.show(id, None);
                self.columns.borrow_mut().show(1);
            }
        }
        if self.search.borrow().value() != self.query {
            self.query = self.search.borrow().value().to_owned();
            self.refresh();
        }
        if self.info.borrow_mut().was_clicked() {
            let mut columns = self.columns.borrow_mut();
            let hidden = columns.is_hidden(2);
            columns.set_hidden(2, !hidden);
            columns.show(if hidden { 2 } else { 1 });
            self.info.borrow_mut().set_pressed(hidden);
        }
        if self.stop.borrow_mut().was_clicked() {
            if matches!(self.writing, Writing::Change(_)) {
                self.finish_edit();
            } else {
                self.write(Writing::New);
            }
        }
        if self.connect.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().set_online(true);
            self.desk.say("Connected again. What waited is sent.", None);
        }
        let action = self.composer.borrow_mut().take_action();
        match action {
            Some(ComposerAction::Send(submission)) => self.send(submission),
            Some(ComposerAction::Attach) if matches!(self.writing, Writing::Change(_)) => {
                self.desk.say("Only the text can be edited", None);
            }
            Some(ComposerAction::Attach) => {
                let mut composer = self.composer.borrow_mut();
                composer.add_attachment("Room three.png");
            }
            _ => {}
        }
        let mut wanted = vec![];
        for (&id, row) in self.rows.borrow().iter() {
            if let Some(action) = row.menu.borrow_mut().take_action() {
                wanted.push((id, action));
            }
            for (button, action) in [(&row.like, "like"), (&row.reply, "reply")] {
                if button.borrow_mut().was_clicked() {
                    wanted.push((id, action.into()));
                }
            }
            if let Some((sign, _)) = row.signs.borrow_mut().take_toggle() {
                wanted.push((id, format!("sign {sign}")));
            }
            if let Some(event) = row.files.borrow_mut().take_event() {
                match event {
                    AttachmentEvent::Preview(name) => {
                        let data = self.desk.store.borrow();
                        match data.files.iter().find(|f| f.name == name) {
                            Some(file) => self.desk.go(Target::File(file.id)),
                            None => self
                                .desk
                                .say(format!("{name} is not in the files yet"), None),
                        }
                    }
                    AttachmentEvent::Save(name) => self.desk.say(format!("{name} saved"), None),
                    _ => {}
                }
            }
            let link = row
                .words
                .as_ref()
                .and_then(|w| w.borrow_mut().take_activated_link());
            if let Some(link) = link {
                self.desk.say(format!("Opens {link} in the browser"), None);
            }
        }
        for (id, action) in wanted {
            self.act(id, &action);
        }
        let set = (
            self.mute.borrow().is_checked(),
            self.pin.borrow().is_checked(),
        );
        // Until refresh the switches still describe the room we just left.
        if set != self.shown_settings {
            let mut data = self.desk.store.borrow_mut();
            if let Some(chat) = data.chat_mut(self.open) {
                (chat.muted, chat.pinned) = set;
                data.changed();
            }
        }
    }
    fn refresh(&mut self) {
        if self.open.is_empty() {
            self.show("exhibition", None);
        }
        let store = self.desk.store.clone();
        let data = store.borrow();
        let query = self.search.borrow().value().to_lowercase();
        let fits = |c: &&Chat| {
            c.title.to_lowercase().contains(&query)
                || c.people
                    .iter()
                    .any(|&p| p != ME && data.person(p).name.to_lowercase().contains(&query))
        };
        let chats: Vec<_> = data.chats_in_order().into_iter().filter(fits).collect();
        self.order = chats.iter().map(|c| c.id).collect();
        let rows = chats.iter().map(|c| {
            let row = ListRowItem::new(c.id, &c.title)
                .with_description(preview(&data, c))
                .with_meta(c.last().map_or_else(String::new, |s| s.at.short()))
                .with_selected(c.id == self.open);
            if c.unread > 0 && !c.muted {
                row.with_badge(c.unread.to_string())
            } else {
                row
            }
        });
        let mut list = self.list.borrow_mut();
        list.set_items(rows.collect());
        for chat in &chats {
            list.set_unread(chat.id, chat.unread > 0);
            let other = chat.people.iter().find(|&&p| p != ME);
            let face = match other.filter(|_| !chat.group) {
                Some(&other) => {
                    let who = data.person(other);
                    Avatar::new(who.name).with_status(status(who.presence))
                }
                None => Avatar::new(&chat.title),
            };
            list.set_row_avatar(chat.id, face);
        }
        drop(list);
        if chats.is_empty() {
            let empty = EmptyState::new("No chat found", "Try the name of a person or a group.");
            put(&self.nothing, empty);
        } else {
            put(&self.nothing, Space::fixed(0., 0.));
        }
        if data.online {
            put(&self.offline, Space::fixed(0., 0.));
        } else {
            let waiting = match data.waiting() {
                0 => "You can read and write. Messages are sent later.".into(),
                1 => "One message waits for the connection.".into(),
                n => format!("{n} messages wait for the connection."),
            };
            let words = RichText::new([
                TextSpan::new("No connection.  ").weight(FontWeight::SemiBold),
                TextSpan::new(waiting).tone(Tone::Neutral),
            ]);
            let s = space();
            let row = Row::new()
                .with_gap(s.s2)
                .push(Icon::new(IconName::Warning))
                .push_sized(words, rest())
                .push(self.connect.clone());
            put(&self.offline, padded(row, s.s4, s.s2));
        }
        if let Some(chat) = data.chat(self.open) {
            self.shown_settings = (chat.muted, chat.pinned);
            self.mute.borrow_mut().set_checked(chat.muted);
            self.pin.borrow_mut().set_checked(chat.pinned);
            put(&self.details, self.details(&data, chat));
        }
        drop(data);
        if let Some(history) = self.history.clone() {
            self.refresh_history(&history);
        }
    }
    fn open(&mut self, target: &Target) {
        match *target {
            Target::Chat(id, message) => {
                self.show(id, message);
                self.columns.borrow_mut().show(1);
            }
            Target::Person(person) => {
                let data = self.desk.store.borrow();
                let mut chats = data.chats.iter();
                let id = chats
                    .find(|c| !c.group && c.people.contains(&person))
                    .map(|c| c.id);
                drop(data);
                match id {
                    Some(id) => {
                        self.show(id, None);
                        self.columns.borrow_mut().show(1);
                    }
                    None => self.desk.say("You have no chat with this person yet", None),
                }
            }
            _ => {}
        }
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() > 0
    }
}
