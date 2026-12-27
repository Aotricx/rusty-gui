//! Settings share the window theme and the workplace's in-memory accounts.
//! On a phone the index and each group are separate pages, each with one scroll owner.
use super::{
    data::{COMMANDS, Data, Link, ME, PLACES, Presence, Target},
    parts::*,
};
use rusty_gui::{locale, prelude::*};

const GROUPS: [(&str, IconName, &str); 8] = [
    ("Appearance", IconName::Palette, "Theme, density and text"),
    (
        "Notifications",
        IconName::Bell,
        "Alerts, sounds and quiet hours",
    ),
    ("Connections", IconName::Link, "Mail, calendars and files"),
    ("Account", IconName::Person, "Profile and availability"),
    ("Shortcuts", IconName::Laptop, "Keyboard shortcuts"),
    ("Workspace", IconName::Settings, "Tools, help and updates"),
    ("Mail", IconName::Mail, "Conversations and pictures"),
    ("Chat and notes", IconName::Chat, "List previews"),
];

pub fn section(name: &str) -> Option<usize> {
    let name = if name == "sign-in" {
        "connections"
    } else {
        name
    };
    [
        "appearance",
        "settings-alerts",
        "connections",
        "account",
        "shortcuts",
        "workspace",
        "settings-mail",
        "settings-previews",
    ]
    .iter()
    .position(|&key| key == name)
}

fn choice(options: &[&str]) -> Shared<SegmentedControl> {
    shared(SegmentedControl::new(
        options.iter().map(|&v| SegmentOption::new(v, v)).collect(),
    ))
}

