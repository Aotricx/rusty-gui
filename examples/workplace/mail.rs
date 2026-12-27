//! Mail: folders, conversations, a reader, and writing with formatting.
use super::{
    chat::day_and_time,
    data::*,
    folders::{self, Naming},
    letter::{Letter, LinkForm},
    parts::*,
};
use rusty_gui::{prelude::*, richtext::ImageSyntax, widgets::recipient_tokens};

/// How long the mail server takes to say what is new.
const LOOK_MS: f32 = 900.;
#[path = "mail_job.rs"]
mod mail_job;
pub use mail_job::Jobs;

/// One message of the conversation that is read.
struct Shown {
    id: u64,
    head: Shared<MessageEnvelope>,
    letter: Letter,
    pictures: bool,
    files: Shared<AttachmentTray>,
    invitation: Option<Invitation>,
}
struct Invitation {
    event: Appointment,
    answer: Shared<SegmentedControl>,
    open: Shared<Button>,
}
struct Editor {
    status: Shared<Text>,
    warning: Slot,
    saving: f32,
    draft: Draft,
    attached: Vec<Attached>,
    from: Shared<PickList>,
    to: Shared<TagInput>,
    cc: Shared<TagInput>,
    subject: Shared<TextBox>,
    body: Shared<FormattedEditor>,
    files: Shared<AttachmentTray>,
    send: Shared<Button>,
    attach: Shared<IconButton>,
    picker: Option<super::attachments::Picker>,
    discard: Shared<IconButton>,
}
impl Editor {
    // Forwards and saved drafts can already have files from someone else.
    fn check_files(&self) {
        let problem = self
            .attached
            .iter()
            .enumerate()
            .find_map(|(i, file)| file.check(i).err());
        self.send.borrow_mut().set_disabled(problem.is_some());
        if let Some(why) = problem {
            put(&self.warning, Text::new(why).tone(Tone::Warning));
        } else {
            put(&self.warning, Space::fixed(0., 0.));
        }
    }
    fn draft(&self) -> Draft {
        let tags = |field: &Shared<TagInput>| -> Vec<String> {
            let field = field.borrow();
            let rest = Some(field.draft().trim().to_owned()).filter(|d| !d.is_empty());
            field.tags().map(String::from).chain(rest).collect()
        };
        let body = self.body.borrow().editor().markdown(ImageSyntax::Markdown);
        Draft {
            press: self.from.borrow().selected() == Some(1),
            to: tags(&self.to),
            cc: tags(&self.cc),
            subject: self.subject.borrow().value().trim().to_owned(),
            body: body.trim().to_owned(),
            files: self.attached.clone(),
            ..self.draft.clone()
        }
    }
}

// A draft is saved locally before the simulated service acknowledges the change.
impl Editor {
    fn autosave(&mut self, desk: &Desk, root: &mut Root, event: &Event) {
        if let Event::Tick { dt_ms } = event {
            if self.saving > 0. {
                self.saving -= dt_ms;
                if self.saving <= 0. {
                    self.status.borrow_mut().set_text("Saved");
                    root.repaint();
                } else {
                    root.request_tick();
                }
            }
            return;
        }
        if matches!(
            event,
            Event::PointerMove(_) | Event::Scroll { .. } | Event::Resize(_)
        ) {
            return;
        }
        let mut draft = self.draft();
        if draft != self.draft {
            draft.id = Some(desk.store.borrow_mut().save_draft(&draft));
            self.draft = draft;
            self.status.borrow_mut().set_text("Saving…");
            self.saving = 500.;
            root.request_tick();
            root.repaint();
        }
    }
}

const FERRY: &str = "ferry@example.com";

struct Receipt {
    check: Shared<Button>,
    retry: Shared<Button>,
    keep: Shared<Button>,
    warning: bool,
}

impl Receipt {
    fn new() -> Self {
        Self {
            check: main_button("Check again"),
            retry: shared(Button::new("Send again").with_variant(ButtonVariant::Secondary)),
            keep: shared(Button::new("Keep as draft").with_variant(ButtonVariant::Ghost)),
            warning: false,
        }
    }
    fn show(&self, desk: &Desk) {
        let actions = Grid::fitting(212.)
            .with_gap(space().s2)
            .push(self.check.clone())
            .push(self.retry.clone())
            .push(self.keep.clone());
        desk.ask(
            "receipt",
            Dialog::new("We don’t know whether this arrived")
                .with_description(
                    "The mail service did not confirm delivery. Your message is safe in Drafts.",
                )
                .with_size(DialogSize::Lg)
                .with_fitted_content(actions, Some(self.check.id())),
        );
    }
}

impl Mails {
    fn finish_writing(&mut self) {
        self.editor = None;
        self.read();
        self.columns.borrow_mut().show(1);
    }
    fn receipt(&mut self, root: &mut Root) {
        let Some(receipt) = &mut self.receipt else {
            return;
        };
        let check = if receipt.warning {
            let Some(answer) = root.take_answer("resend") else {
                return;
            };
            receipt.warning = false;
            if answer != DialogResult::Confirmed {
                receipt.show(&self.desk);
                return;
            }
            false
        } else if receipt.retry.borrow_mut().was_clicked() {
            receipt.warning = true;
            self.desk.ask(
                "resend",
                Dialog::new("Send another copy?")
                    .with_description(
                        "The first message may have arrived. The recipient could get two copies.",
                    )
                    .with_actions("Cancel", "Send another copy")
                    .with_danger(),
            );
            return;
        } else if receipt.keep.borrow_mut().was_clicked()
            || root.take_answer("receipt").is_some()
            || !root.is_dialog_open()
        {
            self.receipt = None;
            self.desk.close();
            self.finish_writing();
            self.desk.say("Kept in Drafts", None);
            return;
        } else if receipt.check.borrow_mut().was_clicked() {
            true
        } else {
            return;
        };
        if !self.desk.store.borrow().online {
            receipt.show(&self.desk);
            self.desk
                .trouble("No connection. Try again when you’re online.");
            return;
        }
        let Some(editor) = &self.editor else { return };
        let draft = editor.draft();
        let Some(index) = self.pending.iter().position(|d| d.id == draft.id) else {
            return;
        };
        let pending = self.pending.remove(index);
        self.receipt = None;
        self.desk.close();
        if check {
            // A receipt describes the original message. Never send the draft on a check.
            let mut data = self.desk.store.borrow_mut();
            if pending != draft {
                data.save_draft(&Draft { id: None, ..draft });
                self.desk
                    .say("Delivery confirmed. Changes kept in Drafts.", None);
            } else {
                self.desk.say("Delivery confirmed", None);
            }
            data.record_sent(&pending);
        } else {
            let undo = self.desk.store.borrow_mut().send_mail(&draft);
            self.desk.say("Mail sent", undo);
        }
        self.finish_writing();
    }
}

const READING_SIZES: [u16; 7] = [85, 100, 110, 125, 150, 175, 200];

enum Older {
    Idle,
    Loading(f32),
    Offline,
}

impl Data {
    fn fetch_older(&mut self) {
        let n = self.older_mail.len().min(18);
        self.mails.extend(self.older_mail.drain(..n));
        self.changed();
    }
}

