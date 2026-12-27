//! Connect sample identities and choose what appears in Mail and Calendar.
//! The connection test compares with the sample directory. It makes no network requests.
use super::{
    data::{Calendar, Connection, Data, Folder, FolderKind, Link, Target},
    parts::*,
};
use rusty_gui::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

const ADDRESSES: [&str; 3] = [
    "studio@quay.example.com",
    "visits@quay.example.com",
    "shop@quay.example.com",
];
type Name = &'static str;

#[derive(Default)]
pub struct Directory(BTreeMap<Name, Offer>);

struct Offer {
    boxes: [(Name, Name); 2],
    calendars: [Name; 2],
    subscribed: BTreeSet<Name>,
}

pub fn sample(data: &mut Data) {
    let mut offer = |account, boxes, calendars| {
        data.accounts.0.insert(
            account,
            Offer {
                boxes,
                calendars,
                subscribed: BTreeSet::new(),
            },
        );
    };
    for (link, boxes, extra) in [
        (
            0,
            [("gallery", "Gallery desk"), ("loans", "Loans")],
            "Installations",
        ),
        (1, [("family", "Family"), ("travel", "Travel")], "Holidays"),
    ] {
        let address = data.connections[link].account;
        if let Some(calendar) = data.calendars.iter().find(|c| c.account == address) {
            offer(address, boxes, [calendar.name, extra]);
        }
    }
    offer(
        ADDRESSES[0],
        [("studio", "Studio inbox"), ("orders", "Studio orders")],
        ["Studio bookings", "Print dates"],
    );
    offer(
        ADDRESSES[1],
        [("visits", "Visits inbox"), ("schools", "Schools")],
        ["Group visits", "Guide rota"],
    );
    offer(
        ADDRESSES[2],
        [("shop", "Shop inbox"), ("returns", "Returns")],
        ["Shop shifts", "Deliveries"],
    );
}

#[derive(Default)]
struct Selection {
    boxes: BTreeSet<Name>,
    calendars: BTreeSet<Name>,
}

impl Data {
    fn selection(&self, account: Name) -> Selection {
        Selection {
            boxes: self
                .accounts
                .0
                .get(account)
                .map(|o| o.subscribed.clone())
                .unwrap_or_default(),
            calendars: self
                .calendars
                .iter()
                .filter(|c| c.account == account && c.shown)
                .map(|c| c.name)
                .collect(),
        }
    }

    // Calendar indices are referenced by events. Hide calendars in place so a
    // later reconnection brings the same appointments back.
    fn sync_items(&mut self, account: Name, selection: Selection) {
        let Some(offer) = self.accounts.0.get_mut(account) else {
            return;
        };
        offer.subscribed = selection.boxes;
        for (id, name) in offer.boxes {
            if offer.subscribed.contains(id) {
                if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
                    folder.name = name.into();
                } else {
                    self.folders.push(Folder {
                        id,
                        name: name.into(),
                        parent: None,
                        kind: FolderKind::Own,
                    });
                }
            } else if self.mails.iter().any(|m| m.folder == id) {
                if let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) {
                    folder.name = format!("{name} (local)");
                }
            } else {
                self.folders.retain(|f| f.id != id);
            }
        }
        for name in offer.calendars {
            let shown = selection.calendars.contains(name);
            if let Some(calendar) = self
                .calendars
                .iter_mut()
                .find(|c| c.account == account && c.name == name)
            {
                calendar.shown = shown;
            } else if shown {
                self.calendars.push(Calendar {
                    account,
                    name,
                    shown,
                    writable: true,
                });
            }
        }
    }

    fn save_account(&mut self, link: Connection, adding: bool, selection: Selection) -> bool {
        let exists = self.connections.iter().any(|c| c.account == link.account);
        if adding == exists || (adding && !self.online) {
            return false;
        }
        self.sync_items(link.account, selection);
        if adding {
            self.connections.push(link);
        }
        self.changed();
        true
    }

    fn remove_account(&mut self, account: Name) -> Option<u64> {
        let index = self.connections.iter().position(|c| c.account == account)?;
        let link = self.connections.remove(index);
        let saved = self.selection(account);
        self.sync_items(account, Selection::default());
        Some(self.undoable(move |data| {
            if !data.connections.iter().any(|c| c.account == account) {
                data.connections
                    .insert(index.min(data.connections.len()), link);
                data.sync_items(account, saved);
            }
        }))
    }
}

