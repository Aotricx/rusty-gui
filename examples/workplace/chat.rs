//! Chats: who wrote lately, the conversation with its whole history, and who takes part.
use super::{
    data::*,
    emoji::{self, Picker, Purpose},
    find::Find,
    home::preview,
    links,
    participants::HELPER,
    parts::*,
    people::NewChat,
};
use rusty_gui::prelude::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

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
    /// What the message answers, which leads there.
    source: Option<(u64, Shared<Card>)>,
}
type Rows = Rc<RefCell<HashMap<u64, Controls>>>;

/// Whether the words need more than plain text to look right.
fn marked(text: &str) -> bool {
    text.contains(['*', '`', '[', '#']) || text.contains("\n- ") || text.contains("://")
}

/// The words with the names of people in bold, if there are any.
fn with_names(data: &Data, chat: &Chat, text: &str) -> Option<String> {
    if !text.contains('@') || text.contains('`') {
        return None;
    }
    let mut out = text.to_owned();
    let everybody = data.askable(chat).into_iter().chain([ME]);
    for who in everybody.map(|p| data.person(p)) {
        for name in [who.name, who.first()] {
            let at = format!("@{name}");
            if out.contains(&at) && !out.contains(&format!("**{at}")) {
                out = out.replace(&at, &format!("**{at}**"));
            }
        }
    }
    (out != text).then_some(out)
}

fn day_line(day: i64) -> Box<dyn Widget> {
    let s = space();
    Box::new(padded(
        Rule::horizontal().with_label(day_name(day)),
        s.s4,
        s.s2,
    ))
}