pub struct Mails {
    older: Older,
    footer: Slot,
    pub jobs: Shared<Jobs>,
    pending: Vec<Draft>,
    receipt: Option<Receipt>,
    zoom: Shared<PickList>,
    zoom_slot: Slot,
    reading_theme: Option<Theme>,
    desk: Desk,
    /// Mails are dragged from the list onto the folders beside it.
    area: Shared<DragArea>,
    columns: Shared<PageColumns>,
    tree: Shared<NavigationTree>,
    /// The folders whose inner ones are hidden.
    folded: Vec<String>,
    new_folder: Shared<IconButton>,
    naming: Option<Naming>,
    link: Option<LinkForm>,
    write: Shared<IconButton>,
    search: Shared<TextBox>,
    query: String,
    /// All, or only what is unread, flagged or has files.
    filter: Shared<SegmentedControl>,
    list: Shared<ActionList>,
    /// The list, which a finger pulls down to look for new mail.
    pull: Shared<PullToRefresh<Shared<ActionList>>>,
    check: Shared<IconButton>,
    /// Until the server has answered.
    checking: Option<f32>,
    /// Mails whose pictures are shown this time only.
    seen_pictures: Vec<u64>,
    /// The search field, or what can be done with several mails while they are chosen.
    above: Slot,
    several: Shared<ActionStrip>,
    choosing: usize,
    /// The folders to move to, while somebody is asked, and what will go there.
    places: Option<(Shared<List>, Vec<u64>)>,
    empty_trash: Shared<Button>,
    nothing: Slot,
    order: Vec<Vec<u64>>,
    /// Conversations whose messages stand below them in the list.
    unfolded: Vec<u64>,
    /// The row to choose when the chosen one has gone by a key.
    next: Option<usize>,
    folder: &'static str,
    open: Option<u64>,
    reader: Slot,
    /// What is read, and the conversation it belongs to.
    letters: (Shared<Scrollable<Slot>>, Slot, Option<u64>),
    shown: Vec<Shown>,
    tools: Shared<ActionStrip>,
    editor: Option<Editor>,
}