// Keep the connection rows in Settings stable while the user pauses a service.
pub struct Actions {
    pub add: Shared<Button>,
    manage: Vec<Shared<Button>>,
}
impl Actions {
    pub fn new() -> Self {
        Self {
            add: main_button("Add account"),
            manage: vec![],
        }
    }
    pub fn reset(&mut self, count: usize) {
        self.manage = (0..count).map(|_| shared(Button::new("Manage"))).collect();
    }
    pub fn manage(&self, index: usize) -> Shared<Button> {
        self.manage[index].clone()
    }
    pub fn react(&self, desk: &Desk) {
        if self.add.borrow_mut().was_clicked() {
            desk.go(Target::Page("accounts", 0));
        }
        if let Some(index) = self
            .manage
            .iter()
            .position(|b| b.borrow_mut().was_clicked())
        {
            desk.go(Target::Page("accounts", (index + 1) as u64));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Provider,
    Standards,
    Server,
}

impl Method {
    fn name(self) -> Name {
        match self {
            Self::Provider => "Quay Post",
            Self::Standards => "Mail and calendar",
            Self::Server => "Quay team server",
        }
    }
}

struct Host {
    label: Name,
    expected: Name,
    detail: Name,
    field: Shared<TextBox>,
}
impl Host {
    fn new(label: Name, expected: Name, detail: Name) -> Self {
        Self {
            label,
            expected,
            detail,
            field: shared(TextBox::new().with_label(label).with_value(expected)),
        }
    }
}

struct Setup {
    method: Method,
    address: Shared<PickList>,
    browser: Shared<PickList>,
    hosts: Vec<Host>,
    test: Shared<Button>,
    next: Shared<Button>,
    checked: Option<Vec<String>>,
    problem: Option<(String, String)>,
}

impl Setup {
    fn new(method: Method) -> Self {
        let choose = |name: &str| {
            let mut list = PickList::new(ADDRESSES).with_label(name);
            list.set_selected(0);
            shared(list)
        };
        let hosts = match method {
            Method::Provider => vec![],
            Method::Standards => vec![
                Host::new("Incoming mail", "imap.quay.example.com", "IMAP · TLS · 993"),
                Host::new("Outgoing mail", "smtp.quay.example.com", "SMTP · TLS · 465"),
                Host::new(
                    "Calendar service",
                    "calendar.quay.example.com",
                    "CalDAV · HTTPS · 443",
                ),
            ],
            Method::Server => vec![Host::new(
                "Server address",
                "https://hub.quay.example.com",
                "Use the full HTTPS address.",
            )],
        };
        Self {
            method,
            address: choose("Account to add"),
            browser: choose("Browser account"),
            hosts,
            test: main_button("Test connection"),
            next: main_button(if method == Method::Provider {
                "Allow access"
            } else {
                "Continue"
            }),
            checked: None,
            problem: None,
        }
    }
    fn account(&self) -> Name {
        ADDRESSES[self.address.borrow().selected().unwrap_or_default()]
    }
    fn values(&self) -> Vec<String> {
        self.hosts
            .iter()
            .map(|host| host.field.borrow().value().trim().to_owned())
            .collect()
    }
    fn clear_check(&mut self) {
        self.checked = None;
        self.problem = None;
        for host in &self.hosts {
            host.field.borrow_mut().set_error(false);
        }
    }
    fn test(&mut self) {
        self.clear_check();
        let values = self.values();
        for (host, value) in self.hosts.iter().zip(&values) {
            if value
                .trim_end_matches('/')
                .eq_ignore_ascii_case(host.expected)
            {
                continue;
            }
            host.field.borrow_mut().set_error(true);
            let title = if value.is_empty() {
                format!("Enter {}", host.label.to_lowercase())
            } else if self.method == Method::Standards {
                format!("Check {}", host.label.to_lowercase())
            } else if !value.starts_with("https://") {
                "Use a secure address".into()
            } else {
                "Server not found".into()
            };
            self.problem = Some((title, format!("The sample service uses {}.", host.expected)));
            break;
        }
        self.checked = Some(values);
    }
    fn consent(&self, desk: &Desk) -> bool {
        let signed_in = ADDRESSES[self.browser.borrow().selected().unwrap_or_default()];
        let wanted = self.account();
        if signed_in == wanted {
            return true;
        }
        let detail = format!(
            "The browser is using {signed_in}. You chose {wanted}. Switch to that account and review access again."
        );
        desk.ask(
            "switch-account",
            Dialog::new("Different account signed in")
                .with_body(detail)
                .with_actions("Cancel", "Switch account"),
        );
        false
    }
    fn view(&self, online: bool) -> Column {
        let s = space();
        let mut body = Column::new()
            .with_gap(s.s4)
            .push(SectionTitle::new(self.method.name()))
            .push_sized(
                FormRow::new("Account to add", self.address.clone()).with_label_above(),
                rest(),
            );
        if self.method == Method::Provider {
            let permission =
                "Workplace can read and send mail and update events in the calendars you select.";
            body = body
                .push(Rule::horizontal())
                .push(SectionTitle::new("Browser permission"))
                .push(Text::new(permission))
                .push_sized(
                    FormRow::new("Browser account", self.browser.clone()).with_label_above(),
                    rest(),
                )
                .push(Text::new("This sample approval stays on this device.").tone(Tone::Neutral));
        } else {
            for host in &self.hosts {
                body = body.push_sized(
                    FormRow::new(host.label, host.field.clone())
                        .with_description(host.detail)
                        .with_label_above(),
                    rest(),
                );
            }
            body = body.push(
                Text::new("Tests use sample servers only. Nothing is sent over the network.")
                    .tone(Tone::Neutral),
            );
        }
        if !online {
            return body.push_sized(
                Notice::new("Offline", "Reconnect to finish adding this account."),
                rest(),
            );
        }
        if let Some((title, detail)) = &self.problem {
            body = body.push_sized(Notice::new(title, detail).with_tone(Tone::Danger), rest());
        } else if self.checked.is_some() {
            body = body.push_sized(
                Notice::new("Connection ready", "Mailboxes and calendars are available.")
                    .with_tone(Tone::Success),
                rest(),
            );
        }
        let action = if self.method == Method::Provider
            || (self.checked.is_some() && self.problem.is_none())
        {
            &self.next
        } else {
            &self.test
        };
        body.push(Row::new().push(action.clone()))
    }
}

struct Review {
    link: Connection,
    boxes: Vec<(Name, Shared<Switch>)>,
    calendars: Vec<(Name, Shared<Switch>)>,
    save: Shared<Button>,
    remove: Shared<Button>,
}
impl Review {
    fn new(data: &Data, link: Connection, adding: bool) -> Self {
        let mut boxes = vec![];
        let mut calendars = vec![];
        let choose = |name: Name, on| shared(Switch::new(name).with_checked(on).with_trailing());
        if let Some(offer) = data.accounts.0.get(link.account) {
            let selection = data.selection(link.account);
            for (index, (id, name)) in offer.boxes.into_iter().enumerate() {
                let on = if adding {
                    index == 0
                } else {
                    selection.boxes.contains(id)
                };
                boxes.push((id, choose(name, on)));
            }
            for (index, name) in offer.calendars.into_iter().enumerate() {
                let on = if adding {
                    index == 0
                } else {
                    selection.calendars.contains(name)
                };
                calendars.push((name, choose(name, on)));
            }
        }
        Self {
            link,
            boxes,
            calendars,
            save: main_button(if adding { "Connect" } else { "Save changes" }),
            remove: shared(Button::new("Remove account").with_variant(ButtonVariant::Danger)),
        }
    }
    fn selection(&self) -> Selection {
        let selected = |items: &[(Name, Shared<Switch>)]| {
            items
                .iter()
                .filter(|(_, control)| control.borrow().is_checked())
                .map(|(id, _)| *id)
                .collect()
        };
        Selection {
            boxes: selected(&self.boxes),
            calendars: selected(&self.calendars),
        }
    }
    fn confirm_removal(&self, desk: &Desk) {
        let effect = if self.boxes.is_empty() {
            "Sync stops. Files saved on this device stay here."
        } else {
            "Sync stops. Calendars and empty linked folders disappear from this device. Saved messages, drafts and files stay here."
        };
        desk.ask(
            "remove-account",
            Dialog::new("Remove account?")
                .with_body(format!(
                    "{}\n\n{effect} Nothing is deleted on the server.",
                    self.link.account
                ))
                .with_actions("Cancel", "Remove from device")
                .with_danger(),
        );
    }
    fn view(&self, adding: bool, online: bool) -> Column {
        let s = space();
        let account = Column::new()
            .with_gap(0.)
            .push(Text::new(self.link.name).weight(FontWeight::SemiBold))
            .push(Text::new(self.link.account).tone(Tone::Neutral));
        let mut body = Column::new().with_gap(s.s4).push_sized(
            Row::new()
                .with_align(Alignment::Center)
                .with_gap(s.s3)
                .push(Icon::new(IconName::Link))
                .push_sized(account, rest()),
            rest(),
        );
        for (title, items) in [("Mailboxes", &self.boxes), ("Calendars", &self.calendars)] {
            if items.is_empty() {
                continue;
            }
            let mut list = Column::new().with_gap(s.s2).push(SectionTitle::new(title));
            for (_, control) in items {
                list = list.push_sized(control.clone(), rest());
            }
            body = body.push(Rule::horizontal()).push_sized(list, rest());
        }
        if self.boxes.is_empty() {
            body = body.push(Text::new("This connection provides file storage only."));
        } else if adding && !online {
            body = body.push_sized(
                Notice::new("Offline", "Reconnect to add this account."),
                rest(),
            );
        } else {
            body = body.push(Row::new().push(self.save.clone()));
        }
        if !adding {
            body = body
                .push(Rule::horizontal())
                .push(Row::new().push(self.remove.clone()));
        }
        body
    }
}

pub struct Accounts {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    choices: [(Method, Shared<Card>); 3],
    setup: Option<Setup>,
    review: Option<Review>,
    example: Option<Name>,
    online: bool,
}

impl Accounts {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new("Add account", body.clone()));
        let choices = [
            (
                Method::Provider,
                IconName::Mail,
                "Quay Post",
                "Review access with a sample browser account.",
            ),
            (
                Method::Standards,
                IconName::Calendar,
                "Open standards",
                "Set up IMAP, SMTP and CalDAV separately.",
            ),
            (
                Method::Server,
                IconName::Laptop,
                "Team server",
                "Find mail and calendars at one server address.",
            ),
        ]
        .map(|(method, icon, title, detail)| {
            (
                method,
                shared(
                    Card::new()
                        .with_variant(CardVariant::Dense)
                        .with_icon(icon)
                        .with_title(title)
                        .with_subtitle(detail)
                        .with_subtitle_lines(3)
                        .with_action(true),
                ),
            )
        });
        let online = desk.store.borrow().online;
        let this = Self {
            desk,
            columns: columns.clone(),
            body,
            choices,
            setup: None,
            review: None,
            example: None,
            online,
        };
        (this, columns)
    }

