//! The extension store. Downloads and the failed start of Quick polls are simulated locally.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

type Id = &'static str;

impl Data {
    pub(super) fn extension_updates(&self) -> usize {
        self.extensions
            .iter()
            .filter(|e| e.installed && e.newer.is_some())
            .count()
    }

    fn extension(&self, id: Id) -> Option<&Extension> {
        self.extensions.iter().find(|e| e.id == id)
    }

    fn change_extension(&mut self, id: Id, change: impl FnOnce(&mut Extension)) {
        if let Some(e) = self.extensions.iter_mut().find(|e| e.id == id) {
            change(e);
            self.changed();
        }
    }

    fn remove_extension(&mut self, id: Id) -> Option<u64> {
        let e = self
            .extensions
            .iter_mut()
            .find(|e| e.id == id && e.installed)?;
        let before = e.clone();
        e.installed = false;
        e.on = false;
        Some(self.undoable(move |data| {
            if let Some(e) = data
                .extensions
                .iter_mut()
                .find(|e| e.id == id && !e.installed)
            {
                *e = before;
            }
        }))
    }
}

// Two illustrations of the feature, also described for a reader without pictures.
fn previews(id: Id) -> Grid {
    let pictures = match id {
        "timer" => [
            (
                "High water",
                "M12 58 Q60 -10 108 58 M12 66 H108 M60 24 V66 M55 29 L60 24 L65 29",
            ),
            (
                "Low water",
                "M12 24 Q60 92 108 24 M12 66 H108 M60 18 V58 M55 53 L60 58 L65 53",
            ),
        ],
        "polls" => [
            (
                "Single choice",
                "M20 20 H90 M20 40 H54 M20 60 H74 M98 39 L102 44 L111 33",
            ),
            (
                "Live results",
                "M16 64 H104 M24 64 V32 H40 V64 M52 64 V14 H68 V64 M80 64 V44 H96 V64",
            ),
        ],
        "labels" => [
            (
                "Sheet of labels",
                "M16 12 H104 V68 H16 Z M60 12 V68 M16 40 H104 M26 26 H48 M70 26 H92 M26 54 H48 M70 54 H92",
            ),
            (
                "Shelf tag",
                "M14 20 H80 L102 40 L80 60 H14 Z M28 30 V50 M34 30 V50 M44 30 V50 M50 30 V50 M56 30 V50 M66 30 V50 M82 40 h2",
            ),
        ],
        "translate" => [
            (
                "Parallel notes",
                "M14 16 H106 V64 H14 Z M60 16 V64 M24 30 H48 M24 40 H42 M72 30 H94 M72 40 H96 M72 50 H84",
            ),
            (
                "Linked edits",
                "M18 30 H96 L86 20 M102 50 H24 L34 60 M94 30 L86 40 M24 50 L34 40",
            ),
        ],
        "budget" => [
            (
                "Price list",
                "M14 12 H106 V68 H14 Z M14 30 H106 M14 48 H106 M68 12 V68 M80 21 H94 M80 39 H94 M80 58 H94",
            ),
            (
                "Spending limit",
                "M14 20 H106 M14 64 L38 46 L52 54 L84 28 L100 34 M84 28 V12",
            ),
        ],
        "sound" => [
            (
                "Room levels",
                "M16 35 V45 M27 25 V55 M38 32 V48 M49 14 V66 M60 20 V60 M71 30 V50 M82 22 V58 M93 28 V52 M104 34 V46",
            ),
            (
                "Peak reading",
                "M16 60 A44 44 0 0 1 104 60 Z M60 60 L82 32 M28 48 L35 50 M60 24 V31",
            ),
        ],
        "minutes" => [
            (
                "Meeting notes",
                "M34 10 H70 L86 26 V70 H34 Z M70 10 V26 H86 M46 36 H74 M46 46 H74 M46 56 H60",
            ),
            (
                "Next steps",
                "M20 20 l5 5 10 -12 M46 20 H98 M20 40 l5 5 10 -12 M46 40 H90 M20 60 h12 M46 60 H74",
            ),
        ],
        _ => [
            (
                "Floor plan",
                "M14 12 H106 V68 H14 Z M56 12 V42 M56 56 V68 M56 40 H76 M88 40 H106",
            ),
            (
                "Room marker",
                "M60 68 Q20 20 60 12 Q100 20 60 68 Z M53 32 A7 7 0 1 0 67 32 A7 7 0 1 0 53 32",
            ),
        ],
    };
    let s = space();
    let mut grid = Grid::new(2).with_gap(s.s3);
    for (title, path) in pictures {
        let source = format!(
            r#"<svg width="120" height="80" viewBox="0 0 120 80" fill="currentColor">
            <rect width="120" height="80" opacity=".09"/>
            <path d="{path}" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>"#
        );
        if let Ok(doc) = SvgDocument::parse(&source) {
            let picture = Svg::new(doc.into(), title)
                .with_tint(SvgTint::Info)
                .with_size(Size::new(s.s8 * 12., s.s8 * 8.));
            grid = grid.push(
                Column::new()
                    .with_gap(s.s2)
                    .push_sized(picture, rest())
                    .push(Text::new(title).tone(Tone::Neutral)),
            );
        }
    }
    grid
}