impl Mails {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let tree = shared(NavigationTree::new([]));
        let write = shared(
            IconButton::new(IconName::Edit, "Write a mail").with_variant(IconButtonVariant::Ghost),
        );
        let search = shared(
            TextBox::new()
                .with_placeholder("Search")
                .with_label("Search in this folder")
                .with_leading_icon(IconName::Search),
        );
        let list = shared(
            List::new(vec![])
                .with_label("Conversations")
                .with_excerpts(true)
                .with_variant(ListVariant::Inset)
                .with_multiple(true)
                .with_letter_keys(true)
                .with_actions(),
        );
        let button = |icon, name: &str| {
            shared(IconButton::new(icon, name).with_variant(IconButtonVariant::Ghost))
        };
        let new_folder = button(IconName::Plus, "New folder");
        let check = button(IconName::Refresh, "Check for new mail");
        let filter = shared(
            SegmentedControl::new(FILTERS.map(|f| SegmentOption::new(f, f)).into())
                .with_label("Which conversations"),
        );
        let pull = shared(PullToRefresh::new(list.clone()));
        let above = slot(search.clone());
        let nothing = slot(Space::fixed(0., 0.));
        let reader = slot(Space::fill());
        let zoom = shared(
            PickList::new(READING_SIZES.map(|n| format!("{n}%")))
                .with_quiet(true)
                .with_label("Reading size"),
        );
        zoom.borrow_mut().set_selected(1);
        let zoom_slot = slot(Space::fixed(0., 0.));
        let tools = shared(ActionStrip::new());
        let operation = slot(Space::fixed(0., 0.));
        let footer = slot(Space::fixed(0., 0.));
        let conversations = Column::new()
            .with_gap(0.)
            .push_sized(padded(above.clone(), s.s3, s.s2), rest())
            .push_sized(padded(filter.clone(), s.s3, s.s1), rest())
            .push_sized(operation.clone(), rest())
            .push_sized(nothing.clone(), rest())
            .push_sized(pull.clone(), Sizing::fill())
            .push_sized(footer.clone(), rest());
        let above_list = Row::new()
            .with_gap(s.s1)
            .push(check.clone())
            .push(write.clone());
        let folders = padded(tree.clone(), s.s2, s.s2);
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Mail", folders)
                        .with_width(190., 220., 320.)
                        .with_tools(new_folder.clone()),
                )
                .column(
                    PageColumn::new("Inbox", conversations)
                        .with_width(300., 380., 560.)
                        .with_tools(above_list),
                )
                .column(
                    PageColumn::new("", reader.clone())
                        .with_tools(zoom_slot.clone())
                        .with_width(440., 620., 2_000.),
                ),
        );
        columns.borrow_mut().show(1);
        let (rows, beside) = (list.clone(), columns.clone());
        let source = move |at| {
            // On a phone the folders are on another page, and a finger only scrolls.
            if beside.borrow().visible().start > 0 {
                return vec![];
            }
            rows.borrow().ids_at(at)
        };
        let folders = tree.clone();
        let area = shared(DragArea::new(columns.clone(), source, move || {
            let mut places = folders.borrow().drag_targets();
            places.retain(|p| takes_mail(p.key()));
            places
        }));
        let mails = Self {
            jobs: std::rc::Rc::new(std::cell::RefCell::new(Jobs::new(operation))),
            pending: vec![],
            receipt: None,
            area: area.clone(),
            columns: columns.clone(),
            tree,
            folded: vec![],
            new_folder,
            naming: None,
            link: None,
            write,
            search,
            query: String::new(),
            filter,
            list,
            pull,
            check,
            checking: None,
            older: Older::Idle,
            footer,
            seen_pictures: vec![],
            above,
            several: shared(ActionStrip::new()),
            choosing: 0,
            places: None,
            empty_trash: shared(Button::new("Empty the trash")),
            nothing,
            order: vec![],
            unfolded: vec![],
            next: None,
            folder: "inbox",
            open: None,
            zoom,
            zoom_slot,
            reading_theme: None,
            reader,
            letters: letters(),
            shown: vec![],
            tools,
            editor: None,
            desk,
        };
        (mails, area)
    }

    /// A conversation of `count` messages in the list, told by its newest, or one message.
    fn row(&self, data: &Data, mail: &Mail, id: String, count: usize) -> ListRowItem {
        let outgoing = matches!(self.folder, "sent" | "drafts");
        let mut who = if outgoing {
            match mail.to.first() {
                Some(to) => format!("To {to}"),
                None => "Nobody yet".into(),
            }
        } else {
            mail.from.0.clone()
        };
        if count > 1 {
            who = format!("{who} ({count})");
        }
        let subject = if mail.subject.is_empty() {
            "No subject"
        } else {
            &mail.subject
        };
        let row = ListRowItem::new(id, who)
            .with_description(format!("{subject}\n{}", mail.excerpt()))
            .with_meta(mail.at.short());
        let copies = data.other_draft.as_ref().is_some_and(|m| m.id == mail.id);
        if self.folder == "drafts" && copies {
            row.with_badge("Two copies")
        } else if mail.invites.is_some() {
            row.with_badge("RSVP")
        } else if mail.replied {
            row.with_badge("Answered")
        } else {
            row
        }
    }
    // Ends the borrow, so that what follows may change the tree.
    fn chosen_folder(&self) -> Option<NavigationEvent> {
        self.tree.borrow_mut().take_event()
    }
    fn choose_folder(&mut self, id: &str) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        let Some(folder) = data.folders.iter().find(|f| f.id == id) else {
            return;
        };
        self.folder = folder.id;
        self.columns.borrow_mut().set_title(1, &folder.name);
        self.search.borrow_mut().set_value("");
        self.tree.borrow_mut().select(id);
        data.changed();
    }
    /// Carries out a command of a folder.
    fn arrange(&mut self, key: &str, action: &str) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        let Some(folder) = data.folders.iter().find(|f| f.id == key).cloned() else {
            return;
        };
        let inside = |data: &Data| -> Vec<u64> {
            let all = data.mails.iter().filter(|m| m.folder == folder.id);
            all.map(|m| m.id).collect()
        };
        match action {
            "new" => self.naming = Some(Naming::new_folder(&self.desk, Some(&folder))),
            "rename" => self.naming = Some(Naming::rename(&self.desk, &folder)),
            "read" => {
                let ids = inside(&data);
                data.mark_mail(&ids, false);
            }
            "empty" if folder.kind == FolderKind::Trash => {
                let undo = data.empty_trash();
                self.desk.say("The trash is empty", undo);
            }
            "empty" => {
                let ids = inside(&data);
                let undo = data.move_mail(&ids, "trash");
                self.desk.say("Moved to the trash", undo);
            }
            "delete" => {
                let undo = data.delete_mail_folder(folder.id);
                let words = format!("{} deleted. Its mails are in the trash", folder.name);
                self.desk.say(words, undo);
            }
            _ => {}
        }
        let gone = |id| data.mail(id).is_none_or(|m| m.folder != self.folder);
        if matches!(action, "empty" | "delete") && self.open.is_some_and(gone) {
            drop(data);
            self.open = None;
            self.read();
        }
    }
    /// Asks the server for new mail, after a pull at the list or the button above it.
    fn look_for_mail(&mut self, root: &mut Root, event: &Event) {
        let pulled = self.pull.borrow_mut().take_request();
        if self.check.borrow_mut().was_clicked() || pulled {
            let online = self.desk.store.borrow().online;
            if online {
                self.checking.get_or_insert(LOOK_MS);
            } else {
                self.desk
                    .trouble("No connection. Look again when you’re online.");
            }
            self.pull.borrow_mut().show_refreshing(online);
            root.request_tick();
        }
        let (Some(left), Event::Tick { dt_ms }) = (&mut self.checking, event) else {
            return;
        };
        *left -= dt_ms;
        if *left > 0. {
            return;
        }
        self.checking = None;
        self.pull.borrow_mut().show_refreshing(false);
        root.request_tick();
        let mut data = self.desk.store.borrow_mut();
        let new = data.fetch_mail().and_then(|id| data.mail(id));
        self.desk.say(
            match new {
                Some(mail) => format!("New mail from {}: {}", mail.from.0, mail.subject),
                None => "No new mail".into(),
            },
            None,
        );
    }
    fn unfiltered_inbox(&self, data: &Data) -> bool {
        self.folder == "inbox"
            && self.query.is_empty()
            && self.filter.borrow().selected().unwrap_or("All") == "All"
            && !data.is_starting()
    }
    fn more_inbox_mail(&self, data: &Data) -> bool {
        self.unfiltered_inbox(data) && !data.older_mail.is_empty()
    }
    /// The count and loading message share one line so the last conversation
    /// stays visible while the next page arrives.
    fn inbox_count(&self, data: &Data) {
        if !self.unfiltered_inbox(data) || self.order.is_empty() {
            put(&self.footer, Space::fixed(0., 0.));
            return;
        }
        let label = match self.older {
            Older::Offline => "Go online for older mail".to_owned(),
            Older::Loading(_) => "Loading older mail…".to_owned(),
            Older::Idle => {
                let n = self.order.len();
                let noun = if n == 1 {
                    "conversation"
                } else {
                    "conversations"
                };
                format!(
                    "{} {noun} · {} unread",
                    super::usage::count(n as u64),
                    super::usage::count(data.unread_in("inbox") as u64)
                )
            }
        };
        put(
            &self.footer,
            padded(Text::new(label).tone(Tone::Neutral), space().s3, space().s2),
        );
    }
    fn older_mail(&mut self, root: &mut Root, event: &Event) {
        let mut data = self.desk.store.borrow_mut();
        let more =
            self.more_inbox_mail(&data) && (self.order.is_empty() || self.list.borrow().at_end());
        if !more {
            if matches!(self.older, Older::Idle) {
                return;
            }
            self.older = Older::Idle;
        } else if !data.online {
            if matches!(self.older, Older::Offline) {
                return;
            }
            self.older = Older::Offline;
        } else if let Older::Loading(left) = &mut self.older {
            if let Event::Tick { dt_ms } = event {
                *left -= dt_ms;
            }
            if *left > 0. {
                root.request_tick();
                return;
            }
            self.older = Older::Idle;
            data.fetch_older();
        } else {
            self.older = Older::Loading(LOOK_MS);
            root.request_tick();
        }
        self.inbox_count(&data);
        root.repaint();
    }
    fn loads_pictures(&self, data: &Data, mail: &Mail) -> bool {
        data.settings.remote_pictures
            || data.settings.pictures_from.contains(&mail.from.1)
            || self.seen_pictures.contains(&mail.id)
    }
    fn load_pictures(&mut self, id: u64, always: bool) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        let Some((name, address)) = data.mail(id).map(|m| m.from.clone()) else {
            return;
        };
        if always {
            data.settings.pictures_from.push(address.clone());
            let undo = data.undoable(move |data| {
                data.settings.pictures_from.retain(|a| *a != address);
            });
            let words = format!("Pictures from {name} are loaded from now on");
            self.desk.say(words, Some(undo));
        } else {
            self.seen_pictures.push(id);
            data.changed();
        }
    }
    /// The messages a command on a row is for.
    fn thread(&self, id: &str) -> Vec<u64> {
        if let Some(one) = id.strip_prefix(ONE) {
            return one.parse().into_iter().collect();
        }
        let first = id.parse().ok();
        let mut all = self.order.iter();
        all.find(|t| t.first().copied() == first)
            .cloned()
            .unwrap_or_default()
    }
    fn act(&mut self, ids: &[u64], action: &str) {
        let store = self.desk.store.clone();
        let Some(&id) = ids.first() else { return };
        let to = match action {
            "archive" => "archive",
            "delete" => "trash",
            "junk" => "junk",
            "inbox" => "inbox",
            "flag" => {
                let flagged = store.borrow().mail(id).is_some_and(|m| m.flagged);
                store.borrow_mut().flag_mail(ids, !flagged);
                return;
            }
            "unread" => {
                let unread = store.borrow().mail(id).is_some_and(|m| m.unread);
                store.borrow_mut().mark_mail(ids, !unread);
                return;
            }
            "reply" | "all" | "forward" => return self.answer(id, action),
            "move" => return self.ask_where(ids.to_vec()),
            "none" => return self.list.borrow_mut().clear_selection(),
            _ => return,
        };
        self.carry(ids, to);
    }
    /// Moves mails into a folder, and says so with a way back.
    fn carry(&mut self, ids: &[u64], to: &str) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        let Some((to, name)) = (data.folders.iter())
            .find(|f| f.id == to)
            .map(|f| (f.id, f.name.clone()))
        else {
            return;
        };
        if ids.is_empty() {
            return;
        }
        if ids.len() > 1 {
            if !self.jobs.borrow_mut().start(&data, ids, to, &name) {
                self.desk
                    .trouble("Finish or dismiss the current move first.");
                return;
            }
        } else {
            let undo = data.move_mail(ids, to);
            let what = if to == "archive" {
                "Archived".to_owned()
            } else {
                format!("Moved to {name}")
            };
            self.desk.say(what, undo);
        }
        drop(data);
        self.list.borrow_mut().clear_selection();
        if self.open.is_some_and(|open| ids.contains(&open)) {
            self.open = None;
            self.read();
            self.columns.borrow_mut().show(1);
        }
    }
    /// The messages of all chosen conversations, and single ones of others.
    fn chosen(&self) -> Vec<u64> {
        let list = self.list.borrow();
        let mut ids = vec![];
        for id in list.selected_ids().iter().flat_map(|id| self.thread(id)) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }
    /// The message chosen by itself, below its conversation.
    fn single(&self) -> Option<u64> {
        let list = self.list.borrow();
        match list.selected_ids()[..] {
            [id] => id.strip_prefix(ONE)?.parse().ok(),
            _ => None,
        }
    }
    /// An answer goes to the message chosen by itself, or to the newest of the conversation.
    fn answered(&self) -> Option<u64> {
        let newest = self.open.and(self.shown.first().map(|m| m.id));
        self.single().or(newest)
    }
    /// The messages of the open conversation that lie in this folder.
    fn open_here(&self) -> Vec<u64> {
        let data = self.desk.store.borrow();
        let all = self.open.map_or(vec![], |id| data.conversation(id));
        let here = all.iter().filter(|m| m.folder == self.folder);
        here.map(|m| m.id).collect()
    }
    /// The keys of a mail program. Without Ctrl or Command only what nothing else took.
    fn keys(&mut self, root: &Root, event: &Event) {
        let Event::KeyDown { key, modifiers, .. } = *event else {
            return;
        };
        if root.is_dialog_open() || self.editor.is_some() {
            return;
        }
        if modifiers == Modifiers::default() || modifiers == SHIFT {
            if root.was_taken() {
                return;
            }
            match (key, modifiers.shift) {
                (Key::Character(' ') | Key::PageDown, false) => return self.turn(1.),
                (Key::Character(' '), true) | (Key::PageUp, false) => return self.turn(-1.),
                _ => {}
            }
        }
        let Some(action) = command(key, modifiers) else {
            return;
        };
        if action == "write" {
            return self.compose(Draft::default());
        }
        let mut ids = self.chosen();
        if ids.is_empty() {
            ids = self.open_here();
        }
        let answers = matches!(action, "reply" | "all" | "forward");
        if answers && (self.choosing > 0 || self.folder == "drafts") {
            return;
        }
        let to = match action {
            "delete" => "trash",
            "junk" if self.folder == "junk" => "inbox",
            other => other,
        };
        if to == self.folder {
            return;
        }
        if matches!(to, "archive" | "trash" | "junk" | "inbox") {
            self.next = self.list.borrow().selected_index();
            return self.carry(&ids, to);
        }
        if answers {
            ids = self
                .answered()
                .or(ids.first().copied())
                .into_iter()
                .collect();
        }
        self.act(&ids, action);
    }
    /// Turns the page of what is read. The last lines stay in sight.
    fn turn(&self, way: f32) {
        self.letters.0.borrow_mut().scroll_pages(0.88 * way);
    }
    /// Asks for the folder. The pointer can also drag, which nobody can with a finger or by keys.
    fn ask_where(&mut self, ids: Vec<u64>) {
        let data = self.desk.store.borrow();
        let rows = data.folders.iter().filter(|f| takes_mail(f.id));
        let rows = rows.map(|f| {
            let row = ListRowItem::new(f.id, &f.name);
            match f
                .parent
                .and_then(|p| data.folders.iter().find(|q| q.id == p))
            {
                Some(parent) => row.with_description(format!("In {}", parent.name)),
                None => row,
            }
        });
        let list = shared(
            List::new(rows.collect())
                .with_label("Folders")
                .with_variant(ListVariant::Plain),
        );
        let first = list.borrow().id();
        let title = match ids.len() {
            1 => "Move to".to_owned(),
            n => format!("Move {n} messages to"),
        };
        let dialog = Dialog::new(title).with_content(list.clone(), Some(first));
        self.desk.ask("move", dialog);
        drop(data);
        self.places = Some((list, ids));
    }
    /// The commands for several mails stand where the search was, while several are chosen.
    fn show_several(&mut self) {
        let list = self.list.borrow();
        let count = if list.is_choosing() {
            list.selected_ids().len()
        } else {
            0
        };
        drop(list);
        if count == self.choosing {
            return;
        }
        if count == 0 {
            put(&self.above, self.search.clone());
        } else {
            let place = match self.folder {
                "inbox" => ("archive", "Archive", IconName::Archive),
                _ => ("inbox", "Move to the inbox", IconName::Inbox),
            };
            *self.several.borrow_mut() = ActionStrip::new()
                .action(place.0, place.1, Some(place.2), false)
                .action("delete", "Delete", Some(IconName::Trash), false)
                .action("move", "Move to a folder", Some(IconName::Folder), false)
                .action(
                    "unread",
                    "Mark as read or unread",
                    Some(IconName::Mail),
                    false,
                )
                .action("none", "Choose none", Some(IconName::Close), false);
            let words = Text::new(format!("{count} chosen")).weight(FontWeight::SemiBold);
            let bar = Row::new()
                .with_gap(space().s2)
                .push(words)
                .push_sized(self.several.clone(), rest());
            put(&self.above, bar);
        }
        self.choosing = count;
    }
    fn answer(&mut self, id: u64, how: &str) {
        let data = self.desk.store.borrow();
        let Some(mail) = data.mail(id) else { return };
        let mine = |address: &str| address == data.me().mail || address == PRESS;
        let outgoing = mine(&mail.from.1);
        let subject = |start: &str| {
            if mail.subject.starts_with(start) {
                mail.subject.clone()
            } else {
                format!("{start} {}", mail.subject)
            }
        };
        let others = mail.to.iter().chain(&mail.cc);
        let others = others.filter(|a| {
            !mine(a) && **a != mail.from.1 && !(outgoing && Some(*a) == mail.to.first())
        });
        let draft = match how {
            "forward" => Draft {
                subject: subject("Fwd:"),
                body: format!(
                    "\n\n> {} wrote:\n> {}",
                    mail.from.0,
                    mail.body.replace('\n', "\n> ")
                ),
                files: mail.files.clone(),
                ..Draft::default()
            },
            _ => Draft {
                answers: Some(id),
                press: mail.from.1 == PRESS
                    || !outgoing && mail.to.iter().chain(&mail.cc).any(|a| a == PRESS),
                to: vec![if outgoing {
                    mail.to.first().cloned().unwrap_or_default()
                } else {
                    mail.from.1.clone()
                }],
                cc: if how == "all" {
                    others.cloned().collect()
                } else {
                    vec![]
                },
                subject: subject("Re:"),
                ..Draft::default()
            },
        };
        drop(data);
        self.compose(draft);
    }
    fn compose(&mut self, draft: Draft) {
        let s = space();
        let data = self.desk.store.borrow();
        let known: Vec<_> = data.people.iter().skip(1).map(|p| p.mail).collect();
        let field = |tags: &[String], label: &str| {
            shared(
                TagInput::new(tags.iter().cloned())
                    .with_label(label)
                    .with_suggestions(known.clone())
                    .with_tokenizer(recipient_tokens)
                    .with_check(|address| {
                        let address = address
                            .rsplit_once('<')
                            .and_then(|(_, end)| end.strip_suffix('>'))
                            .unwrap_or(address);
                        address.split_once('@').is_some_and(|(name, domain)| {
                            !name.is_empty()
                                && !domain.is_empty()
                                && !domain.contains('@')
                                && !address.contains(char::is_whitespace)
                        })
                    }),
            )
        };
        let editor = RichTextEditor::new()
            .with_placeholder("Write your message")
            .with_markdown(&draft.body);
        let bar = FormatBar::new([
            FormatCommand::Toggle(rusty_gui::richtext::Mark::Bold),
            FormatCommand::Toggle(rusty_gui::richtext::Mark::Italic),
            FormatCommand::Toggle(rusty_gui::richtext::Mark::Strike),
            FormatCommand::Link,
            FormatCommand::Block(rusty_gui::richtext::BlockKind::Bullet),
            FormatCommand::Block(rusty_gui::richtext::BlockKind::Quote),
            FormatCommand::Undo,
            FormatCommand::Redo,
        ]);
        let mut from = PickList::new([data.me().mail, PRESS]).with_label("From");
        from.set_selected(usize::from(draft.press));
        let new = Editor {
            warning: slot(Space::fixed(0., 0.)),
            status: shared(
                Text::new(if draft.id.is_some() { "Saved" } else { "" }).tone(Tone::Neutral),
            ),
            saving: 0.,
            from: shared(from),
            to: field(&draft.to, "To"),
            cc: field(&draft.cc, "Copy to"),
            subject: shared(TextBox::new().with_value(&draft.subject)),
            body: shared(bar.with_editor(editor)),
            files: shared(AttachmentTray::new(attachments(&draft.files, true))),
            send: main_button("Send"),
            picker: None,
            attach: shared(IconButton::new(IconName::Attachment, "Attach a file")),
            discard: shared(IconButton::new(IconName::Trash, "Throw this draft away")),
            attached: draft.files.clone(),
            draft,
        };
        drop(data);
        new.check_files();
        let title = if new.draft.answers.is_some() {
            "Your answer"
        } else {
            "New mail"
        };
        let form = Column::new()
            .with_gap(s.s3)
            .push(FormRow::new("From", new.from.clone()).with_label_above())
            .push(FormRow::new("To", new.to.clone()).with_label_above())
            .push(FormRow::new("Copy to", new.cc.clone()).with_label_above())
            .push(FormRow::new("Subject", new.subject.clone()).with_label_above())
            .push_sized(new.files.clone(), rest())
            .push_sized(new.body.clone(), Sizing::fill());
        // Scroll the margins with the fields, leaving room for their keyboard rings.
        let actions = Row::new()
            .with_gap(s.s2)
            .push(new.send.clone())
            .push_sized(Row::new().push(new.attach.clone()), rest())
            .push(new.discard.clone());
        // The state has a line of its own, so that large text leaves the buttons their room.
        let actions = Column::new()
            .with_gap(s.s2)
            .push_sized(
                Column::new()
                    .with_gap(0.)
                    .push_sized(new.warning.clone(), rest())
                    .push(new.status.clone()),
                rest(),
            )
            .push_sized(actions, rest());
        let form = Column::new()
            .with_gap(0.)
            .push_sized(Scrollable::new(page(form, 860.)), Sizing::fill())
            .push_sized(
                page(actions, 860.).with_padding(Insets {
                    top: 0.,
                    ..Insets::symmetric(s.s5, s.s4)
                }),
                rest(),
            );
        put(&self.zoom_slot, Space::fixed(0., 0.));
        put(&self.reader, form);
        self.shown.clear();
        let mut columns = self.columns.borrow_mut();
        columns.set_title(2, title);
        columns.show(2);
        drop(columns);
        self.editor = Some(new);
    }
    /// What was written is kept when a person goes somewhere else.
    fn keep_draft(&mut self) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        let draft = editor.draft();
        if draft != editor.draft {
            self.desk.store.borrow_mut().save_draft(&draft);
            self.desk.say("Saved as a draft", None);
        }
    }
    fn read(&mut self) {
        let s = space();
        self.shown.clear();
        let store = self.desk.store.clone();
        let data = store.borrow();
        let Some(id) = self.open else {
            let words = EmptyState::new("Nothing chosen", "Choose a conversation to read it here.");
            put(&self.zoom_slot, Space::fixed(0., 0.));
            put(&self.reader, words);
            self.columns.borrow_mut().set_title(2, "");
            return;
        };
        let all = data.conversation(id);
        let Some(last) = all.last() else { return };
        *self.tools.borrow_mut() = ActionStrip::new()
            .action("reply", "Reply", Some(IconName::Reply), false)
            .action("all", "Reply to all", Some(IconName::ReplyAll), false)
            .action("forward", "Forward", Some(IconName::Forward), false)
            .action("archive", "Archive", Some(IconName::Archive), false)
            .action("delete", "Delete", Some(IconName::Trash), false)
            .action("move", "Move to a folder", Some(IconName::Folder), false);
        self.columns.borrow_mut().set_title(2, &last.subject);
        put(
            &self.zoom_slot,
            Container::new(self.zoom.clone()).with_max_width(s.s8 * 3.),
        );
        let mut page_of = Column::new().with_gap(s.s6);
        for (i, mail) in all.iter().rev().enumerate() {
            let pictures = self.loads_pictures(&data, mail);
            let (letter, body) = Letter::new(
                mail,
                pictures,
                &data.picture_cache,
                self.reading_theme.as_ref(),
            );
            let mut fields = vec![DeliveryField::new("To", mail.to.iter())];
            if !mail.cc.is_empty() {
                fields.push(DeliveryField::new("Copy to", mail.cc.iter()));
            }
            let head = MessageEnvelope::new(mail.id.to_string(), &mail.from.0, &mail.subject)
                .with_avatar(data.face(&mail.from.0))
                .with_origin(&mail.from.1)
                .with_timestamp(day_and_time(mail.at))
                .with_subject_visible(false)
                .with_fields(fields);
            let event = mail.invites.and_then(|e| data.event(e));
            let shown = Shown {
                id: mail.id,
                head: shared(head),
                letter,
                pictures,
                files: shared(AttachmentTray::new(attachments(&mail.files, false))),
                invitation: event.map(|e| {
                    let choices = [("yes", "Yes"), ("maybe", "Maybe"), ("no", "No")];
                    let choices = choices.map(|(id, name)| SegmentOption::new(id, name));
                    let mut control = SegmentedControl::new(choices.to_vec())
                        .with_label("Your answer")
                        .without_selection();
                    if let Some(answer) = answer_key(e.answer) {
                        control = control.with_selected(answer);
                    }
                    Invitation {
                        event: e.clone(),
                        answer: shared(control),
                        open: shared(
                            Button::new("Open in Calendar").with_variant(ButtonVariant::Secondary),
                        ),
                    }
                }),
            };
            if i > 0 {
                page_of = page_of.push(Rule::horizontal());
            }
            let mut one = Column::new().with_gap(s.s3).push(shown.head.clone());
            if let Some(invite) = &shown.invitation {
                one = one.push(invitation(invite));
            }
            one = one.push_sized(body, rest());
            if !mail.files.is_empty() {
                one = one.push_sized(shown.files.clone(), rest());
            }
            page_of = page_of.push(one);
            self.shown.push(shown);
        }
        let below = padded(self.tools.clone(), s.s4, s.s2);
        // What changes in the same conversation leaves it where it was scrolled to.
        if self.letters.2 != Some(last.thread) {
            self.letters = letters();
            self.letters.2 = Some(last.thread);
        }
        put(&self.letters.1, page(page_of, 760.));
        let view = Column::new()
            .with_gap(0.)
            .push_sized(self.letters.0.clone(), Sizing::fill())
            .push(Rule::horizontal())
            .push_sized(below, rest());
        put(&self.reader, view);
    }
    fn open_mail(&mut self, id: u64) {
        self.keep_draft();
        let store = self.desk.store.clone();
        let mail = store.borrow().mail(id).cloned();
        let Some(mail) = mail else { return };
        if mail.folder == "drafts" {
            self.open = None;
            if store
                .borrow()
                .other_draft
                .as_ref()
                .is_some_and(|m| m.id == id)
            {
                self.desk.go(Target::Page("drafts", id));
                return;
            }
            return self.compose(Draft {
                id: Some(mail.id),
                press: mail.from.1 == PRESS,
                answers: mail.answers,
                to: mail.to,
                cc: mail.cc,
                subject: mail.subject,
                body: mail.body,
                files: mail.files,
            });
        }
        if mail.folder != self.folder && !self.order.iter().any(|t| t.contains(&id)) {
            self.choose_folder(mail.folder);
            self.refresh();
        }
        self.open = Some(id);
        let thread: Vec<_> = {
            let data = store.borrow();
            data.conversation(id).iter().map(|m| m.id).collect()
        };
        self.read();
        store.borrow_mut().mark_mail(&thread, false);
        self.columns.borrow_mut().show(2);
        let row = self.order.iter().find(|t| t.contains(&id)).map(|t| {
            let first = t.first().copied().unwrap_or(id);
            if first != id && self.unfolded.contains(&mail.thread) {
                format!("{ONE}{id}")
            } else {
                first.to_string()
            }
        });
        self.list.borrow_mut().set_selected_id(row.as_deref());
        // An older message of the conversation stands further down.
        if let Some(shown) = self.shown.iter().skip(1).find(|m| m.id == id) {
            let head = shown.head.borrow().id();
            self.letters.0.borrow_mut().scroll_to_widget(head);
        }
    }
}

