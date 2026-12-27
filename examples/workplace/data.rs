//! What the app knows, and everything a person can do with it. No widget is needed to change it, so
//! the tests of the example ask here whether something really happened.
//!
//! People, texts and addresses are made up.
use super::participants::HELPER;
use rusty_gui::{
    civil::{CivilDateTime, civil_from_days, days_from_civil},
    prelude::ThemeMode,
    scene::ImageData,
};
use std::{borrow::Cow, cell::RefCell, collections::BTreeSet, rc::Rc, sync::Arc};

/// Everything is shared between the screens.
pub type Store = Rc<RefCell<Data>>;

/// A minute of local time, counted from 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct At(pub i64);
impl At {
    pub fn day(self) -> i64 {
        self.0.div_euclid(24 * 60)
    }
    pub fn minute(self) -> u16 {
        self.0.rem_euclid(24 * 60) as u16
    }
    pub fn civil(self) -> CivilDateTime {
        CivilDateTime::from_unix(self.0 * 60, 0)
    }
    /// The hour for today, the weekday for this week, a date for the rest.
    pub fn short(self) -> String {
        let formats = rusty_gui::locale::current();
        match today() - self.day() {
            0 => formats.clock(self.civil()),
            1 => "Yesterday".into(),
            2..=6 => weekday(self.day()).into(),
            _ => formats.month_day(self.civil()),
        }
    }
    pub fn clock(self) -> String {
        rusty_gui::locale::current().clock(self.civil())
    }
}
/// The day the example takes place on, so that a picture is the same tomorrow.
pub fn today() -> i64 {
    days_from_civil(2026, 6, 17)
}
pub fn now() -> At {
    at(0, 10, 24)
}
/// A time some days from today.
pub fn at(days: i64, hour: i64, minute: i64) -> At {
    At((today() + days) * 24 * 60 + hour * 60 + minute)
}
pub fn weekday(day: i64) -> &'static str {
    const NAMES: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    // The first day of 1970 was a Thursday.
    NAMES[(day + 3).rem_euclid(7) as usize]
}
/// "Today", "Yesterday", or the date in words.
pub fn day_name(day: i64) -> String {
    match today() - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let (year, month, date) = civil_from_days(day);
            let when = CivilDateTime {
                year,
                month,
                day: date,
                ..At(0).civil()
            };
            rusty_gui::locale::current().long_weekday_month_day(when)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Here,
    Away,
    Busy,
    Offline,
}
impl Presence {
    pub fn words(self) -> &'static str {
        match self {
            Self::Here => "Available",
            Self::Away => "Away",
            Self::Busy => "In a meeting",
            Self::Offline => "Offline",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Person {
    pub name: &'static str,
    pub role: &'static str,
    pub mail: &'static str,
    pub presence: Presence,
    pub photo: Option<Arc<ImageData>>,
}
impl Person {
    pub fn first(&self) -> &'static str {
        self.name.split(' ').next().unwrap_or(self.name)
    }
}
/// The person who uses the app.
pub const ME: usize = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    /// Written without a connection.
    Waiting,
    Failed,
}
#[derive(Clone, Debug)]
pub struct Said {
    pub id: u64,
    pub from: usize,
    pub at: At,
    pub text: String,
    pub edited: bool,
    pub reply_to: Option<u64>,
    /// A sign and who chose it.
    pub reactions: Vec<(String, Vec<usize>)>,
    pub files: Vec<Attached>,
    pub delivery: Delivery,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    pub name: String,
    pub bytes: u64,
}
impl Attached {
    pub fn new(name: &str, bytes: u64) -> Self {
        Self {
            name: name.into(),
            bytes,
        }
    }
}
/// "412 KB", as a person reads it.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.),
    }
}
#[derive(Clone, Debug)]
pub struct Chat {
    pub id: &'static str,
    pub title: String,
    pub topic: &'static str,
    pub people: Vec<usize>,
    pub group: bool,
    pub said: Vec<Said>,
    /// Number of messages at the end that were not read.
    pub unread: usize,
    pub muted: bool,
    pub pinned: bool,
}
impl Chat {
    pub fn last(&self) -> Option<&Said> {
        self.said.last()
    }
    pub fn first_unread(&self) -> Option<u64> {
        let from = self.said.len().checked_sub(self.unread)?;
        self.said.get(from).map(|s| s.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    Own,
}
#[derive(Clone, Debug)]
pub struct Folder {
    pub id: &'static str,
    pub name: String,
    pub parent: Option<&'static str>,
    pub kind: FolderKind,
}
#[derive(Clone, Debug)]
pub struct Mail {
    pub id: u64,
    /// Messages with the same number belong together.
    pub thread: u64,
    /// The message that this reply answers, even while saved in Drafts.
    pub answers: Option<u64>,
    pub folder: &'static str,
    /// A name and an address.
    pub from: (String, String),
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    /// Markdown for messages written here.
    pub body: String,
    /// The original of a message that came formatted.
    pub html: Option<&'static str>,
    pub quote: Option<&'static str>,
    pub at: At,
    pub unread: bool,
    pub flagged: bool,
    pub replied: bool,
    pub files: Vec<Attached>,
    /// The event an invitation is for.
    pub invites: Option<u64>,
}
impl Mail {
    /// The first words of the body without its marks.
    pub fn excerpt(&self) -> String {
        rusty_gui::markdown::parse(&self.body).plain_text(160)
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub id: u64,
    pub folder: &'static str,
    pub title: String,
    pub source: String,
    pub changed: At,
    pub by: usize,
    pub shared: Vec<usize>,
    /// Older texts, the newest last.
    pub versions: Vec<(At, usize, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stored {
    Folder,
    Words(Cow<'static, str>),
    Sheet(&'static [&'static [&'static str]]),
    Pdf,
    Picture(usize),
    Other,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: u64,
    pub parent: Option<u64>,
    pub name: String,
    pub what: Stored,
    pub bytes: u64,
    pub changed: At,
    pub by: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    None,
    Yes,
    Maybe,
    No,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Appointment {
    pub id: u64,
    pub title: String,
    pub from: At,
    /// The first minute after it.
    pub to: At,
    pub all_day: bool,
    /// Which of the calendars.
    pub calendar: usize,
    pub place: String,
    pub people: Vec<usize>,
    pub note: String,
    pub online: bool,
    pub repeats: rusty_gui::RepeatRule,
    pub answer: Answer,
    pub reminder: Option<u16>,
}
impl Appointment {
    /// The hours of an event within one day.
    pub fn hours(&self) -> String {
        rusty_gui::locale::current().time_range(self.from.minute(), self.to.minute())
    }
}
pub struct Calendar {
    pub name: &'static str,
    pub account: &'static str,
    pub shown: bool,
    pub writable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Waiting,
    Approved,
    Denied,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    Me {
        text: String,
        files: Vec<Attached>,
        /// The model used when this question was sent.
        model: String,
    },
    /// Words of the assistant, and whether they are still coming.
    Reply(String, bool),
    Thought(String, u32),
    Tool {
        name: &'static str,
        about: String,
        output: String,
        done: bool,
    },
    /// Something the assistant may only do after a yes.
    Ask {
        title: String,
        about: String,
        verdict: Verdict,
        /// What goes out after a yes, word for word.
        mail: Box<Draft>,
    },
}
/// The minds of the assistant: a key, a name and what each is good for.
pub const MODELS: [(&str, &str, &str); 5] = [
    ("swift", "Swift", "Short answers at once"),
    ("steady", "Steady", "For most questions"),
    ("deep", "Deep", "Thinks longer, for hard ones"),
    ("beam", "Beam", "Quick summaries and short replies"),
    (
        "beacon",
        "Beacon",
        "Compare documents and plan longer projects",
    ),
];
#[derive(Clone, Debug)]
pub struct Thread {
    pub id: u64,
    pub title: String,
    pub at: At,
    pub turns: Vec<Turn>,
    /// What is still to be said, a word at a time.
    pub coming: Vec<String>,
    pub draft: String,
    /// The model for the next question.
    pub model: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Connected,
    Connecting,
    SignedOut,
    Paused,
}
#[derive(Clone, Debug)]
pub struct Connection {
    pub name: &'static str,
    pub account: &'static str,
    pub gives: &'static [&'static str],
    pub state: Link,
    pub problem: Option<&'static str>,
}
#[derive(Clone, Debug)]
pub struct Extension {
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub kind: &'static str,
    pub about: &'static str,
    pub asks: &'static [&'static str],
    pub version: &'static str,
    pub newer: Option<&'static str>,
    pub state: super::extensions::State,
    pub installed: bool,
    pub on: bool,
}
#[derive(Clone, Debug)]
pub struct Settings {
    pub text: f32,
    pub desktop_alerts: bool,
    pub mail_alerts: bool,
    pub sounds: bool,
    pub volume: f32,
    pub quiet_while_open: bool,
    pub quiet_from: u16,
    pub quiet_to: u16,
    pub favorite_themes: BTreeSet<String>,
    pub previews: bool,
    pub chat_previews: bool,
    pub note_previews: bool,
    pub group_mail: bool,
    pub remote_pictures: bool,
    /// Addresses whose mails may load pictures from outside.
    pub pictures_from: Vec<String>,
    pub spelling: bool,
    pub assistant_on: bool,
    pub ask_before_sending: bool,
    pub keep_days: usize,
}

/// Folders with their places in the list, and mails with the folders they were in.
type Removed = (Vec<(usize, Folder)>, Vec<(u64, &'static str)>);

/// One thing that can be taken back.
struct Undo {
    token: u64,
    back: Box<dyn FnOnce(&mut Data)>,
}

/// Where a result of the search leads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Place(&'static str),
    /// A page that is reached from another place and leads back there, with what it shows.
    Page(&'static str, u64),
    Chat(&'static str, Option<u64>),
    Mail(u64),
    Note(u64),
    File(u64),
    Event(u64),
    Occurrence(u64, i64),
    Person(usize),
    Thread(u64),
    Command(&'static str),
}
#[derive(Clone, Debug)]
pub struct Found {
    pub group: &'static str,
    pub title: String,
    pub detail: String,
    pub meta: String,
    pub target: Target,
}

/// An answer on its way.
#[derive(Clone, Debug)]
pub struct Coming {
    pub chat: &'static str,
    pub from: usize,
    pub text: String,
    /// Until the person begins to write, and until the answer is there.
    pub begins_ms: f32,
    pub ready_ms: f32,
}

pub struct Data {
    pub private: bool,
    pub first_steps: Option<super::home::FirstSteps>,
    pub usage: super::usage::Meter,
    pub tool_access: super::tool_access::Permissions,
    pub navigation: super::navigation::Preferences,
    pub models: super::models::Preferences,
    pub console: super::console::Diagnostics,
    pub monitoring: super::monitoring::Readings,
    pub support: super::support::Requests,
    pub autopilot: super::autopilot::Work,
    pub providers: super::providers::Keys,
    pub advanced: super::advanced::Policies,
    pub spelling: super::spelling::Dictionary,
    pub updates: super::updates::Update,
    pub help: super::help::Guide,
    pub extension_storage: super::extension_storage::Storage,
    pub background: super::background::Layers,
    /// A theme to use from the next frame on: the preset, and light or dark.
    pub wanted_look: Option<(usize, ThemeMode)>,
    /// Whether the window is the one a person works in.
    pub in_front: bool,
    /// How long the first answer of the server still takes, in milliseconds.
    pub starting: f32,
    /// How often the server still refuses to save a note.
    pub failing_saves: u8,
    pub people: Vec<Person>,
    pub chats: Vec<Chat>,
    /// Groups that still hold file permissions after we leave. No messages.
    pub former_groups: Vec<Chat>,
    pub folders: Vec<Folder>,
    pub mails: Vec<Mail>,
    pub other_draft: Option<Mail>,
    /// A message on the server, until somebody looks for new mail.
    pub waiting_mail: Option<Mail>,
    pub older_mail: Vec<Mail>,
    pub picture_cache: super::letter::PictureCache,
    pub notes: Vec<Note>,
    pub files: Vec<Entry>,
    /// Attachments that are loaded already, so they also open without a connection.
    pub looked_at: Vec<String>,
    /// What was deleted from the files and the notes.
    pub trash: super::trash::Bin,
    pub calendars: Vec<Calendar>,
    pub events: Vec<Appointment>,
    pub series: super::calendar::Series,
    pub threads: Vec<Thread>,
    pub connections: Vec<Connection>,
    pub accounts: super::accounts::Directory,
    pub extensions: Vec<Extension>,
    pub shares: super::sharing::Shares,
    pub managers: super::members::Managers,
    pub invitations: super::shared::Invitations,
    pub versions: super::history::Versions,
    pub incoming_edit: Option<super::conflict::IncomingEdit>,
    pub quota: super::storage::Quota,
    pub shortcuts: super::settings::Shortcuts,
    pub settings: Settings,
    /// Programs that take part in chats.
    pub helpers: super::participants::Helpers,
    /// Answers that somebody is about to write.
    pub coming: Vec<Coming>,
    pub online: bool,
    /// Counts every change, so a screen knows when to show itself anew.
    pub revision: u64,
    pub(super) next: u64,
    undo: Vec<Undo>,
}

impl Data {
    pub(super) fn empty() -> Self {
        Self {
            private: false,
            first_steps: None,
            usage: Default::default(),
            tool_access: Default::default(),
            navigation: Default::default(),
            models: Default::default(),
            console: Default::default(),
            monitoring: Default::default(),
            support: Default::default(),
            autopilot: Default::default(),
            providers: Default::default(),
            advanced: Default::default(),
            spelling: Default::default(),
            updates: Default::default(),
            help: Default::default(),
            extension_storage: Default::default(),
            background: Default::default(),
            wanted_look: None,
            starting: 0.,
            in_front: true,
            failing_saves: 0,
            people: vec![],
            chats: vec![],
            former_groups: vec![],
            folders: vec![],
            mails: vec![],
            other_draft: None,
            waiting_mail: None,
            older_mail: Vec::new(),
            picture_cache: Default::default(),
            notes: vec![],
            files: vec![],
            looked_at: vec![],
            trash: Default::default(),
            calendars: vec![],
            events: vec![],
            series: Default::default(),
            threads: vec![],
            connections: vec![],
            accounts: Default::default(),
            extensions: vec![],
            helpers: Default::default(),
            coming: vec![],
            shares: Default::default(),
            managers: Default::default(),
            invitations: Default::default(),
            versions: Default::default(),
            incoming_edit: Default::default(),
            quota: Default::default(),
            shortcuts: Default::default(),
            settings: Settings {
                text: 1.,
                desktop_alerts: true,
                mail_alerts: true,
                sounds: true,
                volume: 60.,
                quiet_while_open: true,
                quiet_from: 20 * 60,
                quiet_to: 7 * 60,
                favorite_themes: ["lagoon/dark".to_owned()].into(),
                previews: true,
                chat_previews: true,
                note_previews: true,
                group_mail: true,
                remote_pictures: false,
                pictures_from: vec![],
                spelling: true,
                assistant_on: true,
                ask_before_sending: true,
                keep_days: 1,
            },
            online: true,
            revision: 1,
            next: 100_000,
            undo: vec![],
        }
    }
    pub fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    pub fn changed(&mut self) {
        self.revision += 1;
    }
    /// Remembers how to take a change back, and returns the name of it for a message with "Undo".
    pub fn undoable(&mut self, back: impl FnOnce(&mut Self) + 'static) -> u64 {
        self.changed();
        let token = self.id();
        self.undo.push(Undo {
            token,
            back: Box::new(back),
        });
        token
    }
    /// Takes one change back. Returns `false` when it was taken back before.
    pub fn undo(&mut self, token: u64) -> bool {
        let Some(i) = self.undo.iter().position(|u| u.token == token) else {
            return false;
        };
        let undo = self.undo.remove(i);
        (undo.back)(self);
        self.changed();
        true
    }
    /// The change that was made last, for the usual keys.
    pub fn undo_last(&mut self) -> bool {
        let Some(token) = self.undo.last().map(|u| u.token) else {
            return false;
        };
        self.undo(token)
    }
    pub fn me(&self) -> &Person {
        &self.people[ME]
    }
    pub fn person(&self, i: usize) -> &Person {
        let helper = i.checked_sub(super::participants::HELPER);
        if let Some(helper) = helper.and_then(|i| self.helpers.0.get(i)) {
            return &helper.who;
        }
        self.people.get(i).unwrap_or(&self.people[ME])
    }

    // Chats

    pub fn chat(&self, id: &str) -> Option<&Chat> {
        self.chats
            .iter()
            .chain(&self.former_groups)
            .find(|c| c.id == id)
    }
    pub fn chat_mut(&mut self, id: &str) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|c| c.id == id)
    }
    pub fn unread_chats(&self) -> usize {
        self.chats
            .iter()
            .filter(|c| !c.muted)
            .map(|c| c.unread)
            .sum()
    }
    /// Pinned ones first, then by the last message.
    pub fn chats_in_order(&self) -> Vec<&Chat> {
        let mut all: Vec<_> = self.chats.iter().collect();
        all.sort_by_key(|c| {
            (
                !c.pinned,
                std::cmp::Reverse(c.last().map_or(now(), |s| s.at)),
            )
        });
        all
    }
    pub fn send(
        &mut self,
        chat: &str,
        text: &str,
        reply_to: Option<u64>,
        files: Vec<Attached>,
    ) -> Option<u64> {
        if text.trim().is_empty() && files.is_empty() {
            return None;
        }
        let id = self.id();
        let delivery = if self.online {
            Delivery::Sent
        } else {
            Delivery::Waiting
        };
        let chat = self.chat_mut(chat)?;
        let last = chat.last().map_or(At(0), |s| s.at);
        chat.said.push(Said {
            id,
            from: ME,
            at: now().max(last),
            text: text.trim().into(),
            edited: false,
            reply_to,
            reactions: vec![],
            files,
            delivery,
        });
        chat.unread = 0;
        let chat = chat.id;
        if delivery == Delivery::Sent {
            self.expect_answer(chat, text);
        }
        self.changed();
        Some(id)
    }
    /// A question gets an answer: from who is named in it, or else from the first who is there.
    fn expect_answer(&mut self, id: &'static str, text: &str) {
        const WORDS: [&str; 3] = [
            "Yes, that works for me.",
            "Let me look. I tell you before lunch.",
            "Good question, I will ask in the workshop.",
        ];
        if !text.trim_end().ends_with('?') {
            return;
        }
        let Some(chat) = self.chat(id) else { return };
        let all = self.askable(chat);
        let named = |&p: &usize| {
            let who = self.person(p);
            let at = |name: &str| text.contains(&format!("@{name}"));
            at(who.name) || at(who.first())
        };
        let is_here = |&p: &usize| p < HELPER && self.person(p).presence == Presence::Here;
        let from = all.iter().copied().find(named);
        let Some(from) = from.or_else(|| all.iter().copied().find(is_here)) else {
            return;
        };
        let helper = from.checked_sub(HELPER).map(|i| self.helpers.0[i].answer);
        let answer = helper.unwrap_or(WORDS[chat.said.len() % WORDS.len()]);
        self.coming.push(Coming {
            chat: id,
            from,
            text: answer.into(),
            begins_ms: 900.,
            ready_ms: 3_400.,
        });
    }
    /// Who writes in a chat right now.
    pub fn writing_in(&self, id: &str) -> Vec<usize> {
        let coming = self
            .coming
            .iter()
            .filter(|c| c.chat == id && c.begins_ms <= 0.);
        coming.map(|c| c.from).collect()
    }
    /// Lets time go by for the answers on their way.
    pub fn wait_for_answers(&mut self, ms: f32) {
        let mut ready = vec![];
        let mut changed = false;
        self.coming.retain_mut(|c| {
            let before = c.begins_ms;
            c.begins_ms -= ms;
            c.ready_ms -= ms;
            changed |= before > 0. && c.begins_ms <= 0.;
            if c.ready_ms <= 0. {
                ready.push(c.clone());
            }
            c.ready_ms > 0.
        });
        for answer in ready {
            let id = self.id();
            let Some(chat) = self.chat_mut(answer.chat) else {
                continue;
            };
            let at = chat.last().map_or(now(), |s| s.at.max(now()));
            chat.unread += 1;
            chat.said.push(Said {
                id,
                from: answer.from,
                at,
                text: answer.text,
                edited: false,
                reply_to: None,
                reactions: vec![],
                files: vec![],
                delivery: Delivery::Sent,
            });
            changed = true;
        }
        if changed {
            self.changed();
        }
    }
    /// The chat with these people. One that is there already is opened again.
    pub fn start_chat(&mut self, people: &[usize], title: &str) -> Option<&'static str> {
        let title = title.trim();
        let mut all = vec![ME];
        all.extend(people.iter().copied().filter(|&p| p != ME));
        all.sort_unstable();
        all.dedup();
        let group = all.len() > 2;
        let known = self.chats.iter().find(|c| {
            let mut theirs = c.people.clone();
            theirs.sort_unstable();
            theirs == all && (!group || title.is_empty() || c.title == title)
        });
        if let Some(chat) = known {
            return Some(chat.id);
        }
        let others = || all.iter().filter(|&&p| p != ME).map(|&p| self.person(p));
        let first = others().next()?;
        let (title, topic) = match (group, title.is_empty()) {
            (false, _) => (first.name.to_owned(), first.role),
            (true, false) => (title.to_owned(), ""),
            (true, true) => {
                let names: Vec<_> = others().map(Person::first).collect();
                (names.join(", "), "")
            }
        };
        // The key also identifies a group in file permissions after we leave it.
        let id: &'static str = format!("chat-{}", self.id()).leak();
        self.chats.push(Chat {
            id,
            title,
            topic,
            people: all,
            group,
            said: vec![],
            unread: 0,
            muted: false,
            pinned: false,
        });
        self.changed();
        Some(id)
    }
    pub fn edit(&mut self, chat: &str, message: u64, text: &str) -> bool {
        let found = self
            .chat_mut(chat)
            .and_then(|c| c.said.iter_mut().find(|s| s.id == message && s.from == ME));
        let Some(said) = found.filter(|_| !text.trim().is_empty()) else {
            return false;
        };
        said.edited |= said.text != text.trim();
        said.text = text.trim().into();
        self.changed();
        true
    }
    pub fn unsend(&mut self, chat: &'static str, message: u64) -> Option<u64> {
        let from = self.chat_mut(chat)?;
        let i = from
            .said
            .iter()
            .position(|s| s.id == message && s.from == ME)?;
        let gone = from.said.remove(i);
        Some(self.undoable(move |data| {
            if let Some(chat) = data.chat_mut(chat) {
                chat.said.insert(i.min(chat.said.len()), gone);
            }
        }))
    }
    /// Adds my reaction, or takes it away.
    pub fn react(&mut self, chat: &str, message: u64, sign: &str) {
        let found = self
            .chat_mut(chat)
            .and_then(|c| c.said.iter_mut().find(|s| s.id == message));
        let Some(said) = found else { return };
        match said.reactions.iter_mut().find(|r| r.0 == sign) {
            Some((_, who)) => match who.iter().position(|&p| p == ME) {
                Some(i) => {
                    who.remove(i);
                }
                None => who.push(ME),
            },
            None => said.reactions.push((sign.into(), vec![ME])),
        }
        said.reactions.retain(|r| !r.1.is_empty());
        self.changed();
    }
    pub fn read_chat(&mut self, chat: &str) {
        if let Some(chat) = self.chat_mut(chat).filter(|c| c.unread > 0) {
            chat.unread = 0;
            self.changed();
        }
    }
    /// With the connection back, what waited is sent.
    /// Whether nothing has come from the server yet.
    pub fn is_starting(&self) -> bool {
        self.starting > 0.
    }
    pub fn set_online(&mut self, online: bool) {
        self.online = online;
        if online {
            for said in self.chats.iter_mut().flat_map(|c| &mut c.said) {
                if said.delivery == Delivery::Waiting {
                    said.delivery = Delivery::Sent;
                }
            }
        }
        self.changed();
    }
    pub fn waiting(&self) -> usize {
        let said = self.chats.iter().flat_map(|c| &c.said);
        said.filter(|s| s.delivery == Delivery::Waiting).count()
    }

    // Mail

    pub fn mail(&self, id: u64) -> Option<&Mail> {
        self.mails.iter().find(|m| m.id == id)
    }
    pub fn mail_mut(&mut self, id: u64) -> Option<&mut Mail> {
        self.mails.iter_mut().find(|m| m.id == id)
    }
    pub fn unread_in(&self, folder: &str) -> usize {
        let inside = self.mails.iter().filter(|m| m.folder == folder);
        inside.filter(|m| m.unread).count()
    }
    /// The threads of a folder, newest first, each with its messages, newest first.
    pub fn threads_in(&self, folder: &str, query: &str) -> Vec<Vec<u64>> {
        let words: Vec<_> = query
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        let mut inside: Vec<_> = self
            .mails
            .iter()
            .filter(|m| m.folder == folder && matches(&words, &mail_words(m)))
            .collect();
        inside.sort_by_key(|m| std::cmp::Reverse((m.at, m.id)));
        let mut threads: Vec<Vec<u64>> = vec![];
        for mail in inside {
            let same = threads.iter_mut().find(|t| {
                folder != "drafts"
                    && self.settings.group_mail
                    && t.first()
                        .and_then(|&id| self.mail(id))
                        .is_some_and(|m| m.thread == mail.thread)
            });
            match same {
                Some(thread) => thread.push(mail.id),
                None => threads.push(vec![mail.id]),
            }
        }
        threads
    }
    /// All messages of the conversation a mail belongs to, oldest first, wherever they lie.
    pub fn conversation(&self, id: u64) -> Vec<&Mail> {
        let Some(mail) = self.mail(id) else {
            return vec![];
        };
        let keep = |m: &&Mail| {
            m.id == id
                || self.settings.group_mail
                    && m.thread == mail.thread
                    && !matches!(m.folder, "trash" | "drafts")
        };
        let mut all: Vec<_> = self.mails.iter().filter(keep).collect();
        all.sort_by_key(|m| (m.at, m.id));
        all
    }
    pub fn move_mail(&mut self, ids: &[u64], folder: &'static str) -> Option<u64> {
        let mut before = vec![];
        for mail in self.mails.iter_mut().filter(|m| ids.contains(&m.id)) {
            if mail.folder != folder {
                before.push((mail.id, mail.folder));
                mail.folder = folder;
            }
        }
        (!before.is_empty()).then(|| {
            self.undoable(move |data| {
                for (id, folder) in before {
                    if let Some(mail) = data.mail_mut(id) {
                        mail.folder = folder;
                    }
                }
            })
        })
    }
    pub fn mark_mail(&mut self, ids: &[u64], unread: bool) {
        let mut any = false;
        for mail in self.mails.iter_mut().filter(|m| ids.contains(&m.id)) {
            any |= mail.unread != unread;
            mail.unread = unread;
        }
        if any {
            self.changed();
        }
    }
    pub fn flag_mail(&mut self, ids: &[u64], flagged: bool) {
        for mail in self.mails.iter_mut().filter(|m| ids.contains(&m.id)) {
            mail.flagged = flagged;
        }
        self.changed();
    }
    /// Saves what is being written, or changes the draft that is there.
    pub fn save_draft(&mut self, draft: &Draft) -> u64 {
        let id = draft.id.unwrap_or_else(|| self.id());
        let mail = self.written(id, "drafts", draft);
        self.mails.retain(|m| m.id != id);
        self.mails.push(mail);
        self.changed();
        id
    }
    pub fn send_mail(&mut self, draft: &Draft) -> Option<u64> {
        self.record_sent(draft)
    }
    /// Filing a confirmed delivery is separate from asking the mail service to send.
    pub fn record_sent(&mut self, draft: &Draft) -> Option<u64> {
        if draft.to.is_empty() {
            return None;
        }
        let id = draft.id.unwrap_or_else(|| self.id());
        let mail = self.written(id, "sent", draft);
        let newly_answered = draft.answers.filter(|&a| {
            self.mail_mut(a)
                .is_some_and(|original| !std::mem::replace(&mut original.replied, true))
        });
        self.mails.retain(|m| m.id != id);
        self.mails.push(mail);
        Some(self.undoable(move |data| {
            // Keep the version the writer actually sent, including their last edits.
            if let Some(mail) = data.mail_mut(id) {
                mail.folder = "drafts";
            }
            if let Some(original) = newly_answered {
                let still_answered = data
                    .mails
                    .iter()
                    .any(|m| m.answers == Some(original) && m.folder == "sent");
                if let Some(mail) = data.mail_mut(original) {
                    mail.replied = still_answered;
                }
            }
        }))
    }
    fn written(&self, id: u64, folder: &'static str, draft: &Draft) -> Mail {
        let from = if draft.press {
            ("Press office".into(), PRESS.into())
        } else {
            (self.me().name.into(), self.me().mail.into())
        };
        let answers = draft.answers.and_then(|a| self.mail(a));
        Mail {
            id,
            thread: answers.map_or(id, |m| m.thread),
            answers: draft.answers,
            folder,
            from,
            to: draft.to.clone(),
            cc: draft.cc.clone(),
            subject: draft.subject.clone(),
            body: draft.body.clone(),
            html: None,
            quote: None,
            at: now(),
            unread: false,
            flagged: false,
            replied: false,
            files: draft.files.clone(),
            invites: None,
        }
    }
    fn folder_name(&self, name: &str, but: &str) -> Result<String, &'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a name.");
        }
        let taken = |f: &Folder| f.id != but && f.name.to_lowercase() == name.to_lowercase();
        if self.folders.iter().any(taken) {
            return Err("A folder with this name exists.");
        }
        Ok(name.to_owned())
    }
    /// Makes a folder for mails, inside another one or beside the inbox.
    pub fn new_mail_folder(
        &mut self,
        name: &str,
        parent: Option<&'static str>,
    ) -> Result<(&'static str, u64), &'static str> {
        let name = self.folder_name(name, "")?;
        // Someone makes a handful of folders, so their keys may stay as long as the app.
        let id: &'static str = format!("folder-{}", self.id()).leak();
        // The list has those inside a folder right after it.
        let of = |f: &Folder| parent.is_some() && (Some(f.id) == parent || f.parent == parent);
        let at = self.folders.iter().rposition(of);
        let folder = Folder {
            id,
            name,
            parent,
            kind: FolderKind::Own,
        };
        (self.folders).insert(at.map_or(self.folders.len(), |i| i + 1), folder);
        let token = self.undoable(move |data| {
            data.remove_folder(id);
        });
        Ok((id, token))
    }
    pub fn rename_mail_folder(&mut self, id: &str, name: &str) -> Result<u64, &'static str> {
        let name = self.folder_name(name, id)?;
        let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) else {
            return Err("This folder is gone.");
        };
        let (id, before) = (folder.id, std::mem::replace(&mut folder.name, name));
        Ok(self.undoable(move |data| {
            if let Some(folder) = data.folders.iter_mut().find(|f| f.id == id) {
                folder.name = before;
            }
        }))
    }
    /// Takes a folder and those inside it away. What lies there goes to the trash.
    fn remove_folder(&mut self, id: &str) -> Removed {
        let gone = |f: &Folder| f.kind == FolderKind::Own && (f.id == id || f.parent == Some(id));
        let ids: Vec<_> = self
            .folders
            .iter()
            .filter(|f| gone(f))
            .map(|f| f.id)
            .collect();
        let places = self.folders.iter().cloned().enumerate();
        let folders = places.filter(|(_, f)| ids.contains(&f.id)).collect();
        self.folders.retain(|f| !ids.contains(&f.id));
        let mut moved = vec![];
        for mail in self.mails.iter_mut().filter(|m| ids.contains(&m.folder)) {
            moved.push((mail.id, mail.folder));
            mail.folder = "trash";
        }
        (folders, moved)
    }
    pub fn delete_mail_folder(&mut self, id: &str) -> Option<u64> {
        let (folders, moved) = self.remove_folder(id);
        (!folders.is_empty()).then(|| {
            self.undoable(move |data| {
                for (at, folder) in folders {
                    data.folders.insert(at.min(data.folders.len()), folder);
                }
                for (id, folder) in moved {
                    if let Some(mail) = data.mail_mut(id) {
                        mail.folder = folder;
                    }
                }
            })
        })
    }
    /// What the mail server has that is not here yet: one message, and nothing after it.
    pub fn fetch_mail(&mut self) -> Option<u64> {
        let mail = self.waiting_mail.take()?;
        let id = mail.id;
        self.mails.push(mail);
        self.changed();
        Some(id)
    }
    pub fn empty_trash(&mut self) -> Option<u64> {
        let (gone, kept) = std::mem::take(&mut self.mails)
            .into_iter()
            .partition::<Vec<_>, _>(|m| m.folder == "trash");
        self.mails = kept;
        (!gone.is_empty()).then(|| self.undoable(move |data| data.mails.extend(gone)))
    }

    // Notes

    pub fn note(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn new_note(&mut self, folder: &'static str) -> u64 {
        let id = self.id();
        self.notes.push(Note {
            id,
            folder,
            title: "Untitled".into(),
            source: String::new(),
            changed: now(),
            by: ME,
            shared: vec![],
            versions: vec![],
        });
        self.changed();
        id
    }
    /// Puts a new text in place, and keeps the old one as a version once per visit.
    pub fn write_note(&mut self, id: u64, source: &str) {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else {
            return;
        };
        if note.source == source {
            return;
        }
        if note.versions.last().is_none_or(|v| v.0 != note.changed) {
            let old = (note.changed, note.by, note.source.clone());
            note.versions.push(old);
        }
        note.source = source.into();
        note.changed = now();
        note.by = ME;
        let first = source.lines().find(|l| !l.trim().is_empty());
        let title = source.lines().find_map(|l| l.strip_prefix("# "));
        let title = title.or(first).unwrap_or_default();
        let title = rusty_gui::markdown::parse(title).plain_text(60);
        note.title = if title.trim().is_empty() {
            "Untitled".into()
        } else {
            title.trim().into()
        };
        self.changed();
    }
    pub fn delete_note(&mut self, id: u64) -> Option<u64> {
        let i = self.notes.iter().position(|n| n.id == id)?;
        let gone = self.notes.remove(i);
        Some(self.throw_note(gone))
    }

    // Files

    pub fn file(&self, id: u64) -> Option<&Entry> {
        self.files.iter().find(|f| f.id == id)
    }
    /// Folders first, then by name.
    pub fn files_in(&self, folder: Option<u64>) -> Vec<&Entry> {
        let mut all: Vec<_> = self.files.iter().filter(|f| f.parent == folder).collect();
        all.sort_by_key(|f| (f.what != Stored::Folder, f.name.to_lowercase()));
        all
    }
    /// The folders above an entry, the outermost first.
    pub fn path(&self, id: Option<u64>) -> Vec<&Entry> {
        let mut path = vec![];
        let mut next = id;
        while let Some(entry) = next.and_then(|id| self.file(id)) {
            path.push(entry);
            next = entry.parent;
        }
        path.reverse();
        path
    }
    /// Whether an entry may go into a folder: not into itself, below itself, or where it is.
    pub fn fits_in(&self, id: u64, folder: Option<u64>) -> bool {
        let inside = self.path(folder).iter().any(|f| f.id == id);
        let here = self.file(id).is_none_or(|f| f.parent == folder);
        let into = folder
            .and_then(|f| self.file(f))
            .is_none_or(|f| f.what == Stored::Folder);
        !inside && !here && into
    }
    pub fn move_file(&mut self, id: u64, folder: Option<u64>) -> Option<u64> {
        if !self.fits_in(id, folder) {
            return None;
        }
        let entry = self.files.iter_mut().find(|f| f.id == id)?;
        let before = std::mem::replace(&mut entry.parent, folder);
        Some(self.undoable(move |data| {
            if let Some(entry) = data.files.iter_mut().find(|f| f.id == id) {
                entry.parent = before;
            }
        }))
    }
    pub fn rename_file(&mut self, id: u64, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give it a name.".into());
        }
        let parent = self.file(id).map(|f| f.parent);
        let taken = |f: &Entry| Some(f.parent) == parent && f.id != id && f.name == name;
        if self.files.iter().any(taken) {
            return Err(format!("There is already something called {name} here."));
        }
        if let Some(entry) = self.files.iter_mut().find(|f| f.id == id) {
            entry.name = name.into();
        }
        self.changed();
        Ok(())
    }
    pub fn new_folder(&mut self, parent: Option<u64>) -> u64 {
        let id = self.id();
        let taken = |name: &String| {
            let here = self.files.iter().filter(|f| f.parent == parent);
            here.map(|f| &f.name).any(|n| n == name)
        };
        let names = (1..).map(|n| match n {
            1 => "New folder".to_owned(),
            n => format!("New folder {n}"),
        });
        let name = names
            .into_iter()
            .find(|n| !taken(n))
            .unwrap_or_else(|| "New folder".into());
        self.files.push(Entry {
            id,
            parent,
            name,
            what: Stored::Folder,
            bytes: 0,
            changed: now(),
            by: ME,
        });
        self.changed();
        id
    }
    pub fn delete_file(&mut self, id: u64) -> Option<u64> {
        let below: Vec<_> = self
            .files
            .iter()
            .filter(|f| f.id == id || self.path(Some(f.id)).iter().any(|p| p.id == id))
            .map(|f| f.id)
            .collect();
        let (mut gone, kept) = std::mem::take(&mut self.files)
            .into_iter()
            .partition::<Vec<_>, _>(|f| below.contains(&f.id));
        self.files = kept;
        gone.sort_by_key(|f| f.id != id);
        (!gone.is_empty()).then(|| self.throw_files(gone))
    }

    // Calendar

    pub fn event(&self, id: u64) -> Option<&Appointment> {
        self.events.iter().find(|e| e.id == id)
    }
    /// What happens on the days from `first` to `last`, repeated events on each of their days.
    pub fn events_between(&self, first: i64, last: i64) -> Vec<Appointment> {
        let mut all = vec![];
        let shown = |e: &&Appointment| self.calendars.get(e.calendar).is_none_or(|c| c.shown);
        for event in self.events.iter().filter(shown) {
            // One that began on a day before may go on past midnight.
            let days = At(event.to.0 - 1).day() - event.from.day();
            for day in event.dates().take_while(|&day| day <= last) {
                if day < first - days.max(0) || !self.series.includes(event.id, day) {
                    continue;
                }
                let shift = (day - event.from.day()) * 24 * 60;
                let mut here = event.clone();
                here.from = At(event.from.0 + shift);
                here.to = At(event.to.0 + shift);
                all.push(here);
            }
        }
        all.sort_by_key(|e| (e.from, std::cmp::Reverse(e.to), e.id));
        all
    }
    /// Puts an event in, or changes the one with the same number.
    pub fn save_event(&mut self, mut event: Appointment) -> u64 {
        if event.id == 0 {
            event.id = self.id();
        }
        let id = event.id;
        let before = self.events.iter().position(|e| e.id == id);
        let old = before.map(|i| self.events.remove(i));
        self.events.push(event);
        self.undoable(move |data| {
            data.events.retain(|e| e.id != id);
            data.events.extend(old);
        })
    }
    pub fn move_event(&mut self, id: u64, from: At, to: At) -> Option<u64> {
        let mut event = self.event(id)?.clone();
        if !self.calendars.get(event.calendar)?.writable || to <= from {
            return None;
        }
        (event.from, event.to) = (from, to);
        Some(self.save_event(event))
    }
    pub fn delete_event(&mut self, id: u64) -> Option<u64> {
        let i = self.events.iter().position(|e| e.id == id)?;
        let gone = self.events.remove(i);
        Some(self.undoable(move |data| data.events.push(gone)))
    }
    pub fn answer(&mut self, id: u64, answer: Answer) {
        if let Some(event) = self.events.iter_mut().find(|e| e.id == id) {
            event.answer = answer;
            self.changed();
        }
    }

    // Assistant

    pub fn thread_mut(&mut self, id: u64) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.id == id)
    }
    pub fn new_thread(&mut self) -> u64 {
        // One that was never used is good enough.
        if let Some(thread) = self.threads.iter().find(|t| {
            t.turns.is_empty() && t.draft.is_empty() && t.model == self.models.default_model()
        }) {
            return thread.id;
        }
        let id = self.id();
        let thread = Thread {
            id,
            title: "New chat".into(),
            at: now(),
            turns: vec![],
            coming: vec![],
            draft: String::new(),
            model: self.models.default_model().to_owned(),
        };
        self.threads.insert(0, thread);
        self.changed();
        id
    }
    /// A question for the assistant. What it answers comes word by word with [`Self::hear`].
    /// "mail", "day" and "code" in it lead to different answers.
    pub fn ask(&mut self, id: u64, text: &str) -> bool {
        self.ask_with(id, text, vec![])
    }
    /// A question with files, for the model that the thread is set to.
    pub fn ask_with(&mut self, id: u64, text: &str, files: Vec<Attached>) -> bool {
        let text = text.trim();
        let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        if text.is_empty() || !thread.coming.is_empty() {
            return false;
        }
        if thread.turns.is_empty() {
            thread.title = text.chars().take(48).collect();
        }
        thread.turns.push(Turn::Me {
            text: text.into(),
            files,
            model: thread.model.clone(),
        });
        thread.draft.clear();
        thread.at = now();
        let lower = text.to_lowercase();
        let reply = if lower.contains("mail") || lower.contains("send") {
            let words = "Could you confirm the delivery of the lamps for Thursday at 9:00? The \
                         hall is free until noon.";
            thread.turns.push(Turn::Ask {
                title: "Send this mail?".into(),
                about: format!("To Radia Perlman: “{words}”"),
                verdict: Verdict::Waiting,
                mail: Box::new(Draft {
                    to: vec!["radia@example.com".into()],
                    subject: "Delivery of the lamps".into(),
                    body: words.into(),
                    ..Draft::default()
                }),
            });
            "I wrote the mail and wait for your answer before I send it."
        } else if lower.contains("code") {
            LONG_ANSWER
        } else if lower.contains("day") || lower.contains("calendar") || lower.contains("meet") {
            thread.turns.push(Turn::Tool {
                name: "Read the calendar",
                about: "Today, 9:00 to 18:00".into(),
                output: "4 events, 2 free hours after lunch".into(),
                done: true,
            });
            "You have **four events today**. The lighting review at 11:00 is the one to prepare: \
             the plan changed yesterday. Between 13:00 and 15:00 nothing is planned, a good time \
             for the wall texts."
        } else {
            "I looked through the notes of the exhibition. Three things are still open:\n\n\
             1. The lamps for the last room\n2. The final wall texts\n3. A name for the evening \
             opening\n\nShall I put them on the checklist?"
        };
        thread.turns.push(Turn::Reply(String::new(), true));
        thread.coming = reply.split_inclusive(' ').rev().map(String::from).collect();
        self.changed();
        true
    }
    /// The next words of every answer that is on its way. Returns whether more will come.
    pub fn hear(&mut self, words: usize) -> bool {
        let mut any = false;
        for thread in &mut self.threads {
            if thread.coming.is_empty() {
                continue;
            }
            any = true;
            let left = thread.coming.len().saturating_sub(words);
            let next: String = thread.coming.drain(left..).rev().collect();
            let done = thread.coming.is_empty();
            if let Some(Turn::Reply(text, coming)) = thread.turns.last_mut() {
                text.push_str(&next);
                *coming = !done;
            }
        }
        if any {
            self.changed();
        }
        self.threads.iter().any(|t| !t.coming.is_empty())
    }
    pub fn stop(&mut self, id: u64) {
        if let Some(thread) = self.thread_mut(id) {
            thread.coming.clear();
            if let Some(Turn::Reply(_, coming)) = thread.turns.last_mut() {
                *coming = false;
            }
            self.changed();
        }
    }
    /// Answers the question at `turn`. A yes to the mail really sends it.
    pub fn decide(&mut self, id: u64, turn: usize, yes: bool) -> bool {
        let Some(Turn::Ask { verdict, mail, .. }) =
            self.thread_mut(id).and_then(|t| t.turns.get_mut(turn))
        else {
            return false;
        };
        if *verdict != Verdict::Waiting {
            return false;
        }
        let draft = mail.as_ref().clone();
        *verdict = if yes {
            Verdict::Approved
        } else {
            Verdict::Denied
        };
        self.record_mail_decision(yes);
        if yes {
            self.send_mail(&draft);
        }
        self.changed();
        true
    }
    /// Questions of the assistant that wait for an answer.
    pub fn questions(&self) -> usize {
        let turns = self.threads.iter().flat_map(|t| &t.turns);
        turns
            .filter(|t| {
                matches!(
                    t,
                    Turn::Ask {
                        verdict: Verdict::Waiting,
                        ..
                    }
                )
            })
            .count()
    }

    // Search

    /// Everything with all of the words, the best kinds first and a few of each.
    pub fn search(&self, query: &str) -> Vec<Found> {
        let words: Vec<_> = query
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        let mut found = vec![];
        let mut add = |group: &'static str, hits: Vec<Found>, most: usize| {
            found.extend(
                hits.into_iter()
                    .take(most)
                    .map(|hit| Found { group, ..hit }),
            );
        };
        let hit = |title: &str, detail: &str, meta: String, target: Target| Found {
            group: "",
            title: title.into(),
            detail: detail.into(),
            meta,
            target,
        };
        let places = PLACES
            .iter()
            .filter(|p| matches(&words, &p.1.to_lowercase()))
            .map(|p| hit(p.1, "", String::new(), Target::Place(p.0)));
        let commands = COMMANDS
            .iter()
            .filter(|c| matches(&words, &c.1.to_lowercase()))
            .map(|c| {
                hit(
                    c.1,
                    "",
                    self.shortcuts.caption(&Target::Command(c.0)),
                    Target::Command(c.0),
                )
            });
        add("Go to", places.collect(), PLACES.len());
        add("Commands", commands.collect(), COMMANDS.len());
        if words.is_empty() {
            let recent = self.chats_in_order().into_iter().take(4).map(|c| {
                let when = c.last().map_or_else(String::new, |s| s.at.short());
                hit(&c.title, c.topic, when, Target::Chat(c.id, None))
            });
            add("Recent chats", recent.collect(), 4);
            return found;
        }
        let people = self.people.iter().enumerate().skip(1);
        let people = people
            .filter(|(_, p)| matches(&words, &format!("{} {}", p.name, p.role).to_lowercase()))
            .map(|(i, p)| hit(p.name, p.role, String::new(), Target::Person(i)));
        add("People", people.collect(), 4);
        let chats = self.chats_in_order().into_iter();
        let chats = chats
            .filter(|c| matches(&words, &format!("{} {}", c.title, c.topic).to_lowercase()))
            .map(|c| hit(&c.title, c.topic, String::new(), Target::Chat(c.id, None)));
        add("Chats", chats.collect(), 4);
        let mut said: Vec<_> = self
            .chats
            .iter()
            .flat_map(|c| c.said.iter().map(move |s| (c, s)))
            .filter(|(_, s)| matches(&words, &s.text.to_lowercase()))
            .collect();
        said.sort_by_key(|(_, s)| std::cmp::Reverse(s.at));
        let said = said.into_iter().map(|(c, s)| {
            let who = self.person(s.from).first();
            let title = format!("{who} in {}", c.title);
            hit(
                &title,
                &s.text,
                s.at.short(),
                Target::Chat(c.id, Some(s.id)),
            )
        });
        add("Messages", said.collect(), 5);
        let mut mails: Vec<_> = self
            .mails
            .iter()
            .filter(|m| matches(&words, &mail_words(m)))
            .collect();
        mails.sort_by_key(|m| std::cmp::Reverse(m.at));
        let mails = mails.into_iter().map(|m| {
            // The line that has the words, or else the first ones.
            let line = best_line(&words, &m.body);
            let detail = format!("{}: {line}", m.from.0);
            hit(&m.subject, &detail, m.at.short(), Target::Mail(m.id))
        });
        add("Mail", mails.collect(), 5);
        let notes = self
            .notes
            .iter()
            .filter(|n| matches(&words, &format!("{} {}", n.title, n.source).to_lowercase()));
        let notes = notes.map(|n| {
            hit(
                &n.title,
                best_line(&words, &n.source),
                n.changed.short(),
                Target::Note(n.id),
            )
        });
        add("Notes", notes.collect(), 4);
        let files = self
            .files
            .iter()
            .filter(|f| matches(&words, &f.name.to_lowercase()));
        let files = files.map(|f| {
            let path = self.path(f.parent);
            let path: Vec<_> = path.iter().map(|p| p.name.as_str()).collect();
            hit(
                &f.name,
                &path.join(" / "),
                f.changed.short(),
                Target::File(f.id),
            )
        });
        add("Files", files.collect(), 4);
        let events = self
            .events
            .iter()
            .filter(|e| matches(&words, &format!("{} {}", e.title, e.place).to_lowercase()));
        let events = events.map(|e| {
            let when = format!("{}, {}", day_name(e.from.day()), e.from.clock());
            hit(&e.title, &e.place, when, Target::Event(e.id))
        });
        add("Calendar", events.collect(), 4);
        let threads = self.threads.iter().filter_map(|t| {
            let said = t.turns.iter().filter_map(|turn| match turn {
                Turn::Me { text, .. } | Turn::Reply(text, _) => Some(text.as_str()),
                _ => None,
            });
            let said: Vec<_> = said.collect();
            let all = format!("{}\n{}", t.title, said.join("\n"));
            matches(&words, &all.to_lowercase()).then(|| {
                let line = best_line(&words, all.split_once('\n').map_or("", |a| a.1));
                hit(&t.title, line, t.at.short(), Target::Thread(t.id))
            })
        });
        add("Assistant", threads.collect(), 4);
        found
    }
}

/// The places of the app: how they are called inside, and their names.
pub const PLACES: &[(&str, &str)] = &[
    ("home", "Home"),
    ("chat", "Chat"),
    ("mail", "Mail"),
    ("calendar", "Calendar"),
    ("notes", "Notes"),
    ("files", "Files"),
    ("assistant", "Assistant"),
    ("extensions", "Extensions"),
    ("settings", "Settings"),
    ("notifications", "Notifications"),
    ("monitoring", "Monitoring"),
    ("support", "Support"),
];
/// The key, the name, and the letter that calls it together with Cmd or Ctrl and Shift.
pub const COMMANDS: [(&str, &str, &str); 6] = [
    ("chat", "Start a chat", "C"),
    ("compose", "Write a mail", "M"),
    ("event", "Plan an event", "E"),
    ("note", "Start a note", "N"),
    ("theme", "Change between light and dark", "D"),
    ("offline", "Work without a connection", ""),
];
/// How the keys of a command are written on this computer.
pub fn keys(shift: bool, letter: &str) -> String {
    match (letter, cfg!(target_os = "macos"), shift) {
        ("", ..) => String::new(),
        (_, true, true) => format!("⇧⌘{letter}"),
        (_, true, false) => format!("⌘{letter}"),
        (_, false, true) => format!("Ctrl+Shift+{letter}"),
        (_, false, false) => format!("Ctrl+{letter}"),
    }
}

/// An answer with everything an answer can have.
pub const LONG_ANSWER: &str = "The sound of the storm should rise slowly, stay for a while and fall \
again. This little program works out how loud it is at any second:\n\n```rust\n\
/// How loud the storm is, from 0 to 1.\n\
fn loudness(second: f32) -> f32 {\n    \
    let rise = (second / 20.0).min(1.0);\n    \
    let fall = ((90.0 - second) / 25.0).clamp(0.0, 1.0);\n    \
    // Quiet at both ends, so nobody is startled.\n    \
    (rise * fall).powi(2)\n\
}\n```\n\n\
With it the storm lasts 90 seconds:\n\n\
| Second | Loudness | What a visitor hears |\n| ---: | ---: | --- |\n\
| 0 | 0.00 | Only the room |\n| 10 | 0.25 | Wind far away |\n| 20 | 1.00 | The whole storm |\n\
| 65 | 1.00 | The last wave |\n| 80 | 0.16 | Rain on the window |\n\n\
### Before you use it\n\n\
1. Try it in the empty room first. With people in it the sound is softer.\n\
2. Keep a break of **four minutes** between two storms.\n\
3. Put a sign at the door for those who do not like loud sounds.\n\n\
> The bell in the next room should stay silent while the storm lasts.\n\n\
Shall I put these points into the note about the storm?";

fn matches(words: &[String], text: &str) -> bool {
    words.iter().all(|w| text.contains(w.as_str()))
}
/// The line with most of the words, without the marks of a list or a heading.
fn best_line<'a>(words: &[String], text: &'a str) -> &'a str {
    let lines = text.lines().filter(|l| !l.trim().is_empty());
    let best = lines.rev().max_by_key(|l| {
        let line = l.to_lowercase();
        words.iter().filter(|w| line.contains(w.as_str())).count()
    });
    best.unwrap_or_default()
        .trim_start_matches(['#', '-', '>', '|', ' '])
}
fn mail_words(m: &Mail) -> String {
    format!("{} {} {} {}", m.from.0, m.from.1, m.subject, m.body).to_lowercase()
}
impl Appointment {
    pub(super) fn dates(&self) -> impl Iterator<Item = i64> + use<> {
        let (year, month, day) = civil_from_days(self.from.day());
        self.repeats
            .dates(rusty_gui::SimpleDate { year, month, day })
            .map(|d| days_from_civil(d.year, d.month, d.day))
    }
}

/// The second mailbox this person can send from.
pub const PRESS: &str = "press@example.com";

/// A mail that is being written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// The saved one it goes on with.
    pub id: Option<u64>,
    pub press: bool,
    pub answers: Option<u64>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    pub files: Vec<Attached>,
}