fn history(e: &Extension) -> Timeline {
    let change = match e.id {
        "timer" => "Remember your harbour",
        "polls" => "See results as votes arrive",
        "labels" => "Print a single shelf tag",
        "translate" => "Keep edits in step",
        "budget" => "Warn before the limit",
        "sound" => "Show the peak level",
        "minutes" => "List next steps",
        _ => "Mark rooms on a plan",
    };
    let mut events = vec![
        TimelineEvent::new(format!("May · {change}"), ActivityState::Done),
        TimelineEvent::new("March · First release", ActivityState::Done),
    ];
    if e.id == "timer" {
        events.insert(
            0,
            TimelineEvent::new("June · Show low water", ActivityState::Done),
        );
    }
    Timeline::new(events).with_label("Release history")
}

// Eight chunks arrive from the sample store.
const CHUNK_MS: f32 = 200.;
const DOWNLOAD_MS: f32 = CHUNK_MS * 8.;

struct Download {
    id: Id,
    elapsed: f32,
    bar: Shared<ProgressBar>,
    interrupt: bool,
}

/// Shared by Home, the store and the panel. A test or restart can finish
/// while the person is looking at Home.
#[derive(Clone, Copy, Debug)]
pub enum State {
    Ready,
    Failed,
    Checking {
        label: &'static str,
        done: &'static str,
        remaining: f32,
    },
}

impl Extension {
    fn failed(&self) -> bool {
        self.installed && self.on && matches!(self.state, State::Failed)
    }
    pub fn panel_offer(&self) -> Option<&'static str> {
        if !self.installed || !self.on || !matches!(self.state, State::Ready) {
            return None;
        }
        match self.id {
            "timer" => Some("Rising toward high water · 3.8 m"),
            "polls" => Some("Best day to meet · Voting closed"),
            _ => None,
        }
    }
}

impl Data {
    fn checking_extension(&self) -> bool {
        self.extensions
            .iter()
            .any(|e| matches!(e.state, State::Checking { .. }))
    }
}

pub fn advance_check(desk: &Desk, root: &mut Root, event: &Event) {
    let Event::Tick { dt_ms } = event else { return };
    let mut data = desk.store.borrow_mut();
    for ext in &mut data.extensions {
        let State::Checking {
            remaining, done, ..
        } = &mut ext.state
        else {
            continue;
        };
        *remaining -= dt_ms;
        if *remaining > 0. {
            root.request_tick();
            return;
        }
        let (id, name, done) = (ext.id, ext.name, *done);
        ext.state = State::Ready;
        data.extension_storage.record(id, done, false);
        data.changed();
        desk.say(format!("{name} · {done}"), None);
        root.repaint();
        return;
    }
}