    /// Zero starts setup. Other numbers refer to a row in Connections.
    pub fn example(&mut self, name: &str) -> Option<u64> {
        let samples = [
            "accounts",
            "account-access",
            "account-standards",
            "account-server",
            "account-error",
            "account-identity",
            "account-sync",
            "account-remove",
        ];
        let screen = samples.into_iter().find(|s| *s == name)?;
        self.example = Some(screen);
        Some(u64::from(matches!(
            screen,
            "account-sync" | "account-remove"
        )))
    }
    fn start(&self) -> Column {
        let s = space();
        let mut list = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new("Choose a connection"));
        for (_, card) in &self.choices {
            list = list.push_sized(card.clone(), rest());
        }
        list.push(
            Text::new("These accounts are examples. No password is needed.").tone(Tone::Neutral),
        )
    }
    fn show(&self) {
        let (title, content) = if let Some(review) = &self.review {
            let adding = self.setup.is_some();
            (
                if adding {
                    "Choose what to sync"
                } else {
                    "Manage account"
                },
                review.view(adding, self.online),
            )
        } else if let Some(setup) = &self.setup {
            ("Add account", setup.view(self.online))
        } else {
            ("Add account", self.start())
        };
        self.columns.borrow_mut().set_title(1, title);
        put(&self.body, Scrollable::new(page(content, 640.)));
    }
    fn leave(&mut self) {
        self.setup = None;
        self.review = None;
        self.desk.back();
    }
    fn handle_setup(&mut self, root: &mut Root) {
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
        if let Some(answer) = root.take_answer("switch-account") {
            if answer == DialogResult::Confirmed {
                let index = setup.address.borrow().selected().unwrap_or_default();
                setup.browser.borrow_mut().set_selected(index);
                root.focus(setup.next.id());
            }
            return;
        }
        let address_changed = setup.address.borrow_mut().take_changed().is_some();
        if address_changed
            || setup
                .checked
                .as_ref()
                .is_some_and(|values| *values != setup.values())
        {
            setup.clear_check();
            self.show();
            return;
        }
        if !self.online {
            return;
        }
        if setup.test.borrow_mut().was_clicked() {
            setup.test();
            self.show();
            return;
        }
        if !setup.next.borrow_mut().was_clicked() {
            return;
        }
        let account = setup.account();
        if self
            .desk
            .store
            .borrow()
            .connections
            .iter()
            .any(|c| c.account == account)
        {
            setup.problem = Some((
                "Already connected".into(),
                "Choose another address or manage this account in Connections.".into(),
            ));
            self.show();
            return;
        }
        if setup.method == Method::Provider && !setup.consent(&self.desk) {
            return;
        }
        let link = Connection {
            name: setup.method.name(),
            account,
            gives: &["Mail", "Calendar"],
            state: Link::Connected,
            problem: None,
        };
        self.review = Some(Review::new(&self.desk.store.borrow(), link, true));
        self.show();
    }
    fn handle_review(&mut self, root: &mut Root) {
        let Some(review) = &self.review else { return };
        if let Some(answer) = root.take_answer("remove-account") {
            if answer == DialogResult::Confirmed {
                let undo = self
                    .desk
                    .store
                    .borrow_mut()
                    .remove_account(review.link.account);
                self.desk.say("Account removed", undo);
                self.leave();
            }
            return;
        }
        if review.remove.borrow_mut().was_clicked() {
            review.confirm_removal(&self.desk);
        }
        if review.save.borrow_mut().was_clicked() {
            let adding = self.setup.is_some();
            let saved = self.desk.store.borrow_mut().save_account(
                review.link.clone(),
                adding,
                review.selection(),
            );
            if saved {
                self.desk.say(
                    if adding {
                        "Account connected"
                    } else {
                        "Sync settings saved"
                    },
                    None,
                );
                self.leave();
            } else {
                self.desk.trouble("Check the connection and try again.");
            }
        }
    }
}

