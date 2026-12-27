//! The frame: the places of the app at the side, or at the lower edge of a phone, one screen at a
//! time, messages and dialogs above.
//!
//! # How a screen is added
//!
//! One file per screen, for instance `notes.rs`, with a struct that keeps `shared` handles to its
//! widgets and implements [`parts::Screen`]:
//!
//! - `pub fn new(desk: Desk) -> (Self, impl Widget + 'static)` builds it. `desk.store` is the data
//!   of the whole app. Nothing is kept twice: what a person changes goes through a method of
//!   [`data::Data`], and each screen reads it again in `refresh`.
//! - `react` runs after every event while the screen is in front and asks the handles what
//!   happened. `open` gets the place somebody wants to go to, as a note or a command such as
//!   "note". `deep` says that a phone shows a page of its own, so the bar below goes.
//! - `busy` says that something is still loading. `react` then runs again at each picture, and a
//!   snapshot waits for it. For other work over time call `root.request_tick()` in `react`.
//! - `desk.go`, `say` (with an undo token), `trouble`, `ask` and `close` reach the frame.
//!
//! A page that is reached from another place, as the versions of a file, is a screen too. Its view
//! is [`parts::beyond`], its name stands in [`PAGES`], and `desk.go(Target::Page(name, id))` opens
//! it. A place of its own in the rail stands in [`data::PLACES`], at the end.
//!
//! What only one screen knows lives in its own file, as `pub struct Shares` with `Default`, and is
//! one field of [`data::Data`]. Its methods are an `impl Data` there. The invented content comes
//! from a function in the same file that [`sample`] calls.
//!
//! Then five lines here: the module, the screen and its page in [`open`], its name in
//! [`SCREENS`], and the target that `--snapshot` opens. The test `workplace` checks every entry of
//! [`SCREENS`] in both themes and both sizes. Add one test there for each thing a person does.
#[path = "accounts.rs"]
pub mod accounts;
#[path = "assistant.rs"]
pub mod assistant;
#[path = "attachments.rs"]
mod attachments;
#[path = "calendar.rs"]
pub mod calendar;
#[path = "chat.rs"]
pub mod chat;
#[path = "conflict.rs"]
pub mod conflict;
#[path = "drafts.rs"]
pub mod drafts;
#[path = "find.rs"]
pub mod find;
#[path = "folders.rs"]
pub mod folders;
#[path = "history.rs"]
pub mod history;
#[path = "letter.rs"]
pub mod letter;
#[path = "links.rs"]
pub mod links;
#[path = "members.rs"]
pub mod members;
#[path = "shared.rs"]
pub mod shared;
#[path = "sharing.rs"]
pub mod sharing;
#[path = "storage.rs"]
pub mod storage;
#[path = "trash.rs"]
pub mod trash;
// The model answers for all screens. Not each program that uses it needs all of it.
#[allow(dead_code)]
#[path = "data.rs"]
pub mod data;
#[path = "emoji.rs"]
pub mod emoji;
#[path = "extensions.rs"]
pub mod extensions;
#[path = "files.rs"]
pub mod files;
#[path = "home.rs"]
pub mod home;
#[path = "mail.rs"]
pub mod mail;
#[path = "notes.rs"]
pub mod notes;
#[path = "participants.rs"]
pub mod participants;
#[allow(dead_code)] // A screen takes from it what it needs.
#[path = "parts.rs"]
pub mod parts;
#[path = "people.rs"]
pub mod people;
#[allow(dead_code)]
#[path = "pictures.rs"]
pub mod pictures;
#[path = "sample.rs"]
pub mod sample;
#[path = "search.rs"]
pub mod search;
#[path = "settings.rs"]
pub mod settings;

#[path = "usage.rs"]
pub mod usage;

#[path = "monitoring.rs"]
pub mod monitoring;

#[path = "sessions.rs"]
pub mod sessions;

#[path = "support.rs"]
pub mod support;

#[path = "autopilot.rs"]
pub mod autopilot;