// The frame also keeps these handles so a command can change modes without opening Settings.
#[derive(Clone)]
pub struct Appearance {
    theme: Shared<PickList>,
    accent: Shared<PickList>,
    density: Shared<SegmentedControl>,
    size: Shared<SegmentedControl>,
}
impl Appearance {
    fn new() -> Self {
        let accent = PickList::new(BUILTIN_PRESETS.iter().map(|p| p.name));
        Self {
            theme: shared(PickList::new(["Light", "Dark"])),
            accent: shared(accent),
            density: choice(&["Roomy", "Compact"]),
            size: choice(&["100%", "110%", "125%"]),
        }
    }
    pub fn mode(root: &Root) -> ThemeMode {
        root.theme().map_or(ThemeMode::Dark, |t| t.mode)
    }
    fn scale(&self) -> f32 {
        match self.size.borrow().selected() {
            Some("110%") => 1.1,
            Some("125%") => 1.25,
            _ => 1.,
        }
    }
    fn apply(&self, root: &mut Root, mode: ThemeMode) {
        let preset_index = self.accent.borrow().selected().unwrap_or_default();
        let density = match self.density.borrow().selected() {
            Some("Compact") => Density::Compact,
            _ => Density::Comfortable,
        };
        let selection = ThemeSelection {
            mode,
            density,
            preset_index,
            corners: BUILTIN_PRESETS[preset_index].default_corners,
            ..Default::default()
        };
        let mut theme = selection.build_theme().with_text_scale(self.scale());
        if let Some(old) = root.theme() {
            theme.motion = old.motion;
        }
        root.set_theme(theme);
    }
    pub fn toggle(&self, root: &mut Root) {
        let mode = match Self::mode(root) {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.apply(root, mode);
    }
    /// The preset, and light or dark.
    pub fn now(&self, root: &Root) -> (usize, ThemeMode) {
        let preset = self.accent.borrow().selected();
        (preset.unwrap_or_default(), Self::mode(root))
    }
    pub fn sync_mode(&self, root: &mut Root, data: &mut Data) {
        if let Some((preset, mode)) = data.wanted_look.take() {
            self.accent.borrow_mut().set_selected(preset);
            self.apply(root, mode);
        }
        let mut theme = self.theme.borrow_mut();
        let current = usize::from(Self::mode(root) == ThemeMode::Dark);
        if !theme.is_open() && theme.selected() != Some(current) {
            theme.set_selected(current);
        }
    }
    fn react(&self, root: &mut Root, desk: &Desk) {
        let mode = Self::mode(root);
        if self.theme.borrow_mut().take_changed().is_some() {
            desk.go(Target::Command("theme"));
        }
        let scaled = self.size.borrow_mut().take_changed();
        if scaled {
            let mut data = desk.store.borrow_mut();
            data.settings.text = self.scale();
            data.changed();
        }
        if scaled
            | self.density.borrow_mut().take_changed()
            | self.accent.borrow_mut().take_changed().is_some()
        {
            self.apply(root, mode);
        }
    }
}

/// The same names label the controls and make them searchable.
struct Item {
    title: String,
    words: String,
    view: Slot,
}
impl Item {
    fn new(title: &str, view: impl Widget + 'static) -> Self {
        Self {
            title: title.to_owned(),
            words: String::new(),
            view: slot(view),
        }
    }
    fn field(name: &str, hint: &str, control: impl Widget + 'static) -> Self {
        Self::new(name, FormRow::new(name, control).with_description(hint)).aliases(hint)
    }
    fn aliases(mut self, names: &str) -> Self {
        self.words.push(' ');
        self.words.push_str(names);
        self
    }
    fn matches(&self, group: usize, query: &str) -> bool {
        let words = format!("{} {} {}", GROUPS[group].0, self.title, self.words).to_lowercase();
        query.split_whitespace().all(|word| words.contains(word))
    }
}

fn preview() -> Column {
    Column::new()
        .with_gap(space().s3)
        .push(Rule::horizontal())
        .push(SectionTitle::new("Live preview"))
        .push_sized(
            MessageBubble::new(
                BubbleSide::Incoming,
                Text::new("The prints are ready. Shall we hang them today?"),
            )
            .with_header(Text::new("Grace Hopper").weight(FontWeight::SemiBold)),
            rest(),
        )
        .push_sized(
            MessageBubble::new(
                BubbleSide::Outgoing,
                Text::new("Yes, see you at the gallery at two."),
            ),
            rest(),
        )
}

const PRESENCE: [Presence; 4] = [
    Presence::Here,
    Presence::Away,
    Presence::Busy,
    Presence::Offline,
];

struct Service {
    account: &'static str,
    state: Link,
    action: Shared<Button>,
    elapsed_ms: f32,
}

pub struct Settings {
    bindings: Bindings,
    desk: Desk,
    columns: Shared<PageColumns>,
    search: Shared<SearchField>,
    list: Shared<List>,
    index: Slot,
    detail: Slot,
    groups: [Vec<Item>; GROUPS.len()],
    results: Vec<usize>,
    current: usize,
    pub appearance: Appearance,
    alerts: [Shared<Switch>; 5],
    volume: Shared<Slider>,
    quiet: [Shared<TimeField>; 2],
    presence: Shared<PickList>,
    offline: Shared<Switch>,
    online: Shared<Button>,
    usage: Shared<Button>,
    pages: Vec<(&'static str, Shared<Button>)>,
    chat_previews: Shared<Switch>,
    note_previews: Shared<Switch>,
    group_mail: Shared<Switch>,
    pictures: Shared<Switch>,
    /// Senders whose pictures are loaded.
    trusted: Shared<TagInput>,
    cache: Slot,
    clear_cache: Shared<Button>,
    services: Vec<Service>,
    accounts: super::accounts::Actions,
}

impl Settings {
    pub fn new(desk: Desk, screen: &str) -> (Self, impl Widget + 'static) {
        let s = space();
        let appearance = Appearance::new();
        let search = shared(
            SearchField::new()
                .with_label("Search settings")
                .with_placeholder("Search settings"),
        );
        let list = shared(
            List::new(vec![])
                .with_label("Settings groups")
                .with_variant(ListVariant::Inset),
        );
        let index = slot(list.clone());
        let detail = slot(Space::fill());
        let menu = Column::new()
            .with_gap(0.)
            .push_sized(padded(search.clone(), s.s3, s.s2), rest())
            .push_sized(index.clone(), Sizing::fill());
        let columns = shared(
            PageColumns::new()
                .column(PageColumn::new("Settings", menu).with_width(264., 316., 440.))
                .column(
                    PageColumn::new("Appearance", detail.clone()).with_width(400., 720., 1200.),
                ),
        );
        let mut data = desk.store.borrow_mut();
        if screen == "sign-in" {
            if let Some(link) = data
                .connections
                .iter_mut()
                .find(|l| l.state == Link::SignedOut)
            {
                link.state = Link::Connecting;
            }
        }
        let prefs = &data.settings;
        let alerts = [
            prefs.desktop_alerts,
            prefs.mail_alerts,
            prefs.previews,
            prefs.quiet_while_open,
            prefs.sounds,
        ]
        .map(|on| shared(Switch::new("").with_checked(on)));
        let volume = shared(Slider::new(0., 100., prefs.volume).with_step(1.));
        let quiet = [
            ("Quiet hours start", prefs.quiet_from),
            ("Quiet hours end", prefs.quiet_to),
        ]
        .map(|(name, time)| {
            let mut field = TimeField::new((*locale::current()).clone()).with_label(name);
            field.set_time(time);
            shared(field)
        });
        let presence = shared(PickList::new(PRESENCE.map(Presence::words)));
        let offline = shared(Switch::new("").with_checked(!data.online));
        let me = data.me();
        let profile = Row::new()
            .with_gap(s.s3)
            .push(data.face(me.name))
            .push_sized(
                Column::new()
                    .with_gap(s.s1)
                    .push(Text::new(me.name).weight(FontWeight::SemiBold))
                    .push(Text::new(me.role).tone(Tone::Neutral))
                    .push(Text::new(me.mail)),
                rest(),
            );
        let usage = shared(Button::new("View usage"));
        let chat_previews = shared(Switch::new("").with_checked(prefs.chat_previews));
        let note_previews = shared(Switch::new("").with_checked(prefs.note_previews));
        let group_mail = shared(Switch::new("").with_checked(data.settings.group_mail));
        let pictures = shared(Switch::new("").with_checked(data.settings.remote_pictures));
        let cache = slot(Space::fill());
        let clear_cache = shared(Button::new("Clear cache"));
        let trusted = shared(
            TagInput::new(data.settings.pictures_from.clone())
                .with_label("Trusted senders")
                .with_placeholder("Nobody yet. Add an address")
                .with_suggestions(data.people.iter().skip(1).map(|p| p.mail))
                .with_check(is_address),
        );
        let bindings = Bindings::new(&data.shortcuts);
        let mut groups = [
            vec![
                Item::field("Theme", "Light or dark", appearance.theme.clone()),
                Item::field("Accent", "", appearance.accent.clone()).aliases(
                    &BUILTIN_PRESETS
                        .iter()
                        .map(|p| p.name)
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                Item::field("Density", "", appearance.density.clone())
                    .aliases("roomy compact spacing"),
                Item::field("Text size", "", appearance.size.clone()).aliases("font scale"),
                Item::new("Live preview", preview()),
            ],
            vec![
                Item::field(
                    "Desktop alerts",
                    "Show a banner for new messages.",
                    alerts[0].clone(),
                ),
                Item::field("Mail alerts", "", alerts[1].clone()),
                Item::field(
                    "Show previews",
                    "Include message text in alerts.",
                    alerts[2].clone(),
                ),
                Item::field(
                    "Quiet while open",
                    "Mute alerts while you’re using Workplace.",
                    alerts[3].clone(),
                ),
                Item::field("Sounds", "", alerts[4].clone()),
                Item::field("Volume", "", volume.clone()),
                Item::new("Quiet hours", SectionTitle::new("Quiet hours")),
                Item::new(
                    "Quiet hours start",
                    FormRow::new("Quiet hours start", quiet[0].clone()).with_label_above(),
                ),
                Item::new(
                    "Quiet hours end",
                    FormRow::new("Quiet hours end", quiet[1].clone())
                        .with_description("Use the same time to turn quiet hours off.")
                        .with_label_above(),
                ),
            ],
            vec![],
            vec![
                Item::new(me.name, profile).aliases(&format!("profile {} {}", me.mail, me.role)),
                Item::field(
                    "Availability",
                    "The status people see in chat.",
                    presence.clone(),
                )
                .aliases("available away meeting offline"),
                Item::field("Team usage", "Activity and limits", usage.clone()),
                Item::field(
                    "Work offline",
                    "Messages wait until you go online again.",
                    offline.clone(),
                ),
            ],
            bindings.items(&data.shortcuts),
            vec![],
            vec![
                Item::field(
                    "Group conversations",
                    "Answers stand with the mail they belong to.",
                    group_mail.clone(),
                )
                .aliases("thread"),
                Item::field(
                    "Load pictures from outside",
                    "Their sender can then see that you opened the mail.",
                    pictures.clone(),
                )
                .aliases("remote images privacy tracking"),
                Item::new(
                    "Trusted senders",
                    FormRow::new("Trusted senders", trusted.clone())
                        .with_description("Pictures in their mails are always loaded.")
                        .with_label_above(),
                )
                .aliases("remote images privacy"),
                Item::new("Picture cache", cache.clone()).aliases("clear storage remote images"),
            ],
            vec![
                Item::field(
                    "Chat previews",
                    "Show the last message in the chat list and on Home.",
                    chat_previews.clone(),
                )
                .aliases("privacy"),
                Item::field(
                    "Note previews",
                    "Show the first lines below each title in the notes list.",
                    note_previews.clone(),
                )
                .aliases("privacy"),
            ],
        ];
        let mut pages = vec![];
        for (id, title, hint, words) in [
            (
                "provider-setup",
                "Set up provider",
                "Assistant access",
                "model sign in",
            ),
            (
                "models",
                "Model settings",
                "New conversations",
                "assistant default",
            ),
            ("providers", "Providers", "Sample access keys", "api"),
            (
                "advanced",
                "Advanced",
                "Policies and tools",
                "administrator chat agent assistant plugin extension permissions policy managed",
            ),
            ("spelling", "Spelling", "Languages and words", "dictionary"),
            ("updates", "Updates", "Check for updates", "app download"),
            ("help", "Help", "Workplace guide", "support"),
        ] {
            let button = shared(Button::new(title));
            groups[5].push(
                Item::field(hint, "", button.clone())
                    .aliases(title)
                    .aliases(words),
            );
            pages.push((id, button));
        }
        let picture = shared(Button::new("Background"));
        groups[0].insert(
            4,
            Item::field("Picture and motion", "", picture.clone())
                .aliases("background wallpaper layers"),
        );
        pages.push(("background", picture));
        let themes = shared(Button::new("All themes"));
        groups[0].insert(
            2,
            Item::field(
                "Gallery",
                "Try them and keep your favorites.",
                themes.clone(),
            )
            .aliases("themes favorites dark light"),
        );
        pages.push(("themes", themes));
        let nav = shared(Button::new("Navigation"));
        groups[0].push(
            Item::field("Rail and phone bar", "", nav.clone())
                .aliases("navigation places order right left"),
        );
        pages.push(("navigation", nav));
        drop(data);
        let initial = section(screen);
        let view = columns.clone();
        let mut settings = Self {
            desk,
            columns,
            search,
            list,
            index,
            detail,
            groups,
            bindings,
            results: vec![],
            current: initial.unwrap_or(0),
            appearance,
            alerts,
            volume,
            quiet,
            presence,
            offline,
            usage,
            pages,
            chat_previews,
            note_previews,
            group_mail,
            pictures,
            trusted,
            cache,
            clear_cache,
            online: shared(Button::new("Go online")),
            services: vec![],
            accounts: super::accounts::Actions::new(),
        };
        settings.refresh();
        if settings.results.is_empty() {
            settings.filter();
        }
        if initial.is_some() {
            settings.columns.borrow_mut().show(1);
        }
        (settings, view)
    }

    fn filter(&mut self) {
        let query = self.search.borrow().value().to_lowercase();
        self.results = (0..GROUPS.len())
            .filter(|&i| self.groups[i].iter().any(|item| item.matches(i, &query)))
            .collect();
        let mut list = self.list.borrow_mut();
        list.set_items(
            self.results
                .iter()
                .map(|&i| {
                    let (name, _, hint) = GROUPS[i];
                    let description = if query.trim().is_empty() {
                        hint.to_owned()
                    } else {
                        self.groups[i]
                            .iter()
                            .filter(|item| item.matches(i, &query))
                            .map(|item| item.title.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    ListRowItem::new(name, name).with_description(description)
                })
                .collect(),
        );
        for &i in &self.results {
            let (name, icon, _) = GROUPS[i];
            list.set_row_icon(name, icon);
        }
        drop(list);
        if let Some(&first) = self.results.first() {
            put(&self.index, self.list.clone());
            if !self.results.contains(&self.current) {
                self.current = first;
            }
            self.show();
        } else {
            put(
                &self.index,
                EmptyState::new("No settings found", "Try another word."),
            );
            self.columns.borrow_mut().set_title(1, "");
            put(&self.detail, Space::fill());
        }
    }

    /// The addresses in the field, without what is not one yet.
    fn trusted_now(&self) -> Vec<String> {
        let field = self.trusted.borrow();
        let all = field.tags().filter(|a| is_address(a));
        all.map(String::from).collect()
    }

    fn show(&self) {
        let i = self.current;
        let title = GROUPS[i].0;
        self.columns.borrow_mut().set_title(1, title);
        self.list.borrow_mut().set_selected_id(Some(title));
        let query = self.search.borrow().value().to_lowercase();
        let mut fields = Column::new().with_gap(space().s5);
        let mut first = true;
        for item in &self.groups[i] {
            if item.matches(i, &query) {
                if i == 2 && !first {
                    fields = fields.push(Rule::horizontal());
                }
                fields = fields.push_sized(item.view.clone(), rest());
                first = false;
            }
        }
        put(&self.detail, Scrollable::new(page(fields, 720.)));
    }

    // Keep the scroll position and all unaffected controls when one service changes.
    // Only a new list or a change of connectivity needs a new page.
    fn connections(&mut self, data: &Data) -> bool {
        let s = space();
        let items = &mut self.groups[2];
        let same_list = data.online
            && !data.connections.is_empty()
            && self
                .services
                .iter()
                .map(|s| s.account)
                .eq(data.connections.iter().map(|s| s.account));
        if !same_list {
            items.clear();
            self.services.clear();
            self.accounts.reset(data.connections.len());
            items.push(
                Item::new("Add account", Row::new().push(self.accounts.add.clone()))
                    .aliases("server mailboxes calendars"),
            );
        }
        if data.connections.is_empty() {
            items.push(Item::new(
                "Connections",
                EmptyState::new("No connections", "No services are linked to this account."),
            ));
        }
        if !data.online {
            items.push(Item::new(
                "Offline",
                FormRow::new("Working offline", self.online.clone())
                    .with_description("Go online to reconnect your services."),
            ));
        }
        for (index, service) in data.connections.iter().enumerate() {
            if same_list && self.services[index].state == service.state {
                continue;
            }
            let (state, tone, label) = match service.state {
                Link::Connected | Link::Connecting if !data.online => {
                    ("Offline", Tone::Neutral, "")
                }
                Link::Connected => ("Connected", Tone::Success, "Pause"),
                Link::Paused => ("Paused", Tone::Neutral, "Resume"),
                Link::SignedOut => ("Signed out", Tone::Danger, "Sign in"),
                Link::Connecting => ("Signing in", Tone::Accent, "Cancel"),
            };
            let access = service.gives.join(", ");
            let mut block = Column::new()
                .with_gap(s.s2)
                .push(
                    Row::new()
                        .with_gap(s.s2)
                        .push_sized(Text::new(service.name).weight(FontWeight::SemiBold), rest())
                        .push(Badge::new(state).with_tone(tone)),
                )
                .push(Text::new(service.account))
                .push(Text::new(&access).tone(Tone::Neutral));
            if let Some(problem) = service
                .problem
                .filter(|_| service.state != Link::Connecting)
            {
                block = block.push_sized(
                    Notice::new("Sign in needed", problem).with_tone(Tone::Warning),
                    rest(),
                );
            }
            let mut buttons = Row::new()
                .with_align(Alignment::Center)
                .with_gap(s.s2)
                .push(self.accounts.manage(index));
            if data.online {
                let action = shared(Button::new(label).with_variant(ButtonVariant::Secondary));
                buttons = buttons.push(action.clone());
                if service.state == Link::Connecting {
                    buttons = buttons.push(ProgressRing::new(None).with_label("Signing in"));
                }
                let controls = Service {
                    account: service.account,
                    state: service.state,
                    action,
                    elapsed_ms: 0.,
                };
                if same_list {
                    self.services[index] = controls;
                } else {
                    self.services.push(controls);
                }
            }
            block = block.push(buttons);
            let keywords = format!(
                "{} {access} {state} {label} {}",
                service.account,
                service.problem.unwrap_or_default()
            );
            if same_list {
                items[index + 1].words = keywords;
                put(&items[index + 1].view, block);
            } else {
                items.push(Item::new(service.name, block).aliases(&keywords));
            }
        }
        !same_list
    }
}

impl Screen for Settings {
    fn react(&mut self, root: &mut Root, event: &Event) {
        for (name, button) in &self.pages {
            if button.borrow_mut().was_clicked() {
                self.desk.go(Target::Page(name, 0));
                return;
            }
        }
        if self.usage.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("usage", 0));
        }
        self.accounts.react(&self.desk);
        self.appearance.react(root, &self.desk);
        if self.search.borrow_mut().take_changed() {
            self.filter();
        }
        if self.list.borrow_mut().was_activated() {
            let selected = self.list.borrow().selected_index();
            if let Some(&group) = selected.and_then(|row| self.results.get(row)) {
                self.current = group;
                self.show();
                self.columns.borrow_mut().show(1);
            }
        }

        let mut data = self.desk.store.borrow_mut();
        self.bindings.react(&mut data);
        if self.clear_cache.borrow_mut().was_clicked() {
            data.clear_picture_cache();
            self.desk.say("Picture cache cleared", None);
        }
        if self.trusted.borrow_mut().take_changed() {
            let now = self.trusted_now();
            let before = std::mem::replace(&mut data.settings.pictures_from, now);
            let gone = before.iter();
            let gone = gone.filter(|a| !data.settings.pictures_from.contains(a));
            let gone: Vec<_> = gone.cloned().collect();
            if gone.is_empty() {
                data.changed();
            } else {
                let undo = data.undoable(move |data| data.settings.pictures_from = before);
                let words = format!("{} is no longer trusted", gone.join(", "));
                self.desk.say(words, Some(undo));
            }
        }
        let prefs = &mut data.settings;
        let mut changed = false;
        let flags = [
            &mut prefs.desktop_alerts,
            &mut prefs.mail_alerts,
            &mut prefs.previews,
            &mut prefs.quiet_while_open,
            &mut prefs.sounds,
            &mut prefs.chat_previews,
            &mut prefs.note_previews,
            &mut prefs.group_mail,
            &mut prefs.remote_pictures,
        ];
        let switches = self.alerts.iter().chain([
            &self.chat_previews,
            &self.note_previews,
            &self.group_mail,
            &self.pictures,
        ]);
        for (control, flag) in switches.zip(flags) {
            let checked = control.borrow().is_checked();
            if checked != *flag {
                *flag = checked;
                changed = true;
            }
        }
        if let Some(volume) = self.volume.borrow_mut().take_committed() {
            prefs.volume = volume;
            changed = true;
        }
        for (field, minute) in self
            .quiet
            .iter()
            .zip([&mut prefs.quiet_from, &mut prefs.quiet_to])
        {
            if let Some(time) = field.borrow_mut().take_commit() {
                *minute = time;
                changed = true;
            }
        }
        if let Some(index) = self.presence.borrow_mut().take_changed() {
            data.people[ME].presence = PRESENCE[index];
            changed = true;
        }
        if self.online.borrow_mut().was_clicked()
            || self.offline.borrow().is_checked() == data.online
        {
            let online = !data.online;
            data.set_online(online);
        }
        for (service, link) in self.services.iter_mut().zip(&mut data.connections) {
            let clicked = service.action.borrow_mut().was_clicked();
            let next = match link.state {
                Link::Connected if clicked => Link::Paused,
                Link::Paused if clicked => Link::Connected,
                Link::SignedOut if clicked => Link::Connecting,
                Link::Connecting if clicked => Link::SignedOut,
                Link::Connecting => {
                    // The sample service replies after two seconds of simulated time.
                    if let Event::Tick { dt_ms } = event {
                        service.elapsed_ms += dt_ms;
                    }
                    if service.elapsed_ms < 2000. {
                        root.request_tick();
                        continue;
                    }
                    root.repaint();
                    self.desk.say(format!("Signed in to {}", link.name), None);
                    link.problem = None;
                    Link::Connected
                }
                _ => continue,
            };
            if next == Link::Connecting {
                root.request_tick();
            }
            link.state = next;
            changed = true;
        }
        if changed {
            data.changed();
        }
    }
    fn open(&mut self, _: &Target) {
        // A trusted image can enter the cache just by opening a message.
        self.refresh();
    }
    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        self.clear_cache
            .borrow_mut()
            .set_disabled(data.picture_cache.is_empty());
        put(
            &self.cache,
            FormRow::new("Picture cache", self.clear_cache.clone())
                .with_description(data.picture_cache.summary()),
        );
        self.offline.borrow_mut().set_checked(!data.online);
        if self.trusted_now() != data.settings.pictures_from {
            let mut field = self.trusted.borrow_mut();
            while field.remove(0).is_some() {}
            for sender in &data.settings.pictures_from {
                field.add(sender);
            }
            // Only what the person changes is told.
            field.take_changed();
        }
        if let Some(i) = PRESENCE.iter().position(|&p| p == data.me().presence) {
            self.presence.borrow_mut().set_selected(i);
        }
        if self.connections(&data)
            && (self.current == 2 || !self.search.borrow().value().is_empty())
        {
            self.filter();
        }
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() == 1
    }
}

fn is_address(text: &str) -> bool {
    text.split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'))
}

struct Binding {
    name: String,
    target: Target,
    default: Option<Keystroke>,
    key: Option<Keystroke>,
}
pub struct Shortcuts {
    actions: Vec<Binding>,
    recording: bool,
}
fn chord(c: char, shift: bool) -> Keystroke {
    Keystroke::new(
        Key::Character(c),
        Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            meta: cfg!(target_os = "macos"),
            shift,
            ..Default::default()
        },
    )
}
impl Default for Shortcuts {
    fn default() -> Self {
        let mut actions = vec![];
        let mut add = |name: &str, target, key| {
            actions.push(Binding {
                name: name.to_owned(),
                target,
                default: key,
                key,
            })
        };
        add(
            "Search Workplace",
            Target::Command("search"),
            Some(chord('k', false)),
        );
        add(
            "Open settings",
            Target::Place("settings"),
            Some(chord(',', false)),
        );
        for (id, name, letter) in COMMANDS {
            add(
                name,
                Target::Command(id),
                letter.chars().next().map(|c| chord(c, true)),
            );
        }
        for (i, &(id, name)) in PLACES[..8].iter().enumerate() {
            add(
                &format!("Go to {name}"),
                Target::Place(id),
                Some(chord(char::from(b'1' + i as u8), false)),
            );
        }
        Self {
            actions,
            recording: false,
        }
    }
}
impl Shortcuts {
    pub fn caption(&self, target: &Target) -> String {
        self.actions
            .iter()
            .find(|a| &a.target == target)
            .and_then(|a| a.key)
            .map(|k| k.display(Os::current()))
            .unwrap_or_default()
    }
    pub fn action(&self, key: Keystroke) -> Option<Target> {
        if self.recording {
            return None;
        }
        self.actions
            .iter()
            .find(|a| a.key == Some(key))
            .map(|a| a.target.clone())
    }
    fn conflict(&self, index: usize, k: Keystroke) -> Option<String> {
        if let Some((_, other)) = self
            .actions
            .iter()
            .enumerate()
            .find(|(i, a)| *i != index && a.key == Some(k))
        {
            return Some(format!("Already used by {}.", other.name));
        }
        let m = k.modifiers;
        if super::mail::command(k.key, m).is_some() {
            return Some("Already used in Mail.".into());
        }
        if (!m.ctrl && !m.alt && !m.meta && k.key.function_number().is_none())
            || (m.primary()
                && !m.alt
                && matches!(
                    k.key,
                    Key::Character('a' | 'x' | 'c' | 'v' | 'z' | 'y' | 's' | 'f' | 'w' | 'q')
                )
                && !m.shift)
        {
            return Some(
                "Choose a combination outside the standard editing and window shortcuts.".into(),
            );
        }
        None
    }
}
struct Bindings {
    choose: Shared<PickList>,
    record: Shared<ShortcutRecorder>,
}
impl Bindings {
    fn options(keys: &Shortcuts) -> Vec<String> {
        keys.actions
            .iter()
            .map(|a| {
                format!(
                    "{}  ·  {}",
                    a.name,
                    a.key
                        .map(|k| k.display(Os::current()))
                        .unwrap_or_else(|| "Unassigned".into())
                )
            })
            .collect()
    }
    fn recorder(a: &Binding) -> ShortcutRecorder {
        ShortcutRecorder::new(&a.name, a.key).with_suggestions(
            a.default
                .into_iter()
                .chain([chord('9', false), chord('0', false)]),
        )
    }
    fn new(keys: &Shortcuts) -> Self {
        let mut choose = PickList::new(Self::options(keys)).with_label("Command");
        choose.set_selected(0);
        Self {
            choose: shared(choose),
            record: shared(Self::recorder(&keys.actions[0])),
        }
    }
    fn react(&self, data: &mut Data) {
        let keys = &mut data.shortcuts;
        let mut choose = self.choose.borrow_mut();
        let mut record = self.record.borrow_mut();
        if let Some(i) = choose.take_changed() {
            *record = Self::recorder(&keys.actions[i]);
        }
        keys.recording = record.recording();
        if !record.take_changed() {
            return;
        }
        let i = choose.selected().unwrap_or_default();
        let value = record.value();
        if let Some(warning) = value.and_then(|k| keys.conflict(i, k)) {
            record.set_value(keys.actions[i].key);
            record.set_conflict(Some(&warning));
            return;
        }
        keys.actions[i].key = value;
        choose.set_options(Self::options(keys));
        choose.set_selected(i);
        data.changed();
    }
    fn items(&self, keys: &Shortcuts) -> Vec<Item> {
        let shortcut = |name: &str, key: String| {
            Item::new(
                name,
                Row::new()
                    .with_gap(space().s3)
                    .push_sized(Text::new(name), rest())
                    .push(Badge::new(&key)),
            )
            .aliases(&key)
        };
        let labels = Self::options(keys).join(" ");
        let mut rows = vec![
            Item::new(
                "Command",
                Column::new()
                    .with_gap(space().s3)
                    .push_sized(self.choose.clone(), rest())
                    .push_sized(self.record.clone(), rest()),
            )
            .aliases(&labels),
        ];
        for (name, key) in [
            ("Next control", "Tab"),
            ("Previous control", "Shift+Tab"),
            ("Open selection", "Enter"),
            ("Toggle a switch", "Space"),
            ("Close a menu", "Esc"),
        ] {
            rows.push(shortcut(name, key.into()));
        }
        for (name, key) in super::mail::shortcuts() {
            rows.push(shortcut(name, key));
        }
        rows
    }
}