pub struct Extensions {
    test: Shared<Button>,
    restart: Shared<Button>,
    desk: Desk,
    columns: Shared<PageColumns>,
    check: Shared<Button>,
    update_all: Shared<Button>,
    retry_update: Shared<Button>,
    checking: Option<f32>,
    checked: bool,
    interrupted: Option<Id>,
    progress: Shared<ProgressBar>,
    search: Shared<SearchField>,
    kind: Shared<PickList>,
    kinds: Vec<Id>,
    results: Slot,
    cards: Vec<(Id, Shared<Card>)>,
    empty: Shared<EmptyState>,
    detail: Slot,
    selected: Option<Id>,
    install: Shared<Button>,
    update: Shared<Button>,
    retry: Shared<Button>,
    enable: Shared<Button>,
    disable: Shared<Button>,
    panel: Shared<Button>,
    settings: Shared<Button>,
    log: Shared<Button>,
    storage: Shared<Button>,
    remove: Shared<Button>,
    cancel: Shared<Button>,
    downloads: Vec<Download>,
}

impl Extensions {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let search = shared(
            SearchField::new()
                .with_label("Search extensions")
                .with_placeholder("Search extensions"),
        );
        let mut kinds: Vec<_> = desk
            .store
            .borrow()
            .extensions
            .iter()
            .map(|e| e.kind)
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds.insert(0, "All kinds");
        let kind = shared(PickList::new(kinds.clone()).with_label("Extension kind"));
        let results = slot(Space::fill());
        let detail = slot(Space::fill());
        let filters = Grid::fitting(212.)
            .with_gap(s.s2)
            .push(search.clone())
            .push(kind.clone());
        let check = shared(Button::new("Refresh"));
        let store = Column::new()
            .with_gap(s.s4)
            .push_sized(
                Row::new()
                    .with_align(Alignment::Center)
                    .with_gap(s.s2)
                    .push_sized(PageHeader::new("Extensions"), rest())
                    .push(check.clone()),
                rest(),
            )
            .push_sized(filters, rest())
            .push_sized(results.clone(), rest());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Extensions", Scrollable::new(page(store, 1_080.)))
                        .without_header()
                        .with_width(360., 716., 1_120.),
                )
                .column(
                    PageColumn::new("Extension details", detail.clone())
                        .without_header()
                        .with_width(380., 480., 760.),
                ),
        );
        let screen = Self {
            desk,
            columns: columns.clone(),
            check,
            update_all: shared(Button::new("Update all")),
            retry_update: shared(Button::new("Retry update")),
            checking: None,
            checked: false,
            interrupted: None,
            progress: shared(ProgressBar::new(0., DOWNLOAD_MS).with_label("Update progress")),
            search,
            kind,
            kinds,
            results,
            cards: vec![],
            empty: shared(
                EmptyState::new("No matches", "Try another name or kind.")
                    .with_action("Clear filters"),
            ),
            detail,
            selected: None,
            test: shared(Button::new("Test extension")),
            restart: shared(Button::new("Restart")),
            install: main_button("Install"),
            update: main_button("Update"),
            retry: main_button("Try again"),
            enable: shared(Button::new("Turn on")),
            disable: shared(Button::new("Turn off")),
            panel: shared(Button::new("Open panel")),
            settings: shared(Button::new("Extension settings")),
            log: shared(Button::new("View log")),
            storage: shared(Button::new("Manage storage")),
            remove: shared(Button::new("Remove").with_variant(ButtonVariant::Danger)),
            cancel: shared(Button::new("Cancel")),
            downloads: vec![],
        };
        (screen, columns)
    }

    pub fn show(&mut self, id: Id) {
        self.selected = Some(id);
        self.columns.borrow_mut().show(1);
        self.read();
    }

    fn status(&self, e: &Extension) -> &'static str {
        if let State::Checking { label, .. } = e.state {
            return label;
        }
        if self.downloads.iter().any(|d| d.id == e.id) {
            if e.installed {
                "Updating"
            } else {
                "Installing"
            }
        } else if e.failed() {
            "Failed to load"
        } else if !e.installed {
            "Available"
        } else if !e.on {
            "Off"
        } else if e.newer.is_some() {
            "Update available"
        } else {
            "On"
        }
    }

    fn read(&self) {
        let data = self.desk.store.borrow();
        let Some(e) = self.selected.and_then(|id| data.extension(id)) else {
            self.columns.borrow_mut().show(0);
            self.columns.borrow_mut().set_hidden(1, true);
            put(&self.detail, Space::fill());
            return;
        };
        let s = space();
        self.columns.borrow_mut().set_hidden(1, false);
        let by = format!("{}  ·  {}", e.author, e.kind);
        let mut details = Column::new()
            .with_gap(s.s4)
            .push_sized(PageHeader::new(e.name).with_subtitle(by), rest())
            .push_sized(Text::new(e.about), rest());
        if e.failed() {
            details = details.push_sized(
                Notice::new(
                    "Quick polls failed to load",
                    "The chat service did not respond. Try loading it again.",
                )
                .with_tone(Tone::Danger),
                rest(),
            );
        } else if e.installed {
            let state = if e.on { "On" } else { "Off" };
            let label = if e.newer.is_some() && !self.downloads.iter().any(|d| d.id == e.id) {
                format!("{state}  ·  Update available")
            } else {
                format!("Installed  ·  {state}")
            };
            details = details.push(Badge::new(label));
        }
        if !data.online {
            details = details.push_sized(
                Notice::new("Offline", "Reconnect to install or update extensions."),
                rest(),
            );
        }
        let mut access = Column::new()
            .with_gap(s.s2)
            .push(SectionTitle::new("Permissions"));
        if e.asks.is_empty() {
            access = access.push(Text::new("No access needed."));
        }
        for ask in e.asks {
            access = access.push_sized(Text::new(*ask), rest());
        }
        details = details.push_sized(access, rest());
        if let State::Checking { label, .. } = e.state {
            details = details.push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .with_align(Alignment::Center)
                    .push(ProgressRing::new(None).with_label(label))
                    .push(Text::new(label)),
                rest(),
            );
        } else if let Some(d) = self.downloads.iter().find(|d| d.id == e.id) {
            details = details
                .push(Text::new(self.status(e)))
                .push_sized(d.bar.clone(), rest())
                .push(self.cancel.clone());
        } else {
            let mut actions = WrapRow::new().with_gap(s.s2);
            if e.installed {
                if e.failed() && data.online {
                    actions = actions.push(self.retry.clone());
                } else if data.online && e.newer.is_some() {
                    actions = actions.push(self.update.clone());
                }
                if e.panel_offer().is_some() {
                    actions = actions.push(self.panel.clone());
                }
                if e.on && !e.failed() && !data.checking_extension() && self.downloads.is_empty() {
                    actions = actions.push(self.test.clone()).push(self.restart.clone());
                }
                actions = actions
                    .push(if e.on {
                        self.disable.clone()
                    } else {
                        self.enable.clone()
                    })
                    .push(self.settings.clone())
                    .push(self.log.clone())
                    .push(self.storage.clone())
                    .push(self.remove.clone());
            } else if data.online {
                actions = actions.push(self.install.clone());
            }
            if e.installed || data.online {
                details = details.push_sized(actions, rest());
            }
        }
        let detail = details
            .push_sized(Rule::horizontal(), rest())
            .push_sized(previews(e.id), rest())
            .push(SectionTitle::new("Release history"))
            .push_sized(history(e), rest());
        put(&self.detail, Scrollable::new(page(detail, 640.)));
    }

    fn download(&mut self, id: Id, batch: bool) {
        let data = self.desk.store.borrow();
        let Some(e) = data.extension(id) else { return };
        if !data.online
            || (e.installed && e.newer.is_none())
            || self.downloads.iter().any(|job| job.id == id)
        {
            return;
        }
        let verb = if e.installed {
            "Updating"
        } else {
            "Installing"
        };
        let label = format!("{verb} {}", e.name);
        self.downloads.push(Download {
            id,
            elapsed: 0.,
            bar: shared(ProgressBar::new(0., DOWNLOAD_MS).with_label(label)),
            // The sample store loses one package on the first batch.
            interrupt: batch && id == "polls",
        });
        self.progress.borrow_mut().set_value(0.);
        if self.interrupted == Some(id) {
            self.interrupted = None;
        }
    }

    fn catalog(&mut self) {
        if !self.desk.store.borrow().online {
            return;
        }
        if self.check.borrow_mut().was_clicked() && self.downloads.is_empty() {
            self.checking = Some(0.);
            self.refresh();
        }
        if self.desk.store.borrow().checking_extension() {
            return;
        }
        if self.update_all.borrow_mut().was_clicked() {
            let ids: Vec<_> = self
                .desk
                .store
                .borrow()
                .extensions
                .iter()
                .filter(|e| e.installed && e.newer.is_some())
                .map(|e| e.id)
                .collect();
            for id in ids {
                self.download(id, true);
            }
            self.refresh();
        }
        if self.retry_update.borrow_mut().was_clicked() {
            if let Some(id) = self.interrupted {
                self.download(id, false);
                self.refresh();
            }
        }
    }

    fn summary(&self, data: &Data) -> Column {
        let s = space();
        let mut row = Row::new().with_gap(s.s2).with_align(Alignment::Center);
        let content = Column::new().with_gap(s.s3);
        if !data.online {
            return content
                .push_sized(Notice::new("Offline", "Browsing saved extensions."), rest());
        }
        if !self.downloads.is_empty() {
            return content.push_sized(self.progress.clone(), rest());
        }
        if self.checking.is_some() {
            return content.push(Text::new("Checking for updates").tone(Tone::Neutral));
        }
        if let Some(e) = self
            .interrupted
            .and_then(|id| data.extension(id))
            .filter(|e| e.installed && e.newer.is_some())
        {
            row = row
                .push_sized(
                    Text::new(format!("{} could not update", e.name)).tone(Tone::Danger),
                    rest(),
                )
                .push(self.retry_update.clone());
        } else {
            let count = data.extension_updates();
            if count == 0 {
                return if self.checked {
                    content.push(Text::new("All up to date").tone(Tone::Neutral))
                } else {
                    content
                };
            }
            let noun = if count == 1 { "update" } else { "updates" };
            let label = if self.checked {
                format!("{count} {noun} found")
            } else {
                format!("{count} {noun} available")
            };
            row = row
                .push_sized(Text::new(label).tone(Tone::Neutral), rest())
                .push(self.update_all.clone());
        }
        content.push_sized(row, rest())
    }

    fn advance(&mut self, root: &mut Root, event: &Event) {
        if let Some(elapsed) = &mut self.checking {
            if let Event::Tick { dt_ms } = event {
                *elapsed += dt_ms;
            }
            if *elapsed >= CHUNK_MS * 5. {
                self.checking = None;
                self.checked = true;
                self.refresh();
                root.repaint();
            } else {
                root.request_tick();
            }
        }
        if self.downloads.is_empty() || !self.desk.store.borrow().online {
            return;
        }
        if let Event::Tick { dt_ms } = event {
            let mut data = self.desk.store.borrow_mut();
            self.downloads.retain_mut(|job| {
                job.elapsed += dt_ms;
                let received = (job.elapsed / CHUNK_MS).floor() * CHUNK_MS;
                job.bar.borrow_mut().set_value(received);
                if job.elapsed < DOWNLOAD_MS {
                    return true;
                }
                if job.interrupt {
                    self.interrupted = Some(job.id);
                    data.extension_storage
                        .record(job.id, "Update interrupted", true);
                    data.changed();
                    return false;
                }
                self.checked = true;
                let installed = data.extension(job.id).is_some_and(|e| e.installed);
                data.extension_storage.record(
                    job.id,
                    if installed {
                        "Update completed"
                    } else {
                        "Installed"
                    },
                    false,
                );
                data.change_extension(job.id, |e| {
                    e.state = State::Ready;
                    if let Some(next) = e.newer.take() {
                        e.version = next;
                    }
                    if !e.installed {
                        e.installed = true;
                        e.on = true;
                    }
                });
                false
            });
            if let Some(last) = self.downloads.last() {
                self.progress.borrow_mut().set_value(last.elapsed);
            }
            root.repaint();
        }
        if !self.downloads.is_empty() {
            root.request_tick();
        }
    }
}