fn message(
    data: &Data,
    chat: &Chat,
    id: u64,
    rows: &Rows,
    marked_id: Option<u64>,
) -> Option<Box<dyn Widget>> {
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

    let named = with_names(data, chat, &said.text);
    let words = named.or_else(|| marked(&said.text).then(|| said.text.clone()));
    let words = words.map(|w| shared(MarkdownView::new(&w).with_natural_size(true)));
    let files = shared(AttachmentTray::new(said.files.iter().map(|f| {
        AttachmentItem::new(&f.name, &f.name)
            .with_size(f.bytes)
            .with_actions([AttachmentAction::Preview, AttachmentAction::Save])
    })));
    let mut body = Column::new().with_gap(s.s2);
    body = match &words {
        Some(words) => body.push(words.clone()),
        None if emoji::only(&said.text) => body.push(Text::new(&said.text).with_scale(2.)),
        None => body.push(Text::new(&said.text)),
    };
    if let Some(card) = links::preview(data, &said.text) {
        body = body.push(card.with_variant(CardVariant::Dense));
    }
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
        .with_marked(marked_id == Some(id))
        .with_width_cap(0.86);
    if first && !mine {
        bubble = bubble.with_header(RichText::new([
            TextSpan::new(who.name).weight(FontWeight::SemiBold),
            TextSpan::new(if said.from >= HELPER {
                format!("   automated   {}", said.at.clock())
            } else {
                format!("   {}", said.at.clock())
            })
            .tone(Tone::Neutral),
        ]));
    }
    let mut source = None;
    if let Some(answers) = said.reply_to {
        match chat.said.iter().find(|m| m.id == answers) {
            Some(quoted) => {
                let words = parse_markdown(&quoted.text).plain_text(90);
                let card = Card::new()
                    .with_variant(CardVariant::Dense)
                    .with_title(data.person(quoted.from).name)
                    .with_subtitle(words)
                    .with_subtitle_lines(2)
                    .with_action(true);
                let card = shared(card);
                bubble = bubble.with_quote(card.clone());
                source = Some((answers, card));
            }
            None => {
                let gone = Text::new("The message it answers was deleted.");
                bubble = bubble.with_quote(gone.tone(Tone::Neutral));
            }
        }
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
        MenuItem::action("sign", "React with another emoji"),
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
    let like = button(IconName::Smile, "React with an emoji");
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
            row.push(data.face(who.name).with_size(AvatarSize::Sm))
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
        source,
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

type Field = Completion<Composer>;
/// What can be typed after a slash at the beginning of a message.
const SLASH: [(&str, &str, IconName); 6] = [
    ("meet", "Plan an event", IconName::Calendar),
    ("note", "Start a note", IconName::Note),
    ("picture", "Attach a picture", IconName::Picture),
    (
        "busy",
        "Show everybody that you are busy",
        IconName::BellOff,
    ),
    (
        "here",
        "Show everybody that you are available",
        IconName::Bell,
    ),
    ("quiet", "No alerts from this chat", IconName::VolumeOff),
];
/// Where a name or a command begins before the caret, and what is typed of it.
fn asked(text: &str, caret: usize) -> Option<(usize, bool, String)> {
    let end = text.char_indices().nth(caret).map_or(text.len(), |c| c.0);
    let before = &text[..end];
    if let Some(command) = before.strip_prefix('/') {
        let typed = !command.contains(char::is_whitespace);
        return typed.then(|| (0, true, command.to_lowercase()));
    }
    let start = before.rfind('@')?;
    let word = before[..start].chars().next_back();
    let query = &before[start + 1..];
    let name = !query.contains('\n') && query.chars().count() <= 40;
    let fits = name && word.is_none_or(char::is_whitespace);
    fits.then(|| (start, false, query.to_lowercase()))
}

fn field(emoji: &Shared<IconButton>) -> Field {
    Completion::new(composer().with_tool(emoji.clone())).with_tab_accept(true)
}
fn composer() -> Composer {
    Composer::new(ComposerStyle::Minimal)
        .with_placeholder("Write a message")
        .with_audio(false)
        .with_footer(false)
}

pub struct Chats {
    fold: Shared<IconButton>,
    faces: Shared<List>,
    conversation: Slot,
    talk: Slot,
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
    composer: Shared<Field>,
    files: Option<super::attachments::Picker>,
    emoji: Shared<IconButton>,
    picker: Option<Picker>,
    recent: Vec<String>,
    start: Shared<IconButton>,
    starting: Option<NewChat>,
    /// A command that asks for a dialog as soon as the window is at hand.
    asked: Option<&'static str>,
    typing: Slot,
    members: Shared<List>,
    leads: Shared<List>,
    leave: Shared<Button>,
    /// The message a quote or a search led to, for a moment.
    marked: Rc<Cell<Option<u64>>>,
    marked_ms: f32,
    /// Whether the chat has no message yet.
    blank: bool,
    drafts: HashMap<&'static str, (Field, Writing)>,
    before_edit: HashMap<&'static str, (Field, Writing)>,
    info: Shared<IconButton>,
    find: Shared<IconButton>,
    finding: Option<Find>,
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
        let quiet = |icon, name| IconButton::new(icon, name).with_variant(ButtonVariant::Ghost);
        let emoji = shared(quiet(IconName::Smile, "Add an emoji"));
        let composer = shared(field(&emoji));
        let start = shared(IconButton::new(IconName::Edit, "New chat"));
        let typing = slot(Space::fixed(0., 0.));
        let details = slot(Space::fill());
        let info = shared(IconButton::new(IconName::Info, "Show who takes part"));
        let find = shared(IconButton::new(IconName::Search, "Search in this chat"));
        let fold = shared(quiet(IconName::Columns, "Chat shortcuts"));
        let faces = shared(
            List::new(vec![])
                .with_label("Conversations by face")
                .with_variant(ListVariant::Plain),
        );
        let tools = Row::new()
            .with_gap(s.s2)
            .push(fold.clone())
            .push(find.clone())
            .push(info.clone());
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
            // Always there, so nothing moves when somebody begins to write.
            .push_sized(
                padded(typing.clone(), s.s5, 0.),
                rest().with_height(Length::Fixed(s.s5)),
            )
            .push_sized(
                Container::new(below)
                    .with_padding(Insets {
                        top: 0.,
                        right: s.s4,
                        bottom: s.s3,
                        left: s.s4,
                    })
                    .with_fill(),
                rest(),
            );
        let talk = slot(talk);
        let conversation = slot(talk.clone());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Chat", chats)
                        .with_width(260., 320., 440.)
                        .with_tools(start.clone()),
                )
                .column(
                    PageColumn::new("", conversation.clone())
                        .with_width(360., 640., 1_200.)
                        .with_tools(tools),
                )
                .column(
                    PageColumn::new("Details", Scrollable::new(details.clone()))
                        .with_width(260., 300., 400.),
                ),
        );
        columns.borrow_mut().set_hidden(2, true);
        let chats = Self {
            fold,
            faces,
            conversation,
            talk,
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
            files: None,
            emoji,
            picker: None,
            recent: ["👍", "🎉", "👀"].map(Into::into).into(),
            start,
            starting: None,
            asked: None,
            typing,
            members: shared(
                List::new(vec![])
                    .with_label("Who takes part")
                    .with_variant(ListVariant::Plain),
            ),
            leave: shared(Button::new("Leave group").with_variant(ButtonVariant::Danger)),
            leads: shared(
                List::new(vec![])
                    .with_label("More about this chat")
                    .with_variant(ListVariant::Plain),
            ),
            marked: Rc::default(),
            marked_ms: 0.,
            blank: false,
            drafts: HashMap::new(),
            before_edit: HashMap::new(),
            info,
            find,
            finding: None,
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

    fn shortcuts(&self, show: bool) {
        self.fold.borrow_mut().set_pressed(show);
        let mut columns = self.columns.borrow_mut();
        columns.set_hidden(0, show);
        if show {
            columns.show(1);
            let s = space();
            let width = s.s8 + s.s5 + s.s2;
            put(
                &self.conversation,
                Row::new()
                    .with_gap(0.)
                    .push_sized(
                        self.faces.clone(),
                        Sizing::fill().with_width(Length::Fixed(width)),
                    )
                    .push_sized(self.talk.clone(), Sizing::fill()),
            );
        } else {
            put(&self.conversation, self.talk.clone());
        }
    }

    fn show(&mut self, id: &'static str, at: Option<u64>) {
        let store = self.desk.store.clone();
        if self.open != id {
            // The composer also owns the attachments, selection and undo history.
            let (next, writing) = self
                .drafts
                .remove(id)
                .unwrap_or_else(|| (field(&self.emoji), Writing::New));
            let previous = std::mem::replace(&mut *self.composer.borrow_mut(), next);
            if !self.open.is_empty() {
                self.drafts.insert(self.open, (previous, self.writing));
            }
            self.open = id;
            self.rows.borrow_mut().clear();
            let data = store.borrow();
            let Some(chat) = data.chat(id) else { return };
            let (from, rows) = (store.clone(), self.rows.clone());
            self.marked.set(None);
            let marked = self.marked.clone();
            let make = move |line: &Line| -> Box<dyn Widget> {
                let data = from.borrow();
                match *line {
                    Line::Day(day) => day_line(day),
                    Line::Said(message_id) => data
                        .chat(id)
                        .and_then(|chat| message(&data, chat, message_id, &rows, marked.get()))
                        .unwrap_or_else(|| Box::new(Space::fixed(0., 0.))),
                }
            };
            let unread = chat.first_unread().filter(|_| chat.unread > 0);
            let history = WidgetList::new(lines(chat), make)
                .with_label(format!("Messages in {}", chat.title))
                .with_reading_position(ReadingPosition::open(unread.map(Line::Said)));
            let history = shared(history);
            self.blank = chat.said.is_empty();
            if self.blank {
                let hello = EmptyState::new("Say hello", "This is the beginning of the chat.");
                put(&self.history_slot, hello);
            } else {
                put(&self.history_slot, history.clone());
            }
            self.history = Some(history);
            self.known = chat.said.len();
            let mut columns = self.columns.borrow_mut();
            columns.set_title(1, &chat.title);
            drop((columns, data));
            self.write(writing);
        }
        if let Some(message) = at {
            self.lead_to(message);
        }
        store.borrow_mut().changed();
    }
    /// Brings a message into view and marks it for a moment.
    fn lead_to(&mut self, message: u64) {
        let Some(history) = &self.history else { return };
        let mut history = history.borrow_mut();
        let before = self.marked.replace(Some(message));
        self.marked_ms = 2_500.;
        for id in before.into_iter().chain([message]) {
            history.invalidate(&Line::Said(id));
        }
        history.scroll_to(&Line::Said(message), RowAlign::Center);
    }
    /// Offers names after an at sign and commands after a slash.
    fn offer(&mut self) {
        let mut field = self.composer.borrow_mut();
        let editor = field.editor().editor();
        let found = asked(editor.value(), editor.caret());
        let Some((start, command, query)) = found else {
            field.dismiss();
            return;
        };
        let end = start + 1 + query_len(editor.value(), start, editor.caret());
        let Some(ticket) = field.begin(start..end) else {
            return;
        };
        let data = self.desk.store.borrow();
        let items: Vec<_> = if command {
            let fitting = SLASH.iter().filter(|c| c.0.starts_with(&query));
            let row = |c: &(&str, &str, IconName)| {
                Suggestion::new(c.0, format!("/{}", c.0))
                    .with_icon(c.2)
                    .with_detail(c.1)
            };
            fitting
                .map(|c| CompletionItem::from_suggestion(row(c)))
                .collect()
        } else {
            let Some(chat) = data.chat(self.open) else {
                return;
            };
            let all = data.askable(chat).into_iter().map(|p| (p, data.person(p)));
            let fits = |p: &&(usize, &Person)| {
                let name = p.1.name.to_lowercase();
                name.starts_with(&query) || name.split(' ').any(|word| word.starts_with(&query))
            };
            let all: Vec<_> = all.collect();
            all.iter()
                .filter(fits)
                .map(|(p, who)| {
                    let face = data.face(who.name).with_status(status(who.presence));
                    let row = Suggestion::new(p.to_string(), who.name)
                        .with_avatar(face)
                        .with_detail(who.role);
                    CompletionItem::from_suggestion(row).with_text(format!("@{} ", who.name))
                })
                .collect()
        };
        field.supply(ticket, items);
    }
    /// Does what was chosen after a slash.
    fn command(&mut self, name: &str) {
        let presence = match name {
            "meet" => return self.desk.go(Target::Command("event")),
            "note" => return self.desk.go(Target::Command("note")),
            "picture" => {
                let mut field = self.composer.borrow_mut();
                if matches!(self.writing, Writing::Change(_)) {
                    return self.desk.say("Only the text can be edited", None);
                }
                let picture = "Room 3.png";
                if let Some(file) = super::attachments::sample(picture) {
                    let editor = field.editor_mut();
                    if editor.attachments().any(|name| name == picture) {
                        return;
                    }
                    if let Err(why) = file.check(editor.attachments().len()) {
                        return self.desk.trouble(why);
                    }
                    editor.add_attachment(picture);
                }
                return;
            }
            "quiet" => {
                self.mute.borrow_mut().set_checked(true);
                self.desk.say("No alerts from this chat", None);
                return;
            }
            "busy" => Presence::Busy,
            _ => Presence::Here,
        };
        let mut data = self.desk.store.borrow_mut();
        let was = std::mem::replace(&mut data.people[ME].presence, presence);
        let undo = data.undoable(move |data| data.people[ME].presence = was);
        let words = format!("You are shown as: {}", presence.words());
        self.desk.say(words, Some(undo));
    }
    /// A chat counts as read once it is on the screen, not when it is only ready behind another.
    fn read_what_is_shown(&self) {
        let front = self.desk.store.borrow().in_front;
        if front && self.columns.borrow().visible().contains(&1) {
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
                        let next = field(&self.emoji);
                        let draft = std::mem::replace(&mut *self.composer.borrow_mut(), next);
                        self.before_edit.insert(self.open, (draft, self.writing));
                    }
                    self.composer.borrow_mut().editor_mut().set_value(text);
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
                let files = files
                    .filter_map(|f| super::attachments::sample(f))
                    .collect();
                data.send(self.open, &submission.text, answers, files)
            }
        };
        drop(data);
        self.composer.borrow_mut().editor_mut().set_value("");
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
        if self.blank && !chat.said.is_empty() {
            self.blank = false;
            put(&self.history_slot, history.clone());
        }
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
        let mut people = self.members.borrow_mut();
        let everybody = || {
            let me = chat.people.contains(&ME).then_some(ME);
            me.into_iter().chain(data.askable(chat))
        };
        let rows = everybody().map(|i| {
            let person = data.person(i);
            let about = if i >= HELPER {
                person.role.to_owned()
            } else {
                format!("{}, {}", person.role, person.presence.words())
            };
            ListRowItem::new(i.to_string(), person.name).with_description(about)
        });
        people.set_items(rows.collect());
        for i in everybody() {
            let person = data.person(i);
            let face = data.face(person.name).with_status(status(person.presence));
            people.set_row_avatar(&i.to_string(), face);
        }
        drop(people);
        let more = [
            ("links", "Links", IconName::Link),
            ("members", "Roles and invitations", IconName::People),
            ("participants", "Automated participants", IconName::Sparkles),
        ];
        let more = more.iter().filter(|m| m.0 != "members" || chat.group);
        let mut leads = self.leads.borrow_mut();
        leads.set_items(more.clone().map(|m| ListRowItem::new(m.0, m.1)).collect());
        for m in more {
            leads.set_row_icon(m.0, m.2);
        }
        drop(leads);
        let all = Column::new()
            .with_gap(s.s5)
            .push(Text::new(chat.topic).tone(Tone::Neutral))
            .push(FormRow::new("Quiet", self.mute.clone()).with_description("No alerts, no number"))
            .push(FormRow::new("Keep at the top", self.pin.clone()));
        let all = if chat.group {
            all.push(self.leave.clone())
        } else {
            all
        };
        let all = all
            .push(SectionTitle::new(format!("{} people", chat.people.len())))
            .push_sized(self.members.clone(), rest())
            .push(SectionTitle::new("More"))
            .push_sized(self.leads.clone(), rest());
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

fn writes(words: String) -> Text {
    Text::new(words).tone(Tone::Neutral).with_scale(0.9)
}
/// The bytes between the sign at `start` and the caret.
fn query_len(text: &str, start: usize, caret: usize) -> usize {
    let end = text.char_indices().nth(caret).map_or(text.len(), |c| c.0);
    end - start - 1
}
/// Lets answers arrive while time goes by, whatever screen is in front.
pub fn advance(desk: &Desk, root: &mut Root, event: &Event) {
    let mut data = desk.store.borrow_mut();
    if !data.online || data.coming.is_empty() {
        return;
    }
    if let Event::Tick { dt_ms } = event {
        data.wait_for_answers(*dt_ms);
        root.repaint();
    }
    root.request_tick();
}

impl Data {
    // Remove the local conversation, retaining it for Undo just like other local deletions.
    fn leave_group(&mut self, key: &str) -> Option<u64> {
        let index = self.chats.iter().position(|c| c.group && c.id == key)?;
        let mut group = self.chats.remove(index);
        let messages = std::mem::take(&mut group.said);
        let mut remaining = group.clone();
        group.said = messages;
        remaining.people.retain(|&p| p != ME);
        remaining.unread = 0;
        self.former_groups.push(remaining);
        Some(self.undoable(move |data| {
            data.former_groups.retain(|c| c.id != group.id);
            data.chats.insert(index.min(data.chats.len()), group);
        }))
    }
}
impl Screen for Chats {
    fn react(&mut self, root: &mut Root, event: &Event) {
        if self.leave.borrow_mut().was_clicked() {
            if let Some(chat) = self.desk.store.borrow().chat(self.open).filter(|c| c.group) {
                let dialog=Dialog::new(format!("Leave {}?",chat.title))
                    .with_body("This conversation will disappear from your list. Other members keep their messages.")
                    .with_actions("Cancel","Leave").with_danger();
                self.desk.ask("leave-group", dialog);
            }
            return;
        }
        if root.take_answer("leave-group") == Some(DialogResult::Confirmed) {
            let token = self.desk.store.borrow_mut().leave_group(self.open);
            if let Some(token) = token {
                self.shortcuts(false);
                self.columns.borrow_mut().set_hidden(2, true);
                self.info.borrow_mut().set_pressed(false);
                self.columns.borrow_mut().show(0);
                let next = self
                    .desk
                    .store
                    .borrow()
                    .chats_in_order()
                    .first()
                    .map(|c| c.id);
                if let Some(next) = next {
                    self.show(next, None);
                }
                self.desk.say("Left the group", Some(token));
            }
            return;
        }
        if self.fold.borrow_mut().was_clicked() {
            let show = !self.columns.borrow().is_hidden(0);
            self.shortcuts(show);
            root.repaint();
        }
        if self.columns.borrow_mut().take_change() == Some(0) {
            self.shortcuts(false);
        }
        self.read_what_is_shown();
        let asked = self.asked.take();
        if self.start.borrow_mut().was_clicked() || asked == Some("chat") {
            self.starting = Some(NewChat::open(root, &self.desk));
        }
        if let Some(id) = NewChat::react(&mut self.starting, root, &self.desk) {
            self.show(id, None);
            self.columns.borrow_mut().show(1);
            root.focus(self.composer.id());
        }
        if self.emoji.borrow_mut().was_clicked() || asked == Some("emoji") {
            self.picker = Some(Picker::open(root, Purpose::Write, &self.recent));
        }
        if let Some((purpose, sign)) = Picker::react(&mut self.picker, root) {
            emoji::remember(&mut self.recent, &sign);
            match purpose {
                Purpose::Write => {
                    self.composer.borrow_mut().editor_mut().insert(&sign);
                    root.focus(self.composer.id());
                }
                Purpose::React(id) => {
                    self.desk.store.borrow_mut().react(self.open, id, &sign);
                }
            }
        }
        let chosen = self.composer.borrow_mut().take_intent();
        if let Some(intent) = chosen {
            if SLASH.iter().any(|c| c.0 == intent.key) {
                self.composer.borrow_mut().editor_mut().set_value("");
                self.command(&intent.key);
            }
        }
        self.offer();
        if let (Some(id), Event::Tick { dt_ms }) = (self.marked.get(), event) {
            self.marked_ms -= dt_ms;
            if self.marked_ms <= 0. {
                self.marked.set(None);
                if let Some(history) = &self.history {
                    history.borrow_mut().invalidate(&Line::Said(id));
                }
                root.repaint();
            }
        }
        if self.marked.get().is_some() {
            root.request_tick();
        }
        if self.members.borrow_mut().was_activated() {
            let list = self.members.borrow();
            let who = list.selected_index().and_then(|i| {
                let data = self.desk.store.borrow();
                let chat = data.chat(self.open)?;
                let me = chat.people.contains(&ME).then_some(ME);
                me.into_iter().chain(data.askable(chat)).nth(i)
            });
            match who {
                Some(who) if who >= HELPER => {
                    let of = (who - HELPER) as u64;
                    self.desk.go(Target::Page("participants", of));
                }
                Some(who) => self.desk.go(Target::Person(who)),
                None => {}
            }
        }
        if self.leads.borrow_mut().was_activated() {
            let list = self.leads.borrow();
            let place = {
                let data = self.desk.store.borrow();
                data.chats.iter().position(|c| c.id == self.open)
            };
            let place = place.unwrap_or(0) as u64;
            match list.selected_ids().first().copied() {
                Some("links") => self.desk.go(Target::Page("links", place)),
                Some("members") => self.desk.go(Target::Page("members", place)),
                Some(_) => self.desk.go(Target::Page("participants", 0)),
                None => {}
            }
        }
        let shortcuts = self.faces.borrow_mut().was_activated();
        if shortcuts || self.list.borrow_mut().was_activated() {
            let row = if shortcuts {
                self.faces.borrow().selected_index()
            } else {
                self.list.borrow().selected_index()
            };
            if let Some(&id) = row.and_then(|i| self.order.get(i)) {
                self.show(id, None);
                self.columns.borrow_mut().show(1);
            }
        }
        if self.search.borrow().value() != self.query {
            self.query = self.search.borrow().value().to_owned();
            self.refresh();
        }
        if self.find.borrow_mut().was_clicked() || asked == Some("find") {
            self.finding = Find::open(root, &self.desk, self.open);
        }
        if let Some(message) = Find::react(&mut self.finding, root, &self.desk) {
            self.lead_to(message);
            root.request_tick();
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
        if self.files.is_some() {
            let mut field = self.composer.borrow_mut();
            let editor = field.editor_mut();
            let picked =
                super::attachments::Picker::take(&mut self.files, root, editor.attachments());
            if let Some(file) = picked {
                editor.add_attachment(file.name);
            }
        }
        let action = self.composer.borrow_mut().editor_mut().take_action();
        match action {
            Some(ComposerAction::Send(submission)) => self.send(submission),
            Some(ComposerAction::Preview(name)) => {
                let files = self
                    .composer
                    .borrow()
                    .editor()
                    .attachments()
                    .filter_map(super::attachments::sample)
                    .collect::<Vec<_>>();
                self.desk.attachment(AttachmentEvent::Preview(name), &files);
            }
            Some(ComposerAction::Attach) if matches!(self.writing, Writing::Change(_)) => {
                self.desk.say("Only the text can be edited", None);
            }
            Some(ComposerAction::Attach) => {
                self.files = Some(super::attachments::Picker::open(&self.desk));
            }
            _ => {}
        }
        let mut wanted = vec![];
        let mut source = None;
        let mut react = None;
        for (&id, row) in self.rows.borrow().iter() {
            if let Some(action) = row.menu.borrow_mut().take_action() {
                wanted.push((id, action));
            }
            if let Some((of, card)) = &row.source {
                if card.borrow_mut().was_clicked() {
                    source = Some(*of);
                }
            }
            for (button, action) in [(&row.like, "sign"), (&row.reply, "reply")] {
                if button.borrow_mut().was_clicked() {
                    wanted.push((id, action.into()));
                }
            }
            if let Some((sign, _)) = row.signs.borrow_mut().take_toggle() {
                wanted.push((id, format!("sign {sign}")));
            }
            if let Some(event) = row.files.borrow_mut().take_event() {
                let files = self
                    .desk
                    .store
                    .borrow()
                    .chat(self.open)
                    .and_then(|chat| chat.said.iter().find(|said| said.id == id))
                    .map(|said| said.files.clone());
                if let Some(files) = files {
                    self.desk.attachment(event, &files);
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
            if action == "sign" {
                react = Some(id);
            }
            self.act(id, &action);
        }
        if let Some(message) = source {
            self.lead_to(message);
            root.request_tick();
        }
        if let Some(message) = react {
            self.picker = Some(Picker::open(root, Purpose::React(message), &self.recent));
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
            let first = self
                .desk
                .store
                .borrow()
                .chats_in_order()
                .first()
                .map(|c| c.id);
            if let Some(key) = first {
                self.show(key, None);
            }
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
        let mut faces = self.faces.borrow_mut();
        faces.set_items(
            chats
                .iter()
                .map(|chat| {
                    ListRowItem::new(chat.id, &chat.title).with_selected(chat.id == self.open)
                })
                .collect(),
        );
        for chat in &chats {
            list.set_unread(chat.id, chat.unread > 0);
            let other = chat.people.iter().find(|&&p| p != ME);
            let face = || match other.filter(|_| !chat.group) {
                Some(&other) => {
                    let who = data.person(other);
                    data.face(who.name).with_status(status(who.presence))
                }
                None => Avatar::new(&chat.title),
            };
            let mut others = chat.people.iter().copied().filter(|&p| p != ME);
            if let (true, Some(first), Some(second)) = (chat.group, others.next(), others.next()) {
                let member = |p| data.face(data.person(p).name);
                list.set_row_avatar_pair(chat.id, AvatarPair::new(member(first), member(second)));
            } else {
                list.set_row_avatar(chat.id, face());
            }
            faces.set_row_avatar(chat.id, face());
        }
        drop((list, faces));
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
        let names: Vec<_> = data.writing_in(self.open);
        let names: Vec<_> = names.iter().map(|&p| data.person(p).first()).collect();
        match names[..] {
            [] => put(&self.typing, Space::fixed(0., 0.)),
            [one] => put(&self.typing, writes(format!("{one} is writing…"))),
            [one, other] => put(
                &self.typing,
                writes(format!("{one} and {other} are writing…")),
            ),
            _ => put(&self.typing, writes("Several people are writing…".into())),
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
            Target::Chat(id, message)
                if self
                    .desk
                    .store
                    .borrow()
                    .chats
                    .iter()
                    .any(|chat| chat.id == id) =>
            {
                self.show(id, message);
                self.columns.borrow_mut().show(1);
            }
            Target::Command(command) => self.asked = Some(command),
            _ => {}
        }
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() > 0
    }
}