/// Begins the row of a single message, below its conversation.
const ONE: &str = "one-";
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};

fn letters() -> (Shared<Scrollable<Slot>>, Slot, Option<u64>) {
    let inside = slot(Space::fill());
    (shared(Scrollable::new(inside.clone())), inside, None)
}
/// What a key does with the chosen or open conversation.
pub(super) fn command(key: Key, m: Modifiers) -> Option<&'static str> {
    let Key::Character(c) = key else {
        let delete = matches!(key, Key::Delete | Key::Backspace) && m == Modifiers::default();
        return delete.then_some("delete");
    };
    let c = c.to_ascii_lowercase();
    // On a Mac Option writes other letters.
    let archive = if cfg!(target_os = "macos") {
        m.ctrl && m.meta && !m.alt
    } else {
        m.ctrl && m.alt && !m.meta
    };
    if archive {
        return (c == 'a' && !m.shift).then_some("archive");
    }
    if !m.primary() || m.alt || m.ctrl && m.meta {
        return None;
    }
    Some(match (c, m.shift) {
        ('n', false) => "write",
        ('r', false) => "reply",
        ('r', true) => "all",
        ('f', true) => "forward",
        ('u', true) => "unread",
        ('l', true) => "flag",
        ('j', true) => "junk",
        _ => return None,
    })
}
/// The same keys for the list of shortcuts.
pub fn shortcuts() -> Vec<(&'static str, String)> {
    let archive = if cfg!(target_os = "macos") {
        "⌃⌘A"
    } else {
        "Ctrl+Alt+A"
    };
    vec![
        ("New mail, in Mail", keys(false, "N")),
        ("Reply", keys(false, "R")),
        ("Reply to all", keys(true, "R")),
        ("Forward", keys(true, "F")),
        ("Mark as read or unread", keys(true, "U")),
        ("Flag a mail", keys(true, "L")),
        ("Mark as junk", keys(true, "J")),
        ("Archive a mail", archive.into()),
        ("Delete a mail", "Delete".into()),
        ("Show the messages of a conversation", "Right".into()),
        ("Next mail", "J".into()),
        ("Previous mail", "K".into()),
        ("Read on", "Space".into()),
        ("Read back", "Shift+Space".into()),
    ]
}

