//! Local diagnostics. Reports count workspace items without copying their contents into the log.
use super::{data::*, parts::*, usage::count};
use rusty_gui::{prelude::*, untrusted::display_text};

struct Record(At, &'static str, String);
impl Record {
    fn line(&self) -> String {
        format!("{} · {} · {}", self.0.clock(), self.1, self.2)
    }
}

#[derive(Default)]
pub struct Diagnostics {
    memory: Vec<u32>,
    events: Vec<Record>,
}
pub fn sample() -> Diagnostics {
    Diagnostics {
        memory: vec![120, 122, 120, 128, 138, 154, 144, 140, 142, 146, 149, 144],
        events: [
            (13, "Info", "Workspace opened"),
            (15, "Info", "Search index ready"),
            (17, "Info", "Mail checked"),
            (19, "Warning", "Picture unavailable"),
            (20, "Info", "Picture loaded on retry"),
            (22, "Info", "Notes saved"),
            (24, "Info", "Sync complete"),
        ]
        .into_iter()
        .map(|(min, level, text)| Record(at(0, 10, min), level, text.into()))
        .collect(),
    }
}
impl Data {
    fn capture(&mut self) {
        let d = &mut self.console;
        let time = At(d.events.last().map_or(now(), |e| e.0).0 + 1);
        let mb = [148, 151, 149, 143, 142, 145][d.memory.len() % 6];
        d.memory.push(mb);
        let status = if self.online { "Online" } else { "Offline" };
        d.events.push(Record(
            time,
            "Info",
            format!("Snapshot taken · {mb} MB · {status}"),
        ));
        self.changed();
    }
}

pub struct Console {
    desk: Desk,
    columns: Shared<PageColumns>,
    report: Shared<PickList>,
    refresh: Shared<Button>,
    table: Shared<Table>,
    body: Slot,
    panes: Shared<PaneGrid>,
    toggle: Shared<Button>,
    hidden: bool,
    tabs: Shared<SegmentedControl>,
    phone: Shared<Pages>,
    filter: Shared<SearchField>,
    log: Shared<LogView>,
    records: Slot,
    seen: usize,
}
impl Console {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let report = shared(
            PickList::new([
                "Overview",
                "Memory",
                "Network",
                "Mail",
                "Data",
                "Threads",
                "Extensions",
            ])
            .with_label("Report"),
        );
        report.borrow_mut().set_selected(0);
        let refresh = shared(Button::new("Refresh"));
        let toggle = shared(Button::new("Hide log").with_variant(ButtonVariant::Ghost));
        let filter = shared(
            SearchField::new()
                .with_label("Filter events")
                .with_placeholder("Filter events"),
        );
        let records = slot(Space::fill());
        let log_side = shared(page(
            Column::new()
                .with_gap(s.s3)
                .push(SectionTitle::new("Event log"))
                .push_sized(filter.clone(), rest())
                .push_sized(records.clone(), Sizing::fill()),
            820.,
        ));
        let body = slot(Space::fill());
        let report_side = |wide| {
            let mut tools = Row::new()
                .with_gap(s.s2)
                .with_align(Alignment::Center)
                .push_sized(report.clone(), rest());
            if wide {
                tools = tools.push(toggle.clone());
            }
            Column::new()
                .with_gap(0.)
                .push_sized(padded(tools, s.s5, s.s2), rest())
                .push_sized(body.clone(), Sizing::fill())
        };
        let mut panes = PaneGrid::new(report_side(true));
        let first = panes.first_pane();
        if let Some(log) = panes.split(first, Axis::Horizontal, log_side.clone()) {
            for pane in [first, log] {
                panes.set_limits(
                    pane,
                    Limits {
                        min: Size::new(s.s8 * 9., s.s8 * 5.),
                        ..Limits::NONE
                    },
                );
            }
            panes.size_to(log, Axis::Horizontal, s.s8 * 12.);
        }
        let panes = shared(panes);
        let tabs = shared(
            SegmentedControl::new(vec![
                SegmentOption::new("inspect", "Inspect"),
                SegmentOption::new("log", "Log"),
            ])
            .with_label("Console view"),
        );
        let phone = shared(
            Pages::new()
                .push("inspect", report_side(false))
                .push("log", log_side),
        );
        let narrow = Column::new()
            .with_gap(0.)
            .push_sized(padded(tabs.clone(), s.s5, s.s2), rest())
            .push_sized(phone.clone(), Sizing::fill());
        let columns = beyond(
            PageColumn::new("Developer console", Responsive::new(narrow, panes.clone()))
                .with_tools(refresh.clone()),
        );
        (
            Self {
                desk,
                columns: columns.clone(),
                report,
                refresh,
                body,
                table: shared(Table::new(vec![], vec![])),
                panes,
                toggle,
                hidden: false,
                tabs,
                phone,
                filter,
                log: shared(LogView::new()),
                records,
                seen: 0,
            },
            columns,
        )
    }

    fn inspect(&self, data: &Data) {
        let d = &data.console;
        let s = space();
        let active = data
            .extensions
            .iter()
            .filter(|e| e.installed && e.on)
            .count();
        let total = |n: usize| count(n as u64);
        let status = if data.online { "Online" } else { "Offline" };
        let mb = d.memory.last().copied().unwrap_or_default();
        let mut rows = vec![];
        let mut add = |name: &str, value: String, detail: String| {
            rows.push(TableRow::new(
                rows.len().to_string(),
                vec![display_text(name).into_owned(), value, detail],
            ));
        };
        let view = self.report.borrow().selected().unwrap_or(0);
        let (title, headers) = match view {
            1 => {
                for (name, amount) in [
                    ("Pictures", 48),
                    ("Search", 32),
                    ("Messages", 24),
                    ("Other", mb.saturating_sub(104)),
                ] {
                    add(
                        name,
                        format!("{amount} MB"),
                        format!("{:.0}%", 100. * amount as f32 / mb.max(1) as f32),
                    );
                }
                ("Memory use", ["Category", "Size", "Share"])
            }
            2 => {
                for (service, delay) in [
                    ("Files", "82 ms"),
                    ("Mail", "36 ms"),
                    ("Calendar", "45 ms"),
                    ("Assistant", "210 ms"),
                ] {
                    add(
                        service,
                        status.into(),
                        if data.online { delay } else { "—" }.into(),
                    );
                }
                ("Service requests", ["Service", "Status", "Latency"])
            }
            3 => {
                for f in &data.folders {
                    add(
                        &f.name,
                        total(data.mails.iter().filter(|m| m.folder == f.id).count()),
                        total(data.unread_in(f.id)),
                    );
                }
                ("Mail folders", ["Folder", "Messages", "Unread"])
            }
            4 => {
                for (name, n, source) in [
                    ("Notes", data.notes.len(), "Editor"),
                    ("Files", data.files.len(), "Library"),
                    ("Events", data.events.len(), "Calendar"),
                    ("People", data.people.len(), "Directory"),
                    (
                        "Trash",
                        data.mails.iter().filter(|m| m.folder == "trash").count(),
                        "Mail",
                    ),
                ] {
                    add(name, total(n), source.into());
                }
                ("Stored records", ["Collection", "Records", "Source"])
            }
            5 => {
                for (worker, n) in [
                    ("Mail sync", usize::from(data.waiting_mail.is_some())),
                    ("Replies", data.coming.len()),
                    (
                        "Assistant",
                        data.threads.iter().filter(|t| !t.coming.is_empty()).count(),
                    ),
                ] {
                    add(
                        worker,
                        total(n),
                        if n == 0 {
                            "Idle"
                        } else if data.online {
                            "Ready"
                        } else {
                            "Paused"
                        }
                        .into(),
                    );
                }
                ("Worker threads", ["Worker", "Queued", "State"])
            }
            6 => {
                for e in data.extensions.iter().filter(|e| e.installed) {
                    add(
                        e.name,
                        if e.on { "On" } else { "Off" }.into(),
                        total(data.extension_storage.log(e.id).len()),
                    );
                }
                ("Installed extensions", ["Extension", "State", "Events"])
            }
            _ => {
                add("Network", status.into(), "Sync".into());
                add("Inbox", total(data.unread_in("inbox")), "Unread".into());
                add("Chat", total(data.unread_chats()), "Unread".into());
                add("Assistant", total(data.questions()), "Waiting".into());
                add("Extensions", total(active), "Running".into());
                ("Workspace activity", ["Area", "Current", "Measure"])
            }
        };
        let mut content = Column::new().with_gap(s.s3).push(SectionTitle::new(title));
        if view <= 1 {
            let at = d.events.last().map_or(now(), |e| e.0);
            let recent = &d.memory[d.memory.len().saturating_sub(12)..];
            let plot = Sparkline::new(recent.iter().map(|&n| Some(n as f32)).collect())
                .with_label("Memory in megabytes");
            content = content.push_sized(
                StatTile::new("Memory", format!("{mb} MB"))
                    .with_caption(format!("Last {} minutes · {}", recent.len(), at.clock()))
                    .with_sparkline(plot),
                rest(),
            );
        }
        let cols = headers
            .map(|name| TableColumn::new(name, name).with_sortable(true))
            .to_vec();
        let mut table = Table::new(cols, rows).with_label(title);
        if let Some(sort) = self
            .table
            .borrow()
            .sort()
            .filter(|_| self.seen != d.events.len())
        {
            table = table.with_sort(Some(sort));
        }
        *self.table.borrow_mut() = table;
        put(
            &self.body,
            Scrollable::new(page(content.push_sized(self.table.clone(), rest()), 940.)),
        );
    }
    fn events(&mut self, data: &Data, reset: bool) {
        let query = self.filter.borrow().value().trim().to_lowercase();
        let all = &data.console.events;
        let matches = |e: &Record| query.is_empty() || e.line().to_lowercase().contains(&query);
        let mut log = self.log.borrow_mut();
        let start = if reset { 0 } else { self.seen };
        let records = all
            .iter()
            .enumerate()
            .skip(start)
            .filter(|(_, e)| matches(e))
            .map(|(i, e)| LogRecord::new(i.to_string(), e.0.clock(), e.1, &e.2));
        if reset {
            log.set_records(records);
        } else {
            log.append(records);
        }
        self.seen = all.len();
        let mut indices = all.iter().enumerate().filter(|(_, e)| matches(e));
        if let Some((i, _)) = indices.next() {
            if reset && indices.next().is_none() {
                log.reveal(&i.to_string());
            }
            put(&self.records, self.log.clone());
        } else {
            put(
                &self.records,
                EmptyState::new("No matching events", "Try another search."),
            );
        }
    }
}
impl Screen for Console {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.refresh();
    }
    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        self.inspect(&data);
        if self.seen != data.console.events.len() {
            self.events(&data, self.seen == 0);
        }
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.toggle.borrow_mut().was_clicked() {
            let mut grid = self.panes.borrow_mut();
            let first = grid.first_pane();
            grid.toggle_maximize(first);
            self.hidden = !self.hidden;
            self.toggle
                .borrow_mut()
                .set_label(if self.hidden { "Show log" } else { "Hide log" });
            root.repaint();
        }
        if self.tabs.borrow_mut().take_changed() {
            self.phone
                .borrow_mut()
                .show(self.tabs.borrow().selected().unwrap_or("inspect"));
            root.repaint();
        }
        if self.refresh.borrow_mut().was_clicked() {
            self.desk.store.borrow_mut().capture();
            root.repaint();
        }
        if self.report.borrow_mut().take_changed().is_some() {
            self.inspect(&self.desk.store.borrow());
            root.repaint();
        }
        if self.filter.borrow_mut().take_changed() {
            let store = self.desk.store.clone();
            self.events(&store.borrow(), true);
            root.repaint();
        }
        let table = self.table.borrow_mut().take_activated_id();
        if let Some(key) = table {
            let table = self.table.borrow();
            if let Some(row) = table.rows().iter().find(|r| r.id == key) {
                self.desk.ask(
                    "reading",
                    Dialog::new(&row.cells[0]).with_body(row.cells[1..].join(" · ")),
                );
            }
        }
        if let Some(action) = self.log.borrow_mut().take_action() {
            let key = match &action {
                LogAction::Copy(k) | LogAction::Details(k) => k,
            };
            let data = self.desk.store.borrow();
            let Some(e) = key
                .parse::<usize>()
                .ok()
                .and_then(|i| data.console.events.get(i))
            else {
                return;
            };
            if matches!(action, LogAction::Copy(_)) {
                #[cfg(test)]
                let mut clipboard = MemoryClipboard::new();
                #[cfg(not(test))]
                let mut clipboard = SystemClipboard::new();
                if clipboard.write_text(&e.line()).is_ok() {
                    self.desk.say("Event copied", None);
                } else {
                    self.desk.trouble("Could not copy the event.");
                }
            } else {
                self.desk.ask(
                    "event-details",
                    Dialog::new("Event details").with_body(e.line()),
                );
            }
        }
    }
}