#[path = "advanced.rs"]
pub mod advanced;
#[path = "background.rs"]
pub mod background;
#[path = "console.rs"]
pub mod console;
#[path = "extension_log.rs"]
pub mod extension_log;
#[path = "extension_panel.rs"]
pub mod extension_panel;
#[path = "extension_settings.rs"]
pub mod extension_settings;
#[path = "extension_storage.rs"]
pub mod extension_storage;
#[path = "help.rs"]
pub mod help;
#[path = "me.rs"]
pub mod me;
#[path = "models.rs"]
pub mod models;
#[path = "notices.rs"]
pub mod notices;
#[path = "profiles.rs"]
mod profiles;
#[path = "provider_setup.rs"]
pub mod provider_setup;
#[path = "transcript.rs"]
pub mod transcript;
use profiles::build;
#[path = "navigation.rs"]
pub mod navigation;
#[path = "pdf_notes.rs"]
pub mod pdf_notes;
#[path = "preview.rs"]
pub mod preview;
#[path = "providers.rs"]
pub mod providers;
#[path = "spelling.rs"]
pub mod spelling;
#[path = "themes.rs"]
pub mod themes;
#[path = "tool_access.rs"]
pub mod tool_access;
#[path = "transfer.rs"]
pub mod transfer;
#[path = "updates.rs"]
pub mod updates;
#[path = "workspace.rs"]
pub mod workspace;
use data::*;
use parts::*;
use rusty_gui::{
    platform::{headless::HeadlessHost, notify::FakeNotifications},
    prelude::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

/// The names `--snapshot` takes, and what each shows.
pub const SCREENS: &[(&str, &str)] = &[
    ("usage", "Team usage and limits"),
    ("monitoring", "File service health"),
    ("sessions", "Find and resume assistant work"),
    ("support", "Help requests and replies"),
    ("autopilot", "Prepare the opening handover"),
    ("sharing", "Share an announcement"),
    ("guest", "The announcement as a guest sees it"),
    ("share-folder", "Share a folder"),
    ("share-note", "Share a note"),
    ("members", "People in the exhibition space"),
    ("shared", "Incoming invitations"),
    ("drafts", "Review competing drafts"),
    ("history", "Compare an announcement"),
    ("note-history", "Compare a checklist"),
    ("conflict", "Resolve a change to the meeting notes"),
    ("links", "Links from a conversation"),
    ("accounts", "Choose how to add an account"),
    ("account-access", "Review the requested access"),
    ("account-standards", "Mail and calendar services"),
    ("account-server", "Test a team server"),
    ("account-error", "Correct a server address"),
    ("account-identity", "Switch to the intended account"),
    ("account-sync", "Choose mailboxes and calendars"),
    ("account-remove", "Review what stays on this device"),
    ("trash", "Bring back what was deleted"),
    ("storage", "Check available storage"),
    ("storage-full", "Free up space for uploads"),
    ("providers", "Sample provider keys"),
    ("console", "Developer console and event log"),
    ("tool-access", "Folder access and past decisions"),
    ("navigation", "Choose the rail side and phone places"),
    ("provider-setup", "Set up an assistant provider"),
    ("transcript", "Read a session from the start"),
    ("models", "Choose the default assistant model"),
    ("transfer", "Preview archived assistant conversations"),
    ("workspace", "Review edits to a private copy of a note"),
    ("advanced", "Managed preferences and automation"),
    ("spelling", "Spelling and personal dictionary"),
    ("updates", "Check for an app update"),
    ("home-update", "An update offered on the first page"),
    ("home-loading", "The first page before the server answers"),
    ("mail-loading", "Mail before the server answers"),
    ("note-unsaved", "A note the server did not take yet"),
    ("help", "Search the Workplace guide"),
    ("extension-panel", "A harbour reminder from an extension"),
    ("extension-settings", "One extension’s preferences"),
    ("extension-log", "Events from an installed extension"),
    ("extension-storage", "Space used by an extension"),
    ("background", "Picture and motion preferences"),
    ("home", "What today brings"),
    ("home-extensions", "Extension panels on Home"),
    ("welcome", "First steps on the team"),
    ("chat", "A group with a long history"),
    ("new-chat", "Choose the people of a new chat"),
    ("emoji", "Pick an emoji"),
    ("find", "Search in one chat"),
    ("person", "Who somebody is"),
    ("participants", "Programs that take part in chats"),
    ("mail", "The inbox"),
    ("older-mail", "Loading older mail"),
    ("mail-job", "Moving mail to the archive"),
    ("message", "A conversation"),
    ("receipt", "A missing delivery receipt"),
    ("compose", "An answer that is written"),
    ("reminder", "An event about to start"),
    ("reminders", "Two reminders over the inbox"),
    ("calendar-scope", "Choose which dates to change"),
    ("calendar-source", "Reconnect a calendar with saved events"),
    ("calendar", "The working week"),
    ("month", "Six weeks of events"),
    ("day", "Today in detail"),
    ("clock", "The day the clocks go forward"),
    ("event", "Plan an event"),
    ("invitation", "An invitation and the guests' availability"),
    ("notes", "Notes by folder"),
    ("note-blocks", "The blocks a slash offers"),
    ("note", "The opening checklist"),
    ("tides", "A note with a picture"),
    ("search", "Recent chats and commands"),
    ("results", "Search across the workplace"),
    ("notifications", "Notifications and muted chats"),
    ("files", "Folders and recent files"),
    ("picture", "A picture in the exhibition"),
    ("preview", "A picture that came with a mail"),
    ("pdf", "A guide with notes"),
    ("pdf-contents", "Chapters of the guide"),
    ("attachment-limit", "Choose a smaller attachment"),
    ("pdf-notes", "All notes in a document"),
    ("pdf-conflict", "Two edits to a document note"),
    ("assistant", "Assistant threads"),
    ("approval", "A proposed mail"),
    ("answer", "A long answer with code and a table"),
    ("extensions", "The extension store"),
    ("extension", "An extension and the access it needs"),
    ("failed-extension", "An extension that could not load"),
    ("settings", "Search the settings"),
    ("appearance", "Theme, spacing and text"),
    ("themes", "Every theme, favorites first"),
    ("me", "The menu of the own account"),
    ("private", "The private inbox"),
    ("photo", "Choosing the own photo"),
    ("settings-alerts", "Alerts and quiet hours"),
    ("settings-previews", "Choose chat and note previews"),
    ("settings-mail", "Choose whose pictures are loaded"),
    ("connections", "Accounts and services"),
    ("sign-in", "Signing back in"),
    ("account", "Profile and availability"),
    ("shortcuts", "Keyboard shortcuts"),
];
/// Pages that [`Target::Page`] opens from another place, and the place that stays marked.
pub const PAGES: &[(&str, &str)] = &[
    ("providers", "settings"),
    ("console", "settings"),
    ("tool-access", "assistant"),
    ("navigation", "settings"),
    ("provider-setup", "settings"),
    ("transcript", "assistant"),
    ("models", "assistant"),
    ("transfer", "assistant"),
    ("workspace", "assistant"),
    ("advanced", "settings"),
    ("spelling", "settings"),
    ("updates", "settings"),
    ("help", "settings"),
    ("extension-panel", "extensions"),
    ("extension-settings", "extensions"),
    ("extension-log", "extensions"),
    ("extension-storage", "extensions"),
    ("background", "settings"),
    ("themes", "settings"),
    ("usage", "settings"),
    ("sessions", "assistant"),
    ("autopilot", "assistant"),
    ("members", "chat"),
    ("shared", "files"),
    ("drafts", "mail"),
    ("history", "files"),
    ("conflict", "notes"),
    ("links", "chat"),
    ("accounts", "settings"),
    ("storage", "files"),
    ("trash", "files"),
    ("participants", "chat"),
];
/// The places in the bar of a phone. The last one leads to all others.
fn phone_bar(keys: [&'static str; 4]) -> TabBar {
    TabBar::new(
        keys.map(|id| {
            let name = PLACES.iter().find(|q| q.0 == id).map_or(id, |q| q.1);
            TabBarItem::new(name, icon(id))
        })
        .into_iter()
        .chain([TabBarItem::new("More", IconName::Menu)]),
    )
}

fn more_places(data: &Data) -> List {
    let others = PLACES
        .iter()
        .filter(|(key, _)| !data.navigation.bar.contains(key));
    let rows = std::iter::once(("me", data.me().name)).chain(others.clone().copied());
    let mut more = List::new(rows.map(|(id, name)| ListRowItem::new(id, name)).collect())
        .with_label("More places")
        .with_variant(ListVariant::Plain);
    for (id, _) in others {
        more.set_row_icon(id, icon(id));
    }
    more
}

pub fn icon(place: &str) -> IconName {
    match place {
        "monitoring" => IconName::Waveform,
        "support" => IconName::Inbox,
        "home" => IconName::Home,
        "chat" => IconName::Chat,
        "mail" => IconName::Mail,
        "calendar" => IconName::Calendar,
        "notes" => IconName::Note,
        "files" => IconName::Folder,
        "assistant" => IconName::Sparkles,
        "extensions" => IconName::Grid,
        "notifications" => IconName::Bell,
        _ => IconName::Settings,
    }
}

#[allow(dead_code)] // The tests look at the data.
pub struct App {
    pub root: Root,
    pub store: Store,
    /// The place that is shown.
    pub place: Rc<RefCell<&'static str>>,
    /// Whether the screen in front still loads something, see [`wait`].
    pub busy: Rc<Cell<bool>>,
    /// The desktop that shows the notices.
    pub desktop: FakeNotifications,
}

struct Frame {
    mail_jobs: Shared<mail::Jobs>,
    reminders: calendar::Reminders,
    notices: notices::Notices,
    appearance: settings::Appearance,
    desk: Desk,
    place: Rc<RefCell<&'static str>>,
    me: me::Me,
    rail: Shared<NavStrip>,
    foot: Shared<NavStrip>,
    bar: Shared<TabBar>,
    bar_keys: [&'static str; 4],
    sides: Shared<Pages>,
    bar_slot: Slot,
    pages: Shared<Pages>,
    more: Shared<List>,
    search: Option<search::Search>,
    profile: Option<people::Profile>,
    preview: Option<preview::Preview>,
    screens: Vec<(&'static str, Box<dyn Screen>)>,
    word_ms: f32,
    seen: u64,
    deep: Option<bool>,
    busy: Rc<Cell<bool>>,
    /// Where the arrow of a page leads.
    behind: Vec<&'static str>,
}
impl Frame {
    fn count(data: &Data, place: &str) -> usize {
        match place {
            "chat" => data.unread_chats(),
            "mail" => data.unread_in("inbox"),
            "assistant" => data.questions(),
            "extensions" => data.extension_updates(),
            _ => 0,
        }
    }
    fn places(data: &Data) -> Vec<NavItem> {
        data.navigation
            .order
            .iter()
            .map(|(id, name)| {
                NavItem::new(*id, *name, icon(id)).with_count(Self::count(data, id) as u32)
            })
            .collect()
    }
    fn screen(&mut self) -> Option<&mut Box<dyn Screen>> {
        let place = *self.place.borrow();
        let found = self.screens.iter_mut().find(|(id, _)| *id == place);
        found.map(|(_, screen)| screen)
    }
    fn show(&mut self, place: &'static str) {
        self.desk.store.borrow_mut().visited(place);
        *self.place.borrow_mut() = place;
        self.pages.borrow_mut().show(place);
        let of = PAGES.iter().find(|p| p.0 == place);
        self.mark(of.map_or(place, |p| p.1));
    }
    /// Shows where in the app the page belongs.
    fn mark(&mut self, place: &'static str) {
        self.rail.borrow_mut().set_selected(place);
        self.foot.borrow_mut().set_selected(place);
        let spot = self
            .bar_keys
            .iter()
            .position(|p| *p == place)
            .unwrap_or(self.bar_keys.len());
        self.bar.borrow_mut().set_selected(spot);
    }
    fn go(&mut self, target: &Target) {
        if let Target::Page(name, _) = target {
            let from = *self.place.borrow();
            if from != *name {
                self.behind.push(from);
            }
            self.show(name);
            if let Target::Page("history", id) = *target {
                // Notes and files share the page that compares their versions.
                if self.desk.store.borrow().note(id).is_some() {
                    self.mark("notes");
                }
            }
            if from == "notes" && *name == "trash" {
                self.mark("notes");
            }
            if let Some(screen) = self.screen() {
                screen.open(target);
            }
            return;
        }
        self.behind.clear();
        let place = match target {
            Target::Page(..) => return,
            Target::Place(place) => place,
            Target::Person(_) => return,
            Target::Chat(..) => "chat",
            Target::Mail(_) => "mail",
            Target::Note(_) => "notes",
            Target::File(_) => "files",
            Target::Event(_) | Target::Occurrence(..) => "calendar",
            Target::Thread(_) => "assistant",
            Target::Command(name) => match *name {
                "compose" | "mail-job" => "mail",
                "event" => "calendar",
                "note" => "notes",
                "chat" | "emoji" | "find" => "chat",
                "offline" => {
                    let online = self.desk.store.borrow().online;
                    self.desk.store.borrow_mut().set_online(!online);
                    return;
                }
                _ => return,
            },
        };
        let place = PLACES
            .iter()
            .map(|p| p.0)
            .chain(["more"])
            .find(|p| *p == place)
            .unwrap_or("home");
        self.show(place);
        if let Some(screen) = self.screen() {
            screen.open(target);
        }
    }

    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        if data.revision == self.seen {
            return;
        }
        self.seen = data.revision;
        self.me.refresh();
        self.sides.borrow_mut().show(if data.navigation.right {
            "right"
        } else {
            "left"
        });
        if self.bar_keys != data.navigation.bar {
            self.bar_keys = data.navigation.bar;
            *self.bar.borrow_mut() = phone_bar(self.bar_keys);
            *self.more.borrow_mut() = more_places(&data);
            let place = *self.place.borrow();
            self.mark(PAGES.iter().find(|p| p.0 == place).map_or(place, |p| p.1));
        }
        let face = data.face(data.me().name);
        self.more.borrow_mut().set_row_avatar("me", face);
        self.rail.borrow_mut().set_items(Self::places(&data));
        self.foot.borrow_mut().set_items([
            NavItem::new("notifications", "Notification inbox", IconName::Bell)
                .with_count(search::unread(&data)),
            NavItem::new("settings", "Settings", IconName::Settings),
        ]);
        let mut bar = self.bar.borrow_mut();
        let mut hidden = 0;
        for &(key, _) in PLACES {
            let count = Self::count(&data, key) as u32;
            if let Some(i) = self.bar_keys.iter().position(|k| *k == key) {
                bar.set_badge(
                    i,
                    if key == "notifications" {
                        search::unread(&data)
                    } else {
                        count
                    },
                );
            } else {
                hidden += count;
            }
        }
        bar.set_badge(self.bar_keys.len(), hidden);
        drop((bar, data));
        for (_, screen) in &mut self.screens {
            screen.refresh();
        }
    }
    fn react(&mut self, root: &mut Root, event: &Event) {
        let chosen = [&self.rail, &self.foot].map(|r| r.borrow_mut().take_action());
        for intent in chosen.into_iter().flatten() {
            if let NavIntent::Move { key, anchor, after } = intent {
                self.desk
                    .store
                    .borrow_mut()
                    .move_place(&key, &anchor, after);
            } else if let NavIntent::Activate(key) = intent {
                if let Some(place) = PLACES.iter().find(|p| p.0 == key) {
                    self.desk.go(Target::Place(place.0));
                }
            }
        }
        let tapped = self.bar.borrow_mut().take_choice();
        if let Some(i) = tapped {
            let place = self.bar_keys.get(i).copied().unwrap_or("more");
            self.desk.go(Target::Place(place));
        }
        if self.more.borrow_mut().was_activated() {
            let list = self.more.borrow();
            if let Some(&key) = list.selected_ids().first() {
                if let Some(&(place, _)) = PLACES.iter().find(|p| p.0 == key) {
                    self.desk.go(Target::Place(place));
                } else if key == "me" {
                    self.me.show(root);
                }
            }
        }
        if let Event::KeyDown { key, modifiers, .. } = event {
            if !root.is_dialog_open() {
                let data = self.desk.store.borrow();
                if let Some(target) = data.shortcuts.action(Keystroke::new(*key, *modifiers)) {
                    self.desk.go(target);
                }
            }
        }
        if let Some(screen) = self.screen() {
            screen.react(root, event);
        }
        search::react(&mut self.search, root, &self.desk);
        self.me.react(root, &self.appearance);
        people::Profile::react(&mut self.profile, root, &self.desk);
        preview::Preview::react(&mut self.preview, root, &self.desk, event);
        self.reminders.react(&self.desk, root, event);
        self.notices.react(event);
        chat::advance(&self.desk, root, event);
        updates::advance(&self.desk, root, event);
        extensions::advance_check(&self.desk, root, event);
        parts::advance_start(&self.desk, root, event);
        self.mail_jobs.borrow_mut().advance(&self.desk, root, event);
        assistant::advance(&self.desk, root, event, &mut self.word_ms);
        while let Some(event) = root.child.take_event() {
            if let ToastEvent::Action(id) = event {
                if let Ok(token) = id.parse() {
                    self.desk.store.borrow_mut().undo(token);
                }
            }
        }
        // A wish may lead to the next one, as when a command opens a screen that asks something.
        for _ in 0..3 {
            for wish in self.desk.take() {
                match wish {
                    Wish::Go(Target::Command("search")) => {
                        self.search = Some(search::Search::open(root, &self.desk, ""));
                    }
                    Wish::Go(Target::Person(who)) => {
                        self.profile = Some(people::Profile::open(root, &self.desk, who));
                    }
                    Wish::Go(Target::Command("theme")) => self.appearance.toggle(root),
                    Wish::Go(target) => self.go(&target),
                    Wish::Back => {
                        let to = self.behind.pop().unwrap_or("home");
                        self.show(to);
                    }
                    Wish::Say(words, undo) => {
                        let toast = match undo {
                            Some(token) => Toast::new(words)
                                .with_id(token.to_string())
                                .with_action("Undo"),
                            None => Toast::new(words),
                        };
                        root.child.push(toast);
                    }
                    Wish::Trouble(words) => {
                        root.child.push(Toast::new(words).with_tone(Tone::Danger))
                    }
                    Wish::Preview(files, at) => {
                        self.preview = Some(preview::Preview::open(root, &self.desk, files, at));
                    }
                    Wish::Ask(name, dialog) => root.show(name, *dialog),
                    Wish::Close => root.close_dialog(),
                }
                root.repaint();
            }
            self.refresh();
        }
        self.reminders.refresh(&self.desk, root);
        self.notices.post(&self.reminders);
        self.appearance
            .sync_mode(root, &mut self.desk.store.borrow_mut());
        let busy = self.screen().is_some_and(|s| s.busy());
        self.busy.set(busy);
        if busy {
            root.request_tick();
        }
        let deep = self.screen().is_some_and(|s| s.deep());
        if self.deep != Some(deep) {
            self.deep = Some(deep);
            if deep {
                put(&self.bar_slot, Space::fixed(0., 0.));
            } else {
                put(&self.bar_slot, self.bar.clone());
            }
            root.repaint();
        }
    }
}

/// The app with a screen in front, named as in [`SCREENS`].
pub fn open(screen: &str) -> App {
    build(screen, None)
}
#[allow(dead_code)] // Only a native window needs to wake itself.
pub fn live(wake: rusty_gui::platform::Waker) -> Root {
    let app = build("welcome", Some(wake));
    app.store.borrow_mut().starting = 700.;
    app.root
}
fn assemble(
    screen: &str,
    wake: Option<rusty_gui::platform::Waker>,
    store: Store,
    place: Rc<RefCell<&'static str>>,
    busy: Rc<Cell<bool>>,
) -> (Frame, Root, FakeNotifications) {
    let preview = wake.is_none();
    let reminders = calendar::Reminders::new(screen, wake, &mut store.borrow_mut());
    let desk = Desk::new(store.clone());
    let (notices, desktop) = notices::Notices::new(desk.clone());
    let s = space();

    let (mut extensions, store_view) = extensions::Extensions::new(desk.clone());
    match screen {
        "extension" => extensions.show("labels"),
        "failed-extension" => extensions.show("polls"),
        _ => {}
    }
    let (assistant, assistant_view) = assistant::Assistant::new(desk.clone());
    let (mut files, files_view) = files::Files::new(desk.clone());
    let (members, members_view) = members::Members::new(desk.clone());
    let (incoming, shared_view) = shared::Incoming::new(desk.clone());
    let (drafts, drafts_view) = drafts::Drafts::new(desk.clone());
    let (history, history_view) = history::History::new(desk.clone());
    let (conflict, conflict_view) = conflict::Conflict::new(desk.clone());
    let (links, links_view) = links::Links::new(desk.clone());
    let (storage, storage_view) = storage::Storage::new(desk.clone());
    let (trash, trash_view) = trash::Trash::new(desk.clone());
    let (home, home_view) = home::Home::new(desk.clone());
    let (chat, chat_view) = chat::Chats::new(desk.clone());
    let (participants, participants_view) = participants::Participants::new(desk.clone());
    let (mail, mail_view) = mail::Mails::new(desk.clone());
    let (notifications, alerts) = search::Notifications::new(desk.clone());
    let (mut accounts, accounts_view) = accounts::Accounts::new(desk.clone());
    let account_page = accounts.example(screen);
    let (settings, settings_view) = settings::Settings::new(
        desk.clone(),
        if account_page.is_some() {
            "connections"
        } else {
            screen
        },
    );
    let (mut notes, notes_view) = notes::Notes::new(desk.clone());
    let (calendar, calendar_view) = calendar::Schedule::new(desk.clone(), screen);
    match screen {
        "sharing" | "guest" => files.share(431, screen == "guest"),
        "share-folder" => files.share(401, false),
        "share-note" => notes.share(301),
        _ => {}
    }
    let more = shared(more_places(&store.borrow()));
    let more_view = page(
        Column::new()
            .push(PageHeader::new("More"))
            .push_sized(more.clone(), Sizing::fill()),
        560.,
    );
    let (usage, usage_view) = usage::Usage::new(desk.clone());
    let (monitoring, monitoring_view) = monitoring::Monitoring::new(desk.clone());
    let (sessions, sessions_view) = sessions::Sessions::new(desk.clone());
    let (support, support_view) = support::Support::new(desk.clone());
    let (autopilot, autopilot_view) = autopilot::Autopilot::new(desk.clone());
    let (providers, providers_view) = providers::Providers::new(desk.clone());
    let (console, console_view) = console::Console::new(desk.clone());
    let (tool_access, tool_access_view) = tool_access::Access::new(desk.clone());
    let (navigation, navigation_view) = navigation::Navigation::new(desk.clone());
    let (provider_setup, provider_setup_view) = provider_setup::Setup::new(desk.clone());
    let (transcript, transcript_view) = transcript::Transcript::new(desk.clone());
    let (models, models_view) = models::Models::new(desk.clone());
    let (transfer, transfer_view) = transfer::Transfer::new(desk.clone());
    let (workspace, workspace_view) = workspace::Workspace::new(desk.clone());
    let (advanced, advanced_view) = advanced::Advanced::new(desk.clone());
    let (spelling, spelling_view) = spelling::Spelling::new(desk.clone(), preview);
    let (updates, updates_view) = updates::Updates::new(desk.clone());
    let (help, help_view) = help::Help::new(desk.clone());
    let (extension_panel, extension_panel_view) =
        extension_panel::ExtensionPanel::new(desk.clone());
    let (extension_settings, extension_settings_view) =
        extension_settings::ExtensionSettings::new(desk.clone());
    let (extension_log, extension_log_view) = extension_log::ExtensionLog::new(desk.clone());
    let (extension_storage, extension_storage_view) =
        extension_storage::ExtensionStorage::new(desk.clone());
    let (background, background_view) = background::Background::new(desk.clone());
    let (themes, themes_view) = themes::Themes::new(desk.clone(), settings.appearance.clone());
    let pages = shared(
        Pages::new()
            .push("background", background_view)
            .push("themes", themes_view)
            .push("extension-panel", extension_panel_view)
            .push("extension-settings", extension_settings_view)
            .push("extension-log", extension_log_view)
            .push("extension-storage", extension_storage_view)
            .push("help", help_view)
            .push("updates", updates_view)
            .push("spelling", spelling_view)
            .push("console", console_view)
            .push("tool-access", tool_access_view)
            .push("navigation", navigation_view)
            .push("provider-setup", provider_setup_view)
            .push("transcript", transcript_view)
            .push("models", models_view)
            .push("transfer", transfer_view)
            .push("workspace", workspace_view)
            .push("advanced", advanced_view)
            .push("providers", providers_view)
            .push("autopilot", autopilot_view)
            .push("support", support_view)
            .push("sessions", sessions_view)
            .push("monitoring", monitoring_view)
            .push("usage", usage_view)
            .push("extensions", store_view)
            .push("assistant", assistant_view)
            .push("files", files_view)
            .push("members", members_view)
            .push("shared", shared_view)
            .push("drafts", drafts_view)
            .push("history", history_view)
            .push("conflict", conflict_view)
            .push("links", links_view)
            .push("accounts", accounts_view)
            .push("storage", storage_view)
            .push("trash", trash_view)
            .push("home", home_view)
            .push("chat", chat_view)
            .push("participants", participants_view)
            .push("mail", mail_view)
            .push("notifications", alerts)
            .push("settings", settings_view)
            .push("notes", notes_view)
            .push("calendar", calendar_view)
            .push("more", more_view),
    );
    let rail = shared(NavStrip::new(Frame::places(&store.borrow())).with_axis(Axis::Vertical));
    let foot = shared(
        NavStrip::new([NavItem::new("settings", "Settings", IconName::Settings)])
            .with_axis(Axis::Vertical),
    );
    let bar_keys = store.borrow().navigation.bar;
    let bar = shared(phone_bar(bar_keys));
    let bar_slot = slot(bar.clone());
    let me = me::Me::new(desk.clone());
    let mut head = Container::new(me.button.clone());
    head.spec = rusty_gui::layout_engine::ContainerSpec::new()
        .with_padding(Insets::symmetric(0., s.s1))
        .with_alignment(Alignment::Center, Alignment::Start);
    let side = Column::new()
        .with_gap(s.s2)
        .push_sized(head, Sizing::shrink().with_width(Length::Fill))
        .push_sized(rail.clone(), Sizing::shrink().with_height(Length::Fill))
        .push(foot.clone());
    let content = background::behind(&desk, pages.clone());
    let side = shared(padded(side, s.s2, s.s3));
    let height = Sizing::shrink().with_height(Length::Fill);
    let left = Row::new()
        .with_gap(0.)
        .push_sized(side.clone(), height)
        .push(Rule::vertical())
        .push_sized(content.clone(), Sizing::fill());
    let right = Row::new()
        .with_gap(0.)
        .push_sized(content.clone(), Sizing::fill())
        .push(Rule::vertical())
        .push_sized(side, height);
    let wide = shared(Pages::new().push("left", left).push("right", right));
    let phone = Column::new()
        .with_gap(0.)
        .push_sized(content, Sizing::fill())
        .push_sized(bar_slot.clone(), rest());

    let mut frame = Frame {
        mail_jobs: mail.jobs.clone(),
        reminders,
        notices,
        appearance: settings.appearance.clone(),
        desk: desk.clone(),
        place: place.clone(),
        me,
        rail,
        foot,
        bar,
        sides: wide.clone(),
        bar_keys,
        bar_slot,
        pages,
        more,
        search: None,
        profile: None,
        preview: None,
        screens: vec![
            ("background", Box::new(background)),
            ("themes", Box::new(themes)),
            ("extension-panel", Box::new(extension_panel)),
            ("extension-settings", Box::new(extension_settings)),
            ("extension-log", Box::new(extension_log)),
            ("extension-storage", Box::new(extension_storage)),
            ("help", Box::new(help)),
            ("updates", Box::new(updates)),
            ("spelling", Box::new(spelling)),
            ("console", Box::new(console)),
            ("tool-access", Box::new(tool_access)),
            ("navigation", Box::new(navigation)),
            ("provider-setup", Box::new(provider_setup)),
            ("transcript", Box::new(transcript)),
            ("models", Box::new(models)),
            ("transfer", Box::new(transfer)),
            ("workspace", Box::new(workspace)),
            ("advanced", Box::new(advanced)),
            ("providers", Box::new(providers)),
            ("autopilot", Box::new(autopilot)),
            ("support", Box::new(support)),
            ("sessions", Box::new(sessions)),
            ("monitoring", Box::new(monitoring)),
            ("usage", Box::new(usage)),
            ("extensions", Box::new(extensions)),
            ("assistant", Box::new(assistant)),
            ("files", Box::new(files)),
            ("members", Box::new(members)),
            ("shared", Box::new(incoming)),
            ("drafts", Box::new(drafts)),
            ("history", Box::new(history)),
            ("conflict", Box::new(conflict)),
            ("links", Box::new(links)),
            ("accounts", Box::new(accounts)),
            ("storage", Box::new(storage)),
            ("trash", Box::new(trash)),
            ("home", Box::new(home)),
            ("chat", Box::new(chat)),
            ("participants", Box::new(participants)),
            ("mail", Box::new(mail)),
            ("notifications", Box::new(notifications)),
            ("settings", Box::new(settings)),
            ("notes", Box::new(notes)),
            ("calendar", Box::new(calendar)),
        ],
        word_ms: 0.,
        seen: 0,
        deep: None,
        busy,
        behind: vec![],
    };
    // Above the bar of a phone, a composer and the commands of a mail. At the top they would lie
    // over the first row of a list, which is what a person opens after the last one is gone.
    let messages = ToastStack::new(Responsive::new(phone, wide))
        .with_place(ToastPlace::BottomCenter)
        .with_clear(Insets {
            bottom: Theme::default_dark().control_heights.touch + s.s3,
            ..Insets::ZERO
        });
    let mut root: Root = WindowRoot::new(messages).with_margin(0.);
    match screen {
        "extension" | "failed-extension" => desk.go(Target::Place("extensions")),
        "approval" => desk.go(Target::Thread(501)),
        "answer" => desk.go(Target::Thread(504)),
        "usage" => desk.go(Target::Page("usage", 0)),
        "sessions" => desk.go(Target::Page("sessions", 0)),
        "autopilot" => desk.go(Target::Page("autopilot", 0)),
        "sharing" => desk.go(Target::File(431)),
        "guest" => desk.go(Target::File(431)),
        "share-folder" => desk.go(Target::File(401)),
        "share-note" => desk.go(Target::Note(301)),
        "members" => desk.go(Target::Page("members", 0)),
        "shared" => desk.go(Target::Page("shared", 0)),
        "drafts" => desk.go(Target::Mail(11)),
        "history" => desk.go(Target::Page("history", 431)),
        "note-blocks" => desk.go(Target::Note(305)),
        "themes" => desk.go(Target::Page("themes", 0)),
        "welcome" => {
            store.borrow_mut().first_steps = Some(Default::default());
            desk.go(Target::Place("home"));
        }
        "home-update" => {
            store.borrow_mut().updates.find();
            desk.go(Target::Place("home"));
        }
        "home-loading" => {
            store.borrow_mut().starting = 9_000.;
            desk.go(Target::Place("home"));
        }
        "mail-loading" => {
            store.borrow_mut().starting = 9_000.;
            desk.go(Target::Place("mail"));
        }
        "note-unsaved" => {
            store.borrow_mut().failing_saves = 2;
            desk.go(Target::Note(305));
        }
        "note-history" => desk.go(Target::Page("history", 301)),
        "conflict" => desk.go(Target::Page("conflict", 304)),
        "links" => desk.go(Target::Page("links", 0)),
        _ if account_page.is_some() => {
            desk.go(Target::Place("settings"));
            desk.go(Target::Page("accounts", account_page.unwrap_or_default()));
        }
        "storage" => desk.go(Target::Page("storage", 0)),
        "trash" => desk.go(Target::Page("trash", 0)),
        "storage-full" => {
            store.borrow_mut().save_proofs();
            desk.go(Target::Page("storage", 0))
        }
        "providers" => desk.go(Target::Page("providers", 0)),
        "console" => desk.go(Target::Page("console", 0)),
        "tool-access" => desk.go(Target::Page("tool-access", 0)),
        "navigation" => desk.go(Target::Page("navigation", 0)),
        "provider-setup" => desk.go(Target::Page("provider-setup", 0)),
        "transcript" => desk.go(Target::Page("transcript", 504)),
        "models" => desk.go(Target::Page("models", 0)),
        "transfer" => desk.go(Target::Page("transfer", 0)),
        "workspace" => desk.go(Target::Page("workspace", 0)),
        "advanced" => desk.go(Target::Page("advanced", 0)),
        "spelling" => desk.go(Target::Page("spelling", 0)),
        "updates" => desk.go(Target::Page("updates", 0)),
        "help" => desk.go(Target::Page("help", 0)),
        "extension-panel" => desk.go(Target::Page("extension-panel", 0)),
        "extension-settings" => desk.go(Target::Page("extension-settings", 0)),
        "extension-log" => desk.go(Target::Page("extension-log", 0)),
        "extension-storage" => desk.go(Target::Page("extension-storage", 0)),
        "background" => desk.go(Target::Page("background", 0)),
        "picture" => desk.go(Target::File(413)),
        "preview" => {
            let mut data = store.borrow_mut();
            data.looked_at.push("Whale 1.png".into());
            let files = data.mail(7).map(|m| m.files.clone()).unwrap_or_default();
            desk.go(Target::Mail(7));
            desk.wish(parts::Wish::Preview(files, 0));
        }
        "pdf" | "pdf-contents" | "pdf-notes" | "pdf-conflict" => desk.go(Target::File(405)),
        "chat" => desk.go(Target::Chat("exhibition", None)),
        "new-chat" => {
            desk.go(Target::Chat("grace", None));
            desk.go(Target::Command("chat"));
        }
        "emoji" => {
            desk.go(Target::Chat("exhibition", None));
            desk.go(Target::Command("emoji"));
        }
        "find" => {
            desk.go(Target::Chat("exhibition", None));
            desk.go(Target::Command("find"));
        }
        "person" => {
            desk.go(Target::Chat("exhibition", None));
            desk.go(Target::Person(1));
        }
        "participants" => {
            desk.go(Target::Place("chat"));
            desk.go(Target::Page("participants", 0));
        }
        "home-extensions" => desk.go(Target::Place("home")),
        "older-mail" => desk.go(Target::Place("mail")),
        "message" => desk.go(Target::Mail(1)),
        "mail-job" => desk.go(Target::Command("mail-job")),
        "attachment-limit" | "receipt" | "compose" => desk.go(Target::Command("compose")),
        "search" | "results" => {
            frame.show("home");
            let query = if screen == "results" { "lamps" } else { "" };
            frame.search = Some(search::Search::open(&mut root, &desk, query));
        }
        name if settings::section(name).is_some() => desk.go(Target::Place("settings")),
        "note" => desk.go(Target::Note(301)),
        "tides" => desk.go(Target::Note(302)),
        "reminder" | "reminders" => desk.go(Target::Place("mail")),
        "calendar-source" | "calendar-scope" | "month" | "day" | "clock" => {
            desk.go(Target::Place("calendar"))
        }
        "event" => desk.go(Target::Command("event")),
        "invitation" => desk.go(Target::Event(203)),
        name => {
            let place = PLACES.iter().map(|p| p.0).chain(["more"]);
            let place = place.into_iter().find(|p| *p == name).unwrap_or("home");
            desk.go(Target::Place(place));
        }
    }
    frame.react(&mut root, &Event::Wake);
    (frame, root, desktop)
}

/// Waits for what the screen in front loads in the background, as a page of a PDF.
#[allow(dead_code)] // Only pictures and tests need it.
pub fn wait(host: &mut HeadlessHost<Root>, busy: &Cell<bool>) {
    let end = Instant::now() + Duration::from_secs(20);
    while busy.get() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        host.dispatch(&Event::Tick { dt_ms: 5. });
        host.layout();
    }
    settle(host);
}

/// Does what a person does in an open screen to see the rest of it.
pub fn arrive(host: &mut HeadlessHost<Root>, screen: &str) {
    settle(host);
    let done = match screen {
        "home-extensions" => {
            host.dispatch(&Event::Scroll {
                pos: Point::new(host.width as f32 / 2., host.height as f32 / 2.),
                delta_y: 10000.,
                delta_x: 0.,
                modifiers: Modifiers::default(),
            });
            settle(host);
            return;
        }
        "older-mail" => {
            if let Some(list) = host.accessibility_tree().find_by_name("Conversations") {
                host.dispatch(&Event::Scroll {
                    pos: list.bounds.center(),
                    delta_y: 10000.,
                    delta_x: 0.,
                    modifiers: Modifiers::default(),
                });
                settle(host);
            }
            return;
        }
        "receipt" => {
            let _ = host.click_on("To");
            host.type_text("ferry@example.com");
            host.press_key(Key::Enter);
            host.click_on("Send")
        }
        "pdf-conflict" => {
            let _ = host.click_on("Field guide · Grace Hopper");
            settle(host);
            host.press_key(Key::End);
            host.type_text(" for children");
            host.click_on("Save")
        }
        "attachment-limit" => {
            let _ = host.click_on("Attach a file");
            settle(host);
            host.click_on("Panorama.jpg")
        }
        "spelling" => host.click_on("Try spelling"),
        "pdf-contents" => host.click_on("Document contents"),
        "pdf-notes" => host.click_on("Notes in this document"),
        "note-blocks" | "note-unsaved" => host.click_on("Append paragraph"),
        "me" | "private" | "photo" => match host.click_on("Your account") {
            // On a phone the way to it is the last place in the bar.
            Err(_) => {
                let _ = host.click_on("More");
                settle(host);
                host.click_on("Ada Lovelace")
            }
            done => done,
        },
        _ => return,
    };
    settle(host);
    if done.is_ok() && screen == "note-blocks" {
        host.type_text("/");
    }
    if screen == "note-unsaved" {
        host.type_text("Low water is at six");
        for _ in 0..3 {
            settle(host);
        }
    }
    if screen == "private" {
        let _ = host.click_on("Switch to Private");
    }
    if screen == "photo" {
        let _ = host.click_on("Change photo");
    }
    settle(host);
}

/// Lets everything that moves come to rest.
pub fn settle(host: &mut HeadlessHost<Root>) {
    host.layout();
    for _ in 0..40 {
        host.dispatch(&Event::Tick { dt_ms: 16. });
        host.layout();
    }
}