const FILTERS: [&str; 4] = ["All", "Unread", "Flagged", "With files"];

/// Nobody moves a mail to the drafts or among those that were sent.
fn takes_mail(folder: &str) -> bool {
    !matches!(folder, "drafts" | "sent")
}
fn attachments(files: &[Attached], own: bool) -> Vec<AttachmentItem> {
    let actions = if own {
        [AttachmentAction::Preview, AttachmentAction::Remove]
    } else {
        [AttachmentAction::Preview, AttachmentAction::Save]
    };
    files
        .iter()
        .map(|f| {
            AttachmentItem::new(&f.name, &f.name)
                .with_size(f.bytes)
                .with_actions(actions)
        })
        .collect()
}
pub fn answer_key(answer: Answer) -> Option<&'static str> {
    match answer {
        Answer::None => None,
        Answer::Yes => Some("yes"),
        Answer::Maybe => Some("maybe"),
        Answer::No => Some("no"),
    }
}
pub fn answer_of(key: Option<&str>) -> Answer {
    match key {
        Some("yes") => Answer::Yes,
        Some("maybe") => Answer::Maybe,
        Some("no") => Answer::No,
        _ => Answer::None,
    }
}
fn invitation(invite: &Invitation) -> impl Widget + 'static {
    let event = &invite.event;
    let s = space();
    let when = format!("{}, {}", day_name(event.from.day()), event.hours());
    let words = Column::new()
        .with_gap(s.s1)
        .push(Text::new(&event.title).weight(FontWeight::SemiBold))
        .push(Text::new(format!("{when}, {}", event.place)).tone(Tone::Neutral));
    WrapRow::new()
        .with_gap(s.s3)
        .push(Icon::new(IconName::Calendar))
        .push(words)
        .push(invite.answer.clone())
        .push(invite.open.clone())
}