impl Screen for Extensions {
    fn react(&mut self, root: &mut Root, event: &Event) {
        self.catalog();
        if self.empty.borrow_mut().was_clicked() {
            self.search.borrow_mut().set_value("");
            self.kind.borrow_mut().set_selected(0);
            self.refresh();
        }
        let filtered = self.search.borrow_mut().take_changed()
            | self.kind.borrow_mut().take_changed().is_some();
        if filtered {
            self.selected = None;
            self.refresh();
        }
        let chosen = self
            .cards
            .iter()
            .find(|(_, card)| card.borrow_mut().was_clicked())
            .map(|(id, _)| *id);
        if let Some(id) = chosen {
            self.show(id);
        }
        if let Some(id) = self.selected {
            for (button, page) in [
                (&self.panel, "extension-panel"),
                (&self.settings, "extension-settings"),
                (&self.log, "extension-log"),
                (&self.storage, "extension-storage"),
            ] {
                if !button.borrow_mut().was_clicked() {
                    continue;
                }
                if let Some(index) = self
                    .desk
                    .store
                    .borrow()
                    .extensions
                    .iter()
                    .position(|e| e.id == id)
                {
                    self.desk.go(Target::Page(page, index as u64));
                }
                return;
            }
            for (button, label, done) in [
                (&self.test, "Testing", "Test passed"),
                (&self.restart, "Restarting", "Restarted"),
            ] {
                if button.borrow_mut().was_clicked() {
                    self.desk.store.borrow_mut().change_extension(id, |e| {
                        e.state = State::Checking {
                            label,
                            done,
                            remaining: 1600.,
                        }
                    });
                    root.request_tick();
                }
            }
            if self.remove.borrow_mut().was_clicked() {
                let mut data = self.desk.store.borrow_mut();
                if let Some(token) = data.remove_extension(id) {
                    if let Some(e) = data.extension(id) {
                        self.desk.say(format!("{} removed", e.name), Some(token));
                    }
                }
            }
            let retry = self.retry.borrow_mut().was_clicked();
            let on = self.enable.borrow_mut().was_clicked() || retry;
            if on || self.disable.borrow_mut().was_clicked() {
                let mut data = self.desk.store.borrow_mut();
                data.extension_storage.record(
                    id,
                    if on { "Turned on" } else { "Turned off" },
                    false,
                );
                data.change_extension(id, |e| {
                    e.on = on;
                    e.state = State::Ready;
                });
            }
            if self.install.borrow_mut().was_clicked() || self.update.borrow_mut().was_clicked() {
                self.download(id, false);
                self.refresh();
            }
            if self.cancel.borrow_mut().was_clicked() {
                self.downloads.retain(|job| job.id != id);
                self.refresh();
            }
        }
        self.advance(root, event);
    }

    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        if !data.online {
            self.checking = None;
        }
        if !data.online && !self.downloads.is_empty() {
            self.downloads.clear();
            self.desk
                .trouble("Download stopped. Reconnect and try again.");
        }
        self.update_all
            .borrow_mut()
            .set_disabled(data.checking_extension());
        self.retry_update
            .borrow_mut()
            .set_disabled(data.checking_extension());
        self.check
            .borrow_mut()
            .set_disabled(!data.online || self.checking.is_some() || !self.downloads.is_empty());
        let query = self.search.borrow().value().trim().to_lowercase();
        let kind = self.kind.borrow().selected().unwrap_or(0);
        let mut grid = Grid::fitting(320.).with_gap(space().s3);
        self.cards.clear();
        for e in &data.extensions {
            if kind != 0 && self.kinds[kind] != e.kind {
                continue;
            }
            if !query.is_empty()
                && ![e.name, e.author, e.about, e.kind]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&query))
            {
                continue;
            }
            let card = shared(
                Card::new()
                    .with_variant(CardVariant::Dense)
                    .with_action(true)
                    .with_title(e.name)
                    .with_avatar(Avatar::new(e.name))
                    .with_subtitle(e.about)
                    .with_subtitle_lines(3)
                    .with_aside_badge(e.kind)
                    .with_footer_text(format!("{}  ·  {}", self.status(e), e.author)),
            );
            grid = grid.push(card.clone());
            self.cards.push((e.id, card));
        }
        let mut content = self.summary(&data);
        if data.extensions.is_empty() {
            content = content.push_sized(
                EmptyState::new("No extensions yet", "New extensions will appear here."),
                rest(),
            );
        } else if self.cards.is_empty() {
            content = content.push_sized(self.empty.clone(), rest());
        } else {
            content = content.push_sized(grid, rest());
        }
        put(&self.results, content);
        if !self.cards.iter().any(|(id, _)| Some(*id) == self.selected) {
            self.selected = self.cards.first().map(|(id, _)| *id);
        }
        self.read();
    }

    fn deep(&self) -> bool {
        self.columns.borrow().shown() == 1
    }
}
