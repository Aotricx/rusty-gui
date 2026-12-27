//! Account for the actual file entries, including copies and items brought back with Undo.
use super::{data::*, parts::*, sharing::centered};
use rusty_gui::prelude::*;

const PROOFS: &str = "Print proofs.zip";
const PROOF_BYTES: u64 = 2_500_000;

#[derive(Default)]
pub struct Quota {
    limit: u64,
    proofs: Option<u64>,
}

pub fn sample(data: &mut Data) {
    data.quota.limit = 25_000_000;
    data.files.push(Entry {
        id: 451,
        parent: Some(402),
        name: "Opening film.mov".into(),
        what: Stored::Other,
        bytes: 14_049_580,
        changed: at(-8, 10, 30),
        by: 4,
    });
}

impl Data {
    fn used(&self) -> u64 {
        self.files
            .iter()
            .fold(0u64, |n, f| n.saturating_add(f.bytes))
    }
    pub fn can_store(&self, bytes: u64) -> bool {
        self.quota.limit.saturating_sub(self.used()) >= bytes
    }
    fn has_proofs(&self) -> bool {
        self.quota.proofs.is_some_and(|id| self.file(id).is_some())
            || self
                .files_in(None)
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(PROOFS))
    }
    pub fn save_proofs(&mut self) -> Option<u64> {
        if !self.online || self.has_proofs() || !self.can_store(PROOF_BYTES) {
            return None;
        }
        let id = self.id();
        self.quota.proofs = Some(id);
        self.files.push(Entry {
            id,
            parent: None,
            name: PROOFS.into(),
            what: Stored::Other,
            bytes: PROOF_BYTES,
            changed: now(),
            by: ME,
        });
        Some(self.undoable(move |data| data.files.retain(|f| f.id != id)))
    }
}

pub struct Storage {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    upload: Shared<Button>,
    delete: Vec<(u64, Shared<IconButton>)>,
    pending: Option<u64>,
    active: bool,
}

impl Storage {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Storage",
            Scrollable::new(page(body.clone(), 720.)),
        ));
        let this = Self {
            desk,
            columns: columns.clone(),
            body,
            upload: main_button("Upload proofs"),
            delete: vec![],
            pending: None,
            active: false,
        };
        (this, columns)
    }
}

impl Screen for Storage {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, _: &Target) {
        self.active = true;
        self.refresh();
    }
    fn refresh(&mut self) {
        if !self.active {
            return;
        }
        let data = self.desk.store.borrow();
        let used = data.used();
        let limit = data.quota.limit;
        let free = limit.saturating_sub(used);
        let (heading, tone, detail) = if free == 0 {
            (
                "Storage full",
                ProgressTone::Danger,
                "Delete files to resume uploads.".into(),
            )
        } else if free <= limit / 10 {
            (
                "Almost full",
                ProgressTone::Warning,
                format!("{} left for new files.", size(free)),
            )
        } else {
            (
                "File storage",
                ProgressTone::Success,
                format!("{} available.", size(free)),
            )
        };
        let s = space();
        let meter = ProgressBar::new(used as f32, limit as f32)
            .with_label("Storage used")
            .with_tone(tone);
        let mut body = Column::new()
            .with_gap(s.s3)
            .push(SectionTitle::new(heading))
            .push(Text::new(format!("{} of {} used", size(used), size(limit))))
            .push_sized(meter, rest())
            .push(Text::new(detail).tone(Tone::Neutral));
        if !data.has_proofs() {
            let fits = data.can_store(PROOF_BYTES);
            self.upload.borrow_mut().set_disabled(!fits || !data.online);
            let message = if !data.online {
                "Reconnect to upload.".into()
            } else if !fits {
                format!("Free up {} to upload.", size(PROOF_BYTES - free))
            } else {
                format!("{PROOFS} · {}", size(PROOF_BYTES))
            };
            body = body.push_sized(
                Row::new()
                    .with_gap(s.s3)
                    .push(self.upload.clone())
                    .push_sized(centered(Text::new(message)), Sizing::fill()),
                rest(),
            );
        }
        body = body
            .push(Rule::horizontal())
            .push(SectionTitle::new("Largest files"));
        self.delete.clear();
        let mut files: Vec<_> = data
            .files
            .iter()
            .filter(|f| f.what != Stored::Folder)
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.bytes));
        if files.is_empty() {
            body = body.push(Text::new("No stored files."));
        }
        for file in files {
            let remove = shared(
                IconButton::new(IconName::Trash, format!("Delete {}", file.name))
                    .with_variant(IconButtonVariant::Ghost),
            );
            let path = file
                .parent
                .and_then(|id| data.file(id))
                .map_or("Files", |parent| parent.name.as_str());
            let label = Column::new()
                .with_gap(s.s1)
                .push(
                    Text::new(&file.name)
                        .weight(FontWeight::Medium)
                        .with_tab_stop(false),
                )
                .push(Text::new(path).tone(Tone::Neutral).with_tab_stop(false));
            let row = Row::new()
                .with_gap(s.s2)
                .push_sized(centered(label), Sizing::fill())
                .push_sized(
                    centered(Text::new(size(file.bytes)).with_tab_stop(false)),
                    Sizing::shrink().with_height(Length::Fill),
                )
                .push_sized(
                    centered(remove.clone()),
                    Sizing::shrink().with_height(Length::Fill),
                );
            body = body.push_sized(row, rest());
            self.delete.push((file.id, remove));
        }
        put(&self.body, body);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            self.active = false;
            return;
        }
        if let Some(result) = root.take_answer("free-space") {
            if let Some(id) = self
                .pending
                .take()
                .filter(|_| result == DialogResult::Confirmed)
            {
                if let Some(undo) = self.desk.store.borrow_mut().delete_file(id) {
                    self.desk.say("File deleted", Some(undo));
                }
            }
            return;
        }
        if self.upload.borrow_mut().was_clicked() {
            if let Some(undo) = self.desk.store.borrow_mut().save_proofs() {
                self.desk.say("Proofs added to Files", Some(undo));
            }
        }
        for (id, button) in &self.delete {
            if button.borrow_mut().was_clicked() {
                if let Some(file) = self.desk.store.borrow().file(*id) {
                    self.pending = Some(*id);
                    self.desk.ask(
                        "free-space",
                        Dialog::new("Delete this file?")
                            .with_body(format!(
                                "Removing “{}” frees {}. People with access will lose it too.",
                                file.name,
                                size(file.bytes)
                            ))
                            .with_actions("Cancel", "Delete file")
                            .with_danger(),
                    );
                }
                return;
            }
        }
    }
}