impl Screen for Mails {
    fn react(&mut self, root: &mut Root, event: &Event) {
        if self.receipt.is_some() {
            self.receipt(root);
            return;
        }
        let changed = self.zoom.borrow_mut().take_changed().is_some();
        let percent = READING_SIZES[self.zoom.borrow().selected().unwrap_or(1)];
        if changed || percent != 100 {
            let theme = root
                .theme()
                .filter(|_| percent != 100)
                .map(|theme| theme.clone().with_text_scale(f32::from(percent) / 100.));
            if self.reading_theme != theme {
                self.reading_theme = theme;
                if self.editor.is_none() {
                    self.read();
                    root.repaint();
                }
            }
        }
        let back = self.columns.borrow_mut().take_change();
        if back.is_some() && self.editor.is_some() {
            self.keep_draft();
            self.read();
        }
        self.show_several();
        let command = self.several.borrow_mut().take_action();
        if let Some(action) = command {
            self.act(&self.chosen(), &action);
            self.show_several();
        }
        let dropped = self.area.borrow_mut().take_move();
        if let Some((rows, folder)) = dropped {
            let ids: Vec<_> = rows.iter().flat_map(|id| self.thread(id)).collect();
            self.carry(&ids, &folder);
        }
        let rested_on = self.area.borrow_mut().take_open();
        if let Some(folder) = rested_on {
            self.folded.retain(|f| *f != folder);
            self.desk.store.borrow_mut().changed();
        }
        if let Some((list, ids)) = self.places.take() {
            let chosen = list.borrow_mut().was_activated();
            let rows = list.borrow();
            let to = rows.selected_ids().first().map(|id| (*id).to_owned());
            drop(rows);
            if let Some(to) = to.filter(|_| chosen) {
                root.close_dialog();
                self.carry(&ids, &to);
            } else if root.take_answer("move").is_none() {
                self.places = Some((list, ids));
            }
        }
        if self.empty_trash.borrow_mut().was_clicked() {
            self.arrange("trash", "empty");
        }
        if self.new_folder.borrow_mut().was_clicked() {
            self.naming = Some(Naming::new_folder(&self.desk, None));
        }
        Naming::react(&mut self.naming, root, &self.desk);
        LinkForm::react(&mut self.link, root);
        self.look_for_mail(root, event);
        self.older_mail(root, event);
        if self.filter.borrow_mut().take_changed() {
            self.refresh();
        }
        while let Some(event) = self.chosen_folder() {
            match event {
                NavigationEvent::Open { destination, .. } => {
                    self.keep_draft();
                    self.open = None;
                    self.read();
                    self.choose_folder(&destination);
                    self.columns.borrow_mut().show(1);
                }
                NavigationEvent::Toggle(folder, open) => {
                    self.folded.retain(|f| *f != folder);
                    if !open {
                        self.folded.push(folder);
                    }
                    self.desk.store.borrow_mut().changed();
                }
                NavigationEvent::Command { key, action } => self.arrange(&key, &action),
                NavigationEvent::Menu(_) => {}
            }
        }
        if self.write.borrow_mut().was_clicked() {
            self.keep_draft();
            self.compose(Draft::default());
        }
        if self.search.borrow().value() != self.query {
            self.query = self.search.borrow().value().to_owned();
            self.refresh();
        }
        if self.list.borrow_mut().was_activated() {
            let row = self
                .list
                .borrow()
                .selected_ids()
                .first()
                .map(|id| self.thread(id));
            if let Some(&id) = row.as_ref().and_then(|ids| ids.first()) {
                match event {
                    Event::KeyDown {
                        key: Key::Character(' '),
                        modifiers,
                        ..
                    } if self.open == Some(id) => {
                        self.turn(if *modifiers == SHIFT { -1. } else { 1. });
                    }
                    _ => self.open_mail(id),
                }
            }
        }
        let toggled = self.list.borrow_mut().take_toggle();
        if let Some((row, open)) = toggled {
            let first = self.thread(&row).first().copied();
            let thread = first.and_then(|id| Some(self.desk.store.borrow().mail(id)?.thread));
            if let Some(thread) = thread {
                self.unfolded.retain(|t| *t != thread);
                if open {
                    self.unfolded.push(thread);
                }
                self.refresh();
            }
        }
        self.keys(root, event);
        let command = self.list.borrow_mut().take_row_action();
        if let Some((row, action)) = command {
            let ids = self.thread(&row);
            self.act(&ids, &action);
        }
        let command = self.tools.borrow_mut().take_action();
        if let (Some(action), Some(open)) = (command, self.open) {
            let ids = match action.as_str() {
                "reply" | "all" | "forward" => vec![self.answered().unwrap_or(open)],
                _ => self
                    .single()
                    .map_or_else(|| self.open_here(), |id| vec![id]),
            };
            self.act(&ids, &action);
        }
        for shown in &self.shown {
            while shown.head.borrow_mut().take_event().is_some() {}
            for words in &shown.letter.words {
                if let Some(link) = words.borrow_mut().take_activated_link() {
                    self.desk.say(format!("Opens {link} in the browser"), None);
                }
            }
            if let Some(event) = shown.files.borrow_mut().take_event() {
                let files = self
                    .desk
                    .store
                    .borrow()
                    .mail(shown.id)
                    .map(|m| m.files.clone());
                if let Some(files) = files {
                    self.desk.attachment(event, &files);
                }
            }
            if let Some(invite) = &shown.invitation {
                if invite.open.borrow_mut().was_clicked() {
                    self.desk.go(Target::Event(invite.event.id));
                }
                if invite.answer.borrow_mut().take_changed() {
                    let answer = answer_of(invite.answer.borrow().selected());
                    self.desk.store.borrow_mut().answer(invite.event.id, answer);
                    self.desk.say("Your answer is sent", None);
                }
            }
        }
        let pictures = self.shown.iter();
        let mut pictures = pictures.filter_map(|m| Some((m.id, m.letter.take_pictures()?)));
        if let Some((id, always)) = pictures.next() {
            self.load_pictures(id, always);
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        if editor.body.borrow_mut().take_link_request() {
            self.link = Some(LinkForm::open(&self.desk, &editor.body));
        }
        let removed = editor.files.borrow_mut().take_event();
        if let Some(event @ AttachmentEvent::Preview(_)) = removed.as_ref() {
            self.desk.attachment(event.clone(), &editor.attached);
        }
        if let Some(AttachmentEvent::Remove(name)) = removed {
            editor.attached.retain(|f| f.name != name);
            editor.check_files();
            let files = attachments(&editor.attached, true);
            editor.files.borrow_mut().set_items(files);
        }
        let names = editor.attached.iter().map(|f| f.name.as_str());
        if let Some(file) = super::attachments::Picker::take(&mut editor.picker, root, names) {
            editor.attached.push(file);
            editor
                .files
                .borrow_mut()
                .set_items(attachments(&editor.attached, true));
        }
        if editor.attach.borrow_mut().was_clicked() {
            editor.picker = Some(super::attachments::Picker::open(&self.desk));
        }
        if editor.send.borrow_mut().was_clicked() {
            for field in [&editor.to, &editor.cc] {
                let mut field = field.borrow_mut();
                if !field.commit_draft().is_empty() || !field.is_valid() {
                    self.desk.trouble("Check the addresses in To and Copy to.");
                    return;
                }
            }
            let draft = editor.draft();
            if draft.to.is_empty() {
                self.desk
                    .trouble("Who should get this? Add an address first.");
                return;
            }
            if !self.desk.store.borrow().online {
                self.desk
                    .trouble("No connection. Send again when you’re online.");
                return;
            }
            let pending = draft.id.is_some() && self.pending.iter().any(|d| d.id == draft.id);
            if pending || draft.to.iter().any(|to| to == FERRY) {
                if !pending {
                    let mut original = draft;
                    original.id = Some(self.desk.store.borrow_mut().save_draft(&original));
                    editor.draft = original.clone();
                    self.pending.push(original);
                }
                let receipt = Receipt::new();
                receipt.show(&self.desk);
                self.receipt = Some(receipt);
                return;
            }
            let undo = self.desk.store.borrow_mut().send_mail(&draft);
            self.desk.say("Mail sent", undo);
            self.finish_writing();
            return;
        }
        if editor.discard.borrow_mut().was_clicked() {
            let draft = editor.draft();
            let undo = if draft == Draft::default() {
                None
            } else {
                let mut data = self.desk.store.borrow_mut();
                let id = data.save_draft(&draft);
                data.move_mail(&[id], "trash")
            };
            self.editor = None;
            self.desk.say("Draft thrown away", undo);
            self.read();
            self.columns.borrow_mut().show(1);
        } else {
            editor.autosave(&self.desk, root, event);
        }
    }
    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        if !data.folders.iter().any(|f| f.id == self.folder) {
            // It was deleted here or taken back.
            drop(data);
            self.open = None;
            self.read();
            self.choose_folder("inbox");
            return self.refresh();
        }
        let folded = |id: &str| self.folded.iter().any(|f| f == id);
        let nodes = data.folders.iter().map(|f| {
            let depth = usize::from(f.parent.is_some());
            let icon = match f.kind {
                FolderKind::Inbox => IconName::Inbox,
                FolderKind::Drafts => IconName::Edit,
                FolderKind::Sent => IconName::Send,
                FolderKind::Archive => IconName::Archive,
                FolderKind::Junk => IconName::Warning,
                FolderKind::Trash => IconName::Trash,
                FolderKind::Own => IconName::Folder,
            };
            let count = match f.kind {
                FolderKind::Drafts => data.mails.iter().filter(|m| m.folder == f.id).count(),
                _ => data.unread_in(f.id),
            };
            let node = NavigationNode::new(f.id, &f.name)
                .at_depth(depth)
                .with_icon(icon)
                .with_menu(folders::commands(&data, f))
                .with_unread(count);
            if data.folders.iter().any(|c| c.parent == Some(f.id)) {
                (f.parent, node.branch(!folded(f.id)))
            } else {
                (f.parent, node)
            }
        });
        let nodes = nodes.filter(|(parent, _)| !parent.is_some_and(folded));
        let mut tree = self.tree.borrow_mut();
        tree.set_nodes(nodes.map(|(_, node)| node));
        tree.select(self.folder);
        drop(tree);

        self.order = data.threads_in(self.folder, &self.query);
        self.inbox_count(&data);
        let filter = self.filter.borrow().selected().unwrap_or("All").to_owned();
        if filter != "All" {
            // What is read stays in sight, though it stops being unread by that.
            let shows = |m: &Mail| match filter.as_str() {
                "Unread" => m.unread || self.open == Some(m.id),
                "Flagged" => m.flagged,
                _ => !m.files.is_empty(),
            };
            (self.order).retain(|t| t.iter().any(|&id| data.mail(id).is_some_and(shows)));
        }
        let mut rows = vec![];
        let mut lines: Vec<(String, Vec<u64>)> = vec![];
        for thread in &self.order {
            let Some(mail) = thread.first().and_then(|&id| data.mail(id)) else {
                continue;
            };
            let id = mail.id.to_string();
            let row = self.row(&data, mail, id.clone(), thread.len());
            let row = row.with_selected(self.open.is_some_and(|id| thread.contains(&id)));
            let unfolded = self.unfolded.contains(&mail.thread);
            let several = thread.len() > 1;
            rows.push(if several { row.branch(unfolded) } else { row });
            lines.push((id, thread.clone()));
            for mail in thread.iter().filter_map(|&id| data.mail(id)) {
                if several && unfolded {
                    let id = format!("{ONE}{}", mail.id);
                    rows.push(self.row(&data, mail, id.clone(), 1).at_depth(1));
                    lines.push((id, vec![mail.id]));
                }
            }
        }
        if data.is_starting() {
            rows.clear();
            lines.clear();
        }
        let empty = rows.is_empty();
        let mut list = self.list.borrow_mut();
        list.set_items(rows);
        let next = self.next.take();
        let next = next.and_then(|i| lines.get(i).or(lines.last()));
        let next = next.map(|line| line.0.clone());
        for (id, thread) in lines {
            let Some(mail) = thread.first().and_then(|&id| data.mail(id)) else {
                continue;
            };
            let any = |f: fn(&Mail) -> bool| thread.iter().any(|&id| data.mail(id).is_some_and(f));
            list.set_unread(&id, any(|m| m.unread));
            list.set_row_avatar(&id, data.face(&mail.from.0));
            let flag = if any(|m| m.flagged) {
                ("Remove the flag", IconName::Flag)
            } else {
                ("Flag", IconName::Flag)
            };
            let read = if mail.unread {
                "Mark as read"
            } else {
                "Mark as unread"
            };
            let place = match self.folder {
                "inbox" => ListAction::new("archive", "Archive", IconName::Archive),
                _ => ListAction::new("inbox", "Move to the inbox", IconName::Inbox),
            };
            list.set_row_actions(
                &id,
                [
                    place,
                    ListAction::new("delete", "Delete", IconName::Trash),
                    ListAction::new("flag", flag.0, flag.1),
                    ListAction::new("unread", read, IconName::Mail),
                    ListAction::new("move", "Move to a folder", IconName::Folder),
                    ListAction::new("junk", "This is junk", IconName::Warning),
                ],
            );
        }
        if next.is_some() {
            list.set_selected_id(next.as_deref());
        }
        drop(list);
        if data.is_starting() {
            let s = space();
            put(&self.nothing, padded(coming(8, true), s.s4, s.s3));
        } else if empty && self.more_inbox_mail(&data) {
            if data.online {
                put(
                    &self.nothing,
                    padded(coming(4, true), space().s4, space().s3),
                );
            } else {
                put(
                    &self.nothing,
                    padded(
                        EmptyState::new(
                            "Go online for older mail",
                            "The next page will load automatically.",
                        ),
                        space().s3,
                        space().s6,
                    ),
                );
            }
        } else if empty {
            let (title, words) = if self.query.is_empty() && filter == "All" {
                ("Nothing here", "Mails in this folder are listed here.")
            } else if self.query.is_empty() {
                ("Nothing here", "Choose All to see the other conversations.")
            } else {
                ("Nothing found", "Try fewer words, or search everywhere.")
            };
            put(&self.nothing, EmptyState::new(title, words));
        } else if self.folder == "trash" {
            let s = space();
            put(&self.nothing, padded(self.empty_trash.clone(), s.s3, s.s1));
        } else {
            put(&self.nothing, Space::fixed(0., 0.));
        }
        // Calendar edits, grouping changes and Undo Send can change an open conversation.
        let stale = self.open.is_some_and(|id| {
            data.conversation(id)
                .iter()
                .rev()
                .map(|mail| {
                    let event = mail.invites.and_then(|id| data.event(id));
                    (mail.id, self.loads_pictures(&data, mail), event)
                })
                .ne(self.shown.iter().map(|m| {
                    let event = m.invitation.as_ref().map(|i| &i.event);
                    (m.id, m.pictures, event)
                }))
        });
        drop(data);
        if self.editor.is_none() && (stale || self.open.is_none() && self.shown.is_empty()) {
            self.read();
        }
    }
    fn open(&mut self, target: &Target) {
        match target {
            Target::Mail(id) => self.open_mail(*id),
            Target::Command("mail-job") => {
                let ids: Vec<_> = self
                    .desk
                    .store
                    .borrow()
                    .mails
                    .iter()
                    .filter(|m| m.folder == "inbox")
                    .map(|m| m.id)
                    .collect();
                self.carry(&ids, "archive");
            }
            Target::Command(_) => {
                self.keep_draft();
                self.compose(Draft::default());
            }
            _ => {}
        }
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() > 1
    }
    fn busy(&self) -> bool {
        self.checking.is_some()
    }
}