impl Screen for Accounts {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        let Target::Page(_, row) = *target else {
            return;
        };
        let sample = self.example.take();
        self.review = None;
        self.setup = None;
        self.online = self.desk.store.borrow().online;
        if let Some(index) = row.checked_sub(1) {
            let data = self.desk.store.borrow();
            if let Some(link) = data.connections.get(index as usize) {
                let review = Review::new(&data, link.clone(), false);
                if sample == Some("account-remove") {
                    review.confirm_removal(&self.desk);
                }
                self.review = Some(review);
            }
        } else {
            self.setup = match sample {
                Some("account-access" | "account-identity") => {
                    let setup = Setup::new(Method::Provider);
                    if sample == Some("account-identity") {
                        setup.browser.borrow_mut().set_selected(1);
                        setup.consent(&self.desk);
                    }
                    Some(setup)
                }
                Some("account-standards") => Some(Setup::new(Method::Standards)),
                Some("account-server" | "account-error") => {
                    let mut setup = Setup::new(Method::Server);
                    if sample == Some("account-error") {
                        setup.hosts[0]
                            .field
                            .borrow_mut()
                            .set_value("https://old.quay.example.com");
                        setup.test();
                    }
                    Some(setup)
                }
                _ => None,
            };
        }
        self.show();
    }
    fn refresh(&mut self) {
        let online = self.desk.store.borrow().online;
        if self.online != online {
            self.online = online;
            if let Some(setup) = &mut self.setup {
                setup.clear_check();
            }
            self.show();
        }
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if self.setup.is_some() {
            let back = self.columns.borrow_mut().take_change() == Some(0);
            if back {
                self.columns.borrow_mut().show(1);
                if self.review.take().is_none() {
                    self.setup = None;
                }
                self.show();
                return;
            }
        } else if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.review.is_some() {
            self.handle_review(root);
        } else if self.setup.is_some() {
            self.handle_setup(root);
        } else if let Some((method, _)) = self
            .choices
            .iter()
            .find(|(_, card)| card.borrow_mut().was_clicked())
        {
            self.setup = Some(Setup::new(*method));
            self.show();
        }
    }
}
