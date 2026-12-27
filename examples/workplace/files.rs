//! The folders of the team, with recent files and a reader alongside on a wide screen.
//! As in Mail, an upload is a sample file. Nothing leaves the application.
use super::{
    data::*,
    parts::*,
    pdf_notes::{self, Hidden, PdfNotes},
};
use rusty_gui::{
    pdf::{PdfDocument, PdfReader, PdfTarget},
    prelude::*,
    scene::ImageData,
    untrusted::display_text,
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::Arc,
};

const GUIDE: &[u8] = include_bytes!("../pdf_view/lagoon.pdf");
const VISITOR: &str = "# Visiting the exhibition\n\nStart in **Room 3** with the harbour lights. \
    Follow the tide to Room 7 and finish at the ship model in Room 12.";

fn path(data: &Data, folder: Option<u64>) -> String {
    std::iter::once("Files")
        .chain(data.path(folder).iter().map(|f| f.name.as_str()))
        .collect::<Vec<_>>()
        .join(" / ")
}

fn item(data: &Data, file: &Entry, picture: Option<Arc<ImageData>>) -> (String, FileItem) {
    let folder = file.what == Stored::Folder;
    let detail = if folder {
        count(
            data.files
                .iter()
                .filter(|e| e.parent == Some(file.id))
                .count(),
        )
    } else {
        size(file.bytes)
    };
    (
        file.id.to_string(),
        FileItem {
            name: file.name.clone(),
            folder,
            detail,
            modified: file.changed.short(),
            thumbnail: picture,
        },
    )
}

struct Upload {
    row: Shared<OperationRow>,
    file: Entry,
    elapsed: f32,
}

enum Change {
    Move(Vec<u64>),
    Upload(Entry),
}

struct Conflict {
    change: Change,
    dest: Option<u64>,
}

struct Reader {
    id: u64,
    view: Shared<PdfView>,
    contents: Shared<List>,
    outline: Slot,
    expanded: bool,
    mark: Shared<Button>,
    list: Shared<IconButton>,
    notes: Option<PdfNotes>,
    edit: Option<MarkEdit>,
}

pub struct Files {
    desk: Desk,
    columns: Shared<PageColumns>,
    folder: Option<u64>,
    parent: Option<u64>,
    sharing: Option<super::sharing::Sharing>,
    history: Shared<IconButton>,
    displayed: Option<Cow<'static, str>>,
    share: Shared<IconButton>,
    storage: Shared<IconButton>,
    trash: Shared<IconButton>,
    incoming: Shared<IconButton>,
    folder_share: Shared<IconButton>,
    path: Shared<MenuButton>,
    list: Shared<FileCollection>,
    order: Vec<u64>,
    drag: Shared<DragArea>,

    grid: bool,
    tools: Shared<ActionStrip>,
    new_upload: Shared<Button>,
    job: Option<Upload>,
    status: Slot,
    content: Slot,
    aside: Slot,
    aside_tools: Slot,
    spaces: Slot,
    cards: Vec<(u64, Shared<Card>)>,
    recent: Shared<List>,
    recent_ids: Vec<u64>,
    open: Option<u64>,
    reader: Option<Reader>,
    marks: HashMap<u64, Vec<PdfMark>>,
    /// Whose notes are not shown, in every document.
    hidden: Hidden,
    close: Shared<IconButton>,
    close_slot: Slot,
    destinations: Shared<List>,
    moving: Vec<u64>,
    folders: Vec<Option<u64>>,
    conflict: Option<Conflict>,
    pictures: HashMap<usize, Arc<ImageData>>,
}

impl Data {
    // Preserve the old names as well as the location for one Undo of a batch.
    fn place(
        &mut self,
        change: Change,
        dest: Option<u64>,
        mut resolved: Vec<String>,
    ) -> (String, u64) {
        match change {
            Change::Move(ids) => {
                let mut before = vec![];
                for (id, name) in ids.iter().zip(resolved) {
                    if let Some(f) = self.files.iter_mut().find(|f| f.id == *id) {
                        before.push((*id, f.parent, std::mem::replace(&mut f.name, name)));
                        f.parent = dest;
                    }
                }
                let token = self.undoable(move |data| {
                    for (id, parent, name) in before {
                        if let Some(f) = data.files.iter_mut().find(|f| f.id == id) {
                            f.parent = parent;
                            f.name = name;
                        }
                    }
                });
                (format!("Moved {}", count(ids.len())), token)
            }
            Change::Upload(mut file) => {
                file.name = resolved.remove(0);
                let id = file.id;
                self.files.push(file);
                let token = self.undoable(move |data| data.files.retain(|f| f.id != id));
                ("Upload complete".into(), token)
            }
        }
    }

    fn delete_selection(&mut self, ids: &[u64]) -> Option<u64> {
        let tokens: Vec<_> = ids.iter().filter_map(|id| self.delete_file(*id)).collect();
        if tokens.is_empty() {
            return None;
        }
        Some(if tokens.len() == 1 {
            tokens[0]
        } else {
            self.undoable(move |data| {
                for token in tokens {
                    data.undo(token);
                }
            })
        })
    }
}

impl Files {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let columns = shared(PageColumns::new());
        let list = shared(FileCollection::new(vec![]).with_multiple(true));
        list.borrow_mut().set_layout(FileLayout::List);
        let source = list.clone();
        let places = list.clone();
        let drag = shared(DragArea::new(
            list.clone(),
            move |point| source.borrow().keys_at(point),
            move || places.borrow().drag_targets(),
        ));
        let mut files = Self {
            drag,
            desk,
            columns: columns.clone(),
            folder: None,
            parent: None,
            sharing: None,
            history: shared(IconButton::new(IconName::Clock, "File history")),
            displayed: None,
            share: shared(IconButton::new(IconName::People, "Share file")),
            storage: shared(IconButton::new(IconName::Archive, "Storage")),
            trash: shared(IconButton::new(IconName::Trash, "Trash")),
            incoming: shared(IconButton::new(IconName::People, "Shared with me")),
            folder_share: shared(IconButton::new(IconName::People, "Share folder")),
            path: shared(MenuButton::new("Path", [])),
            list: list.clone(),
            order: vec![],
            grid: false,
            tools: shared(ActionStrip::new()),
            new_upload: main_button("Upload"),
            job: None,
            status: slot(Space::fixed(0., 0.)),
            content: slot(list),
            aside: slot(Space::fill()),
            aside_tools: slot(Space::fixed(0., 0.)),
            spaces: slot(Space::fixed(0., 0.)),
            cards: vec![],
            recent: shared(
                List::new(vec![])
                    .with_label("Recent files")
                    .with_variant(ListVariant::Plain),
            ),
            recent_ids: vec![],
            open: None,
            reader: None,
            marks: HashMap::new(),
            hidden: Hidden::new(),
            close_slot: slot(Space::fixed(0., 0.)),
            close: shared(
                IconButton::new(IconName::Close, "Close preview")
                    .with_variant(IconButtonVariant::Ghost),
            ),
            destinations: shared(
                List::new(vec![])
                    .with_label("Destination")
                    .with_variant(ListVariant::Plain),
            ),
            moving: vec![],
            folders: vec![],
            conflict: None,
            pictures: HashMap::new(),
        };
        files.browse(None);
        (files, columns)
    }

    /// A phone can pull the current folder aside to see the one above it.
    fn browse(&mut self, folder: Option<u64>) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        let s = space();
        let title = |id: Option<u64>| {
            id.and_then(|id| data.file(id))
                .map_or("Files", |f| f.name.as_str())
        };
        self.folder = folder;
        self.parent = folder.and_then(|id| data.file(id)).and_then(|f| f.parent);
        let mut columns = PageColumns::new();
        let mut header = Row::new().with_gap(s.s2);
        if folder.is_some() {
            let mut parent = FileCollection::new(vec![]);
            parent.set_layout(if self.grid {
                FileLayout::Grid
            } else {
                FileLayout::List
            });
            parent.set_keyed(
                data.files_in(self.parent)
                    .iter()
                    .map(|f| item(&data, f, None)),
            );
            columns = columns.column(PageColumn::new(title(self.parent), parent));
            columns.set_hidden(0, true);
            let choices = std::iter::once(MenuItem::action("root", "Files")).chain(
                data.path(self.parent)
                    .into_iter()
                    .map(|f| MenuItem::action(f.id.to_string(), &f.name)),
            );
            let space_actions = folder
                .filter(|_| data.path(folder).iter().any(|f| f.id == 401))
                .into_iter()
                .flat_map(|_| {
                    [
                        MenuItem::action("members", "Members"),
                        MenuItem::action("links", "Links"),
                    ]
                });
            *self.path.borrow_mut() = MenuButton::new("Path", choices.chain(space_actions));
            header = header
                .push(self.path.clone())
                .push(self.folder_share.clone());
        } else {
            header = header
                .push(self.incoming.clone())
                .push(self.storage.clone())
                .push(self.trash.clone());
        }
        header = header.push(self.new_upload.clone());
        let body = Column::new()
            .with_gap(0.)
            .push_sized(self.spaces.clone(), rest())
            .push_sized(padded(self.tools.clone(), s.s3, s.s2), rest())
            .push_sized(self.status.clone(), rest())
            .push_sized(self.content.clone(), Sizing::fill());
        columns = columns
            .column(
                PageColumn::new(title(folder), body)
                    .with_width(360., 520., 900.)
                    .with_tools(header),
            )
            .column(
                PageColumn::new("Recently changed", self.aside.clone())
                    .with_width(420., 620., 2000.)
                    .with_tools(self.aside_tools.clone()),
            );
        columns.show(self.index());
        *self.columns.borrow_mut() = columns;
        self.list.borrow_mut().set_items(vec![]);
        self.overview();
        self.refresh();
    }

    pub fn share(&mut self, id: u64, guest: bool) {
        self.sharing = Some(super::sharing::Sharing::open(&self.desk, id, guest));
    }
    fn index(&self) -> usize {
        usize::from(self.folder.is_some())
    }

    fn overview(&mut self) {
        self.reader = None;
        self.open = None;
        self.moving.clear();
        put(
            &self.aside,
            padded(self.recent.clone(), space().s3, space().s2),
        );
        put(&self.aside_tools, Space::fixed(0., 0.));
        let mut columns = self.columns.borrow_mut();
        columns.set_title(self.index() + 1, "Recently changed");
        columns.show(self.index());
        drop(columns);
        self.actions();
    }

    fn show(&mut self, id: u64) {
        let Some(file) = self.desk.store.borrow().file(id).cloned() else {
            self.desk.trouble("This file is no longer here.");
            return;
        };
        if file.what == Stored::Folder {
            self.browse(Some(id));
            return;
        }
        if self.folder != file.parent || self.order.is_empty() {
            self.browse(file.parent);
        }
        let at = self.order.iter().position(|i| *i == id);
        self.list.borrow_mut().select(at);
        self.moving.clear();
        self.open = Some(id);
        self.reader = None;
        let s = space();
        let mut tools = Row::new().with_gap(s.s2);
        match file.what {
            Stored::Pdf => {
                let reader = Reader::new(id, &mut self.marks, &self.hidden);
                put(
                    &self.aside,
                    Column::new()
                        .with_gap(0.)
                        .push_sized(reader.outline.clone(), rest())
                        .push_sized(reader.view.clone(), Sizing::fill()),
                );
                tools = tools.push(reader.mark.clone()).push(reader.list.clone());
                self.reader = Some(reader);
            }
            Stored::Picture(which) => {
                let pixels = self
                    .pictures
                    .entry(which)
                    .or_insert_with(|| super::pictures::picture(which));
                put(
                    &self.aside,
                    ImageViewport::new(pixels.clone()).with_alt(&file.name),
                );
            }
            Stored::Words(text) => {
                tools = tools.push(self.history.clone());
                put(&self.aside, MarkdownView::new(&*text));
                self.displayed = Some(text);
            }
            Stored::Sheet(rows) => {
                let shape = (rows.len(), rows.first().map_or(0, |r| r.len()));
                put(
                    &self.aside,
                    MatrixView::new(shape, move |r, c| Some(rows.get(r)?.get(c)?.to_string()))
                        .with_header(true)
                        .with_label(&file.name),
                );
            }
            _ => put(
                &self.aside,
                EmptyState::new(
                    "No preview available",
                    format!("{} · {}", file.name, size(file.bytes)),
                ),
            ),
        }
        put(
            &self.aside_tools,
            tools.push(self.share.clone()).push(self.close_slot.clone()),
        );
        let mut columns = self.columns.borrow_mut();
        columns.set_title(self.index() + 1, file.name);
        columns.show(self.index() + 1);
        drop(columns);
        self.actions();
    }

    fn choose_destination(&mut self, ids: Vec<u64>) {
        let data = self.desk.store.borrow();
        let places = std::iter::once(None).chain(
            data.files
                .iter()
                .filter(|f| f.what == Stored::Folder)
                .map(|f| Some(f.id)),
        );
        let mut folders: Vec<_> = places
            .filter(|to| ids.iter().all(|id| data.fits_in(*id, *to)))
            .map(|to| (path(&data, to), to))
            .collect();
        folders.sort();
        if folders.is_empty() {
            self.desk
                .trouble("Create another folder to move these items.");
            return;
        }
        let (rows, keys) = folders
            .into_iter()
            .enumerate()
            .map(|(i, (name, id))| (ListRowItem::new(i.to_string(), name), id))
            .unzip();
        self.folders = keys;
        let mut list = self.destinations.borrow_mut();
        list.set_items(rows);
        for i in 0..self.folders.len() {
            list.set_row_icon(&i.to_string(), IconName::Folder);
        }
        drop(list);
        self.moving = ids;
        self.open = None;
        self.reader = None;
        put(
            &self.aside,
            padded(self.destinations.clone(), space().s2, space().s2),
        );
        put(&self.aside_tools, self.close_slot.clone());
        let mut columns = self.columns.borrow_mut();
        columns.set_title(
            self.index() + 1,
            format!("Move {} to…", count(self.moving.len())),
        );
        columns.show(self.index() + 1);
    }

    /// A collision never silently replaces an existing file. A single decision covers the batch.
    fn apply(&mut self, change: Change, dest: Option<u64>, keep: bool) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        if dest.is_some_and(|id| data.file(id).is_none_or(|f| f.what != Stored::Folder)) {
            self.desk.trouble("The destination folder is gone.");
            return;
        }
        let names: Vec<_> = match &change {
            Change::Move(ids) => {
                if ids.is_empty() || ids.iter().any(|id| !data.fits_in(*id, dest)) {
                    self.desk.trouble("Choose a different folder.");
                    return;
                }
                ids.iter()
                    .filter_map(|id| data.file(*id).map(|f| f.name.clone()))
                    .collect()
            }
            Change::Upload(file) => {
                if !data.can_store(file.bytes) {
                    self.desk.go(Target::Page("storage", 0));
                    self.desk
                        .trouble("Not enough storage. Free up space and retry the upload.");
                    return;
                }
                vec![file.name.clone()]
            }
        };
        let mut taken: HashSet<_> = data.files_in(dest).iter().map(|f| f.name.clone()).collect();
        let mut resolved = vec![];
        for name in names {
            if taken.insert(name.clone()) {
                resolved.push(name);
                continue;
            }
            if !keep {
                self.conflict = Some(Conflict { change, dest });
                let body = format!(
                    "“{name}” is already here. Keep both to give incoming items with matching names a number."
                );
                self.desk.ask(
                    "file-conflict",
                    Dialog::new("Name already in use")
                        .with_body(body)
                        .with_actions("Cancel", "Keep both"),
                );
                return;
            }
            let (stem, ext) = name
                .rfind('.')
                .filter(|i| *i > 0)
                .map_or((name.as_str(), ""), |i| name.split_at(i));
            for n in 2.. {
                let next = format!("{stem} ({n}){ext}");
                if taken.insert(next.clone()) {
                    resolved.push(next);
                    break;
                }
            }
        }
        let moving = matches!(change, Change::Move(_));
        let (message, token) = data.place(change, dest, resolved);
        drop(data);
        self.desk.say(message, Some(token));
        if moving {
            self.overview();
        }
    }

    fn delete(&mut self, ids: &[u64]) {
        let undo = self.desk.store.borrow_mut().delete_selection(ids);
        if let Some(token) = undo {
            self.desk
                .say(format!("Deleted {}", count(ids.len())), Some(token));
            self.overview();
        }
    }

    fn start_upload(&mut self) {
        if !self.desk.store.borrow().can_store(VISITOR.len() as u64) {
            self.desk.go(Target::Page("storage", 0));
            self.desk.trouble("Free up storage before uploading.");
            return;
        }
        let file = Entry {
            id: self.desk.store.borrow_mut().id(),
            name: "Visitor guide.md".into(),
            parent: self.folder,
            what: Stored::Words(VISITOR.into()),
            bytes: VISITOR.len() as u64,
            changed: now(),
            by: ME,
        };
        let mut row = OperationRow::new("visitor", "Uploading Visitor guide.md");
        row.set_actions([("cancel", "Cancel upload")]);
        row.set_progress(0, Some(100));
        self.job = Some(Upload {
            row: shared(row),
            file,
            elapsed: 0.,
        });
        self.new_upload.borrow_mut().set_disabled(true);
        self.status();
    }

    fn status(&self) {
        let online = self.desk.store.borrow().online;
        let s = space();
        if let Some(job) = &self.job {
            let mut row = job.row.borrow_mut();
            row.set_state(if online {
                OperationState::Working
            } else {
                OperationState::Paused
            });
            row.set_detail(if online { "" } else { "Offline" });
            drop(row);
            put(&self.status, padded(job.row.clone(), s.s4, s.s2));
        } else if !online {
            put(
                &self.status,
                padded(
                    Text::new("Offline · Uploads will resume when connected.").tone(Tone::Warning),
                    s.s4,
                    s.s2,
                ),
            );
        } else {
            put(&self.status, Space::fixed(0., 0.));
        }
    }

    fn progress(&mut self, root: &mut Root, event: &Event) {
        let Some(job) = &mut self.job else { return };
        let cancelled = job.row.borrow_mut().take_action().is_some();
        if !cancelled {
            if !self.desk.store.borrow().online {
                return;
            }
            if let Event::Tick { dt_ms } = event {
                job.elapsed += dt_ms;
                job.row
                    .borrow_mut()
                    .set_progress((job.elapsed / 30.) as u64, Some(100));
                root.repaint();
            }
            if job.elapsed < 3000. {
                root.request_tick();
                return;
            }
        }
        if root.is_dialog_open() {
            return;
        }
        let Some(job) = self.job.take() else { return };
        self.new_upload.borrow_mut().set_disabled(false);
        self.status();
        if !cancelled {
            let dest = job.file.parent;
            self.apply(Change::Upload(job.file), dest, false);
        }
    }
}

fn count(n: usize) -> String {
    match n {
        1 => "1 item".into(),
        n => format!("{n} items"),
    }
}

pub fn pdf(id: u64) -> PdfView {
    let bytes = if id == 412 { LIGHTS } else { GUIDE };
    PdfView::new(PdfReader::from_bytes(bytes.to_vec()))
}

impl Reader {
    fn new(id: u64, marks: &mut HashMap<u64, Vec<PdfMark>>, hidden: &Hidden) -> Self {
        let bytes = if id == 412 { LIGHTS } else { GUIDE };
        let mut view = pdf(id);
        let notes = marks.entry(id).or_insert_with(|| {
            let Ok(document) = PdfDocument::open(bytes.to_vec()) else {
                return vec![];
            };
            let written: &[(usize, &str, &str, &str)] = if id == 412 {
                &[(0, "Room 3", "Check the beam angles", "Grace Hopper")]
            } else {
                &[
                    (0, "Lagoon", "Field guide", "Grace Hopper"),
                    (
                        2,
                        "fifty minutes",
                        "Say this on the wall text too",
                        "Alan Turing",
                    ),
                    (
                        2,
                        "the best hour",
                        "Put these hours on a board",
                        "Ada Lovelace",
                    ),
                    (
                        3,
                        "a red fish",
                        "Show one under a blue lamp",
                        "Grace Hopper",
                    ),
                ]
            };
            let written = written.iter().enumerate();
            let marks = written.filter_map(|(i, &(page, phrase, note, author))| {
                let text = document.text(page)?;
                let range = text.find(phrase).into_iter().next()?;
                let mark = PdfMark::new(i as u64, page, text.rects(range), note);
                Some(mark.with_author(author))
            });
            marks.collect()
        });
        view.set_marks(pdf_notes::shown(notes, hidden));
        Self {
            id,
            view: shared(view),
            outline: slot(Space::fixed(0., 0.)),
            contents: shared(
                List::new(vec![])
                    .with_label("Chapters")
                    .with_variant(ListVariant::Plain),
            ),
            expanded: false,
            mark: shared(Button::new("Mark")),
            list: shared(
                IconButton::new(IconName::Chat, "Notes in this document")
                    .with_variant(IconButtonVariant::Ghost),
            ),
            notes: None,
            edit: None,
        }
    }

    fn fold(&mut self, view: &PdfView, expanded: bool) {
        let headings = view
            .headings()
            .iter()
            .enumerate()
            .filter_map(|(i, heading)| {
                let Some(PdfTarget::Page { page, .. }) = heading.target else {
                    return None;
                };
                (page < view.page_count()).then(|| {
                    ListRowItem::new(i.to_string(), display_text(&heading.title))
                        .at_depth(1 + heading.depth)
                        .with_meta((page + 1).to_string())
                })
            });
        self.expanded = expanded;
        let mut rows = vec![ListRowItem::new("contents", "Document contents").branch(expanded)];
        if expanded {
            rows.extend(headings);
        }
        self.contents.borrow_mut().set_items(rows);
    }

    fn react(
        &mut self,
        desk: &Desk,
        root: &mut Root,
        notes: &mut Vec<PdfMark>,
        hidden: &mut Hidden,
    ) {
        let me = desk.store.borrow().me().name;
        let handle = self.view.clone();
        let mut view = handle.borrow_mut();
        let toggle = self.contents.borrow_mut().take_toggle();
        let chosen = self.contents.borrow_mut().was_activated();
        if let Some((_, expanded)) = toggle {
            self.fold(&view, expanded);
            root.repaint();
        } else if chosen {
            let chapter = self
                .contents
                .borrow()
                .selected_ids()
                .first()
                .and_then(|s| s.parse::<usize>().ok());
            if let Some(i) = chapter {
                if let Some(PdfTarget::Page { page, top }) =
                    view.headings().get(i).and_then(|h| h.target.clone())
                {
                    view.go_to(page, top);
                }
                self.fold(&view, false);
            } else {
                self.fold(&view, !self.expanded);
            }
            root.repaint();
        }
        if self.list.borrow_mut().was_clicked() {
            self.notes = Some(PdfNotes::open(root, notes, hidden, me));
        }
        let was = hidden.len();
        let chosen = PdfNotes::react(&mut self.notes, root, notes, hidden, me);
        if hidden.len() != was {
            view.set_marks(pdf_notes::shown(notes, hidden));
        }
        if let Some(mark) = notes.iter().find(|m| Some(m.key) == chosen) {
            // The passage with some of what comes before it.
            let top = mark.lines.first().map(|line| line.y - 2. * line.height);
            view.go_to(mark.page, top);
            root.repaint();
        }
        while let Some(event) = view.take_event() {
            match event {
                PdfViewEvent::Opened => {
                    let local = view.headings().iter().any(|h| {
                        matches!(h.target,Some(PdfTarget::Page {page,..}) if page<view.page_count())
                    });
                    if local {
                        self.fold(&view, false);
                        put(&self.outline, self.contents.clone());
                        root.repaint();
                    }
                }
                PdfViewEvent::Address(address) => desk.say(address, None),
                _ => {}
            }
        }
        if let Some(edit) = self.edit.as_mut() {
            if edit.react(desk, root, notes, me) {
                self.edit = None;
                desk.close();
                view.set_marks(pdf_notes::shown(notes, hidden));
            }
            return;
        }
        // One note, with a highlight on each sheet a selection crosses.
        let marks: Vec<_> = if let Some((key, _)) = view.take_mark_action() {
            notes.iter().filter(|m| m.key == key).cloned().collect()
        } else if self.mark.borrow_mut().was_clicked() {
            let key = desk.store.borrow_mut().id();
            let highlight = |page, lines| {
                PdfMark::new(key, page, lines, "")
                    .with_author(me)
                    .with_tone(Tone::Info)
            };
            let ranges = view.selection_ranges();
            if ranges.is_empty() {
                let page = view.page();
                let bytes = if self.id == 412 { LIGHTS } else { GUIDE };
                let Some(text) = PdfDocument::open(bytes.to_vec())
                    .ok()
                    .and_then(|doc| doc.text(page))
                else {
                    desk.trouble("Choose some text to mark.");
                    return;
                };
                vec![highlight(page, text.rects(text.line(0)))]
            } else {
                ranges
                    .into_iter()
                    .map(|r| highlight(r.page, r.lines))
                    .collect()
            }
        } else {
            return;
        };
        if let Some(mark) = marks.first() {
            let input = shared(
                TextBox::new()
                    .with_value(&mark.label)
                    .with_placeholder("Write a note"),
            );
            let edit = MarkEdit {
                marks,
                input,
                review: None,
            };
            edit.open(desk);
            self.edit = Some(edit);
        }
    }
}

struct MarkEdit {
    // All pages of the same mark share a key.
    marks: Vec<PdfMark>,
    input: Shared<TextBox>,
    review: Option<(Shared<ConflictChoices>, Shared<Button>)>,
}
impl MarkEdit {
    fn open(&self, desk: &Desk) {
        let mark = &self.marks[0];
        let hint = if mark.label.is_empty() {
            "Select text first to mark a passage, or leave a note on this page."
        } else {
            "Clear the note and save to remove this mark."
        };
        desk.ask(
            "file-mark",
            Dialog::new(format!("Mark on page {}", mark.page + 1))
                .with_description(hint)
                .with_actions("Cancel", "Save")
                .with_form(
                    FormRow::new("Note", self.input.clone()).with_label_above(),
                    Some(self.input.id()),
                ),
        );
    }
    fn compare(&mut self, desk: &Desk, mine: &str, theirs: &str) {
        let part = ConflictPart::new("note", mine, theirs).with_labels("Keep mine", "Take theirs");
        let choices = shared(ConflictChoices::new(vec![part]));
        let apply = main_button("Back to editing");
        let s = space();
        let body = Column::new()
            .with_gap(s.s3)
            .push_sized(choices.clone(), Sizing::fill())
            .push(apply.clone());
        let title = if theirs.is_empty() {
            "This note was removed"
        } else {
            "This note changed"
        };
        let dialog = Dialog::new(title)
            .with_description("Keep both saves your text as a separate note.")
            .with_body_height(s.s8 * 10.)
            .with_content(body, None);
        desk.ask("compare-mark", dialog);
        self.review = Some((choices, apply));
    }
    // The sample has two incoming changes. Apply each to the original, never to the draft.
    fn receive(&self, notes: &mut Vec<PdfMark>) {
        let original = &self.marks[0];
        if original.key != 0 || !notes.contains(original) {
            return;
        }
        match original.label.as_str() {
            "Field guide" => {
                for note in notes.iter_mut().filter(|n| n.key == original.key) {
                    note.label = "Field guide for schools".into();
                }
            }
            "Check the beam angles" => notes.retain(|n| n.key != original.key),
            _ => {}
        }
    }
    // True once the editor can close.
    fn react(&mut self, desk: &Desk, root: &mut Root, notes: &mut Vec<PdfMark>, me: &str) -> bool {
        use ConflictSide::*;
        let original = &self.marks[0];
        let mine = self.input.borrow().value().trim().to_owned();
        let decision = if let Some((choices, apply)) = &self.review {
            let side = choices.borrow().decisions()[0].1;
            let label = match side {
                Deferred => "Back to editing",
                Both if !mine.is_empty() => "Save a copy",
                _ => "Apply choice",
            };
            apply.borrow_mut().set_label(label);
            let closed = root.take_answer("compare-mark").is_some() || !root.is_dialog_open();
            if !closed && !apply.borrow_mut().was_clicked() {
                return false;
            }
            if closed || side == Deferred {
                self.review = None;
                self.open(desk);
                return false;
            }
            side
        } else {
            let answer = root.take_answer("file-mark");
            if answer != Some(DialogResult::Confirmed) && !self.input.borrow_mut().was_submitted() {
                return answer.is_some();
            }
            if mine == original.label {
                return true;
            }
            self.receive(notes);
            let current = notes.iter().find(|n| n.key == original.key);
            let theirs = current.map_or("", |n| n.label.as_str());
            if theirs == mine {
                return true;
            }
            if theirs != original.label {
                self.compare(desk, &mine, theirs);
                return false;
            }
            First
        };
        if decision == Second {
            return true;
        }
        let key = if decision == Both {
            if mine.is_empty() {
                return true;
            }
            desk.store.borrow_mut().id()
        } else {
            notes.retain(|n| n.key != original.key);
            original.key
        };
        if !mine.is_empty() {
            for mut mark in self.marks.drain(..) {
                mark.key = key;
                mark.label.clone_from(&mine);
                mark.author = Some(me.into());
                notes.push(mark);
            }
        }
        true
    }
}

// The other PDF in the example is one short sheet. Keep its original spacing for the offsets.
const LIGHTS: &[u8] = b"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 430 610] /Resources << /Font << /F 4 0 R >> >> /Contents 5 0 R >>
endobj
4 0 obj
<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>
endobj
5 0 obj
<< /Length 490 >>
stream
BT
/F 13 Tf
46 552 Td (EXHIBITION   /   26 JUNE) Tj
/F 30 Tf
0 -58 Td (Lighting plan) Tj
/F 18 Tf
0 -78 Td (Room 3   /   The harbour at night) Tj
/F 13 Tf
0 -28 Td (Aim six track lights at the map and the bell.) Tj
0 -20 Td (Keep the windows dark.) Tj
/F 18 Tf
0 -62 Td (Room 7   /   Tides) Tj
/F 13 Tf
0 -28 Td (Light the posts from above to show the tide line.) Tj
/F 18 Tf
0 -62 Td (Room 12   /   Ship model) Tj
/F 13 Tf
0 -28 Td (Check the shadow of the sails from the entrance.) Tj
ET
endstream
endobj
xref
0 6
0000000000 65535 f\r
0000000009 00000 n\r
0000000058 00000 n\r
0000000115 00000 n\r
0000000240 00000 n\r
0000000310 00000 n\r
trailer
<< /Root 1 0 R /Size 6 >>
startxref
850
%%EOF
";

impl Files {
    fn selected(&self) -> Vec<u64> {
        self.list
            .borrow()
            .selected_keys()
            .into_iter()
            .filter_map(|key| key.parse().ok())
            .collect()
    }

    fn actions(&mut self) {
        let selected = self.selected();
        let choosing = self.list.borrow().is_choosing();
        let title = if choosing {
            format!("{} selected", selected.len())
        } else {
            self.folder
                .and_then(|id| self.desk.store.borrow().file(id).map(|f| f.name.clone()))
                .unwrap_or_else(|| "Files".to_owned())
        };
        self.columns.borrow_mut().set_title(self.index(), title);
        let mut tools = ActionStrip::new();
        if self.order.is_empty() {
            tools = tools.action("new", "New folder", Some(IconName::Plus), false);
        } else if choosing && selected.is_empty() {
            tools = tools.action("clear", "Cancel selection", Some(IconName::Close), false);
        } else if selected.is_empty() {
            tools = tools
                .action("new", "New folder", Some(IconName::Plus), false)
                .action("select", "Select", Some(IconName::CheckCircle), false)
                .action("list", "List view", Some(IconName::Menu), !self.grid)
                .action("grid", "Grid view", Some(IconName::Grid), self.grid);
        } else {
            if selected.len() == 1 {
                if self.open != selected.first().copied() {
                    tools = tools.action("open", "Open", Some(IconName::Eye), false);
                }
                tools = tools.action("rename", "Rename", Some(IconName::Edit), false);
            }
            tools = tools
                .action("move", "Move", Some(IconName::Folder), false)
                .action("delete", "Delete", Some(IconName::Trash), false)
                .action("clear", "Done", Some(IconName::Check), false);
        }
        *self.tools.borrow_mut() = tools;
    }

    fn rename(&mut self, root: &mut Root, key: &str) {
        if self.list.borrow_mut().start_rename(key) {
            root.focus(self.list.id());
        }
    }

    fn act(&mut self, root: &mut Root, action: &str) {
        let selected = self.selected();
        match action {
            "list" | "grid" => {
                self.grid = action == "grid";
                self.list.borrow_mut().set_layout(if self.grid {
                    FileLayout::Grid
                } else {
                    FileLayout::List
                });
                self.actions();
            }
            "select" => {
                self.list.borrow_mut().set_choosing(true);
                self.actions();
            }
            "rename" => {
                if let [id] = selected.as_slice() {
                    self.rename(root, &id.to_string());
                }
            }
            "new" => {
                let id = self.desk.store.borrow_mut().new_folder(self.folder);
                self.refresh();
                self.rename(root, &id.to_string());
            }
            "open" => {
                if let Some(id) = selected.first() {
                    self.show(*id)
                }
            }
            "clear" => {
                self.list.borrow_mut().clear_selection();
                self.actions();
            }
            "move" => self.choose_destination(selected),
            "delete" => self.delete(&selected),
            _ => {}
        }
    }
}

impl Screen for Files {
    fn open(&mut self, target: &Target) {
        match target {
            Target::File(id) => self.show(*id),
            _ => self.overview(),
        }
    }
    fn deep(&self) -> bool {
        self.folder.is_some() || self.columns.borrow().shown() > self.index()
    }
    fn busy(&self) -> bool {
        self.reader
            .as_ref()
            .is_some_and(|r| r.view.borrow().wants_tick())
    }

    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        if self.folder.is_some_and(|id| data.file(id).is_none()) {
            self.browse(None);
            return;
        }
        if let Some(id) = self.open {
            if let Some(file) = data.file(id).filter(|f| f.parent == self.folder) {
                if let Stored::Words(text) = &file.what {
                    if self.displayed.as_ref() != Some(text) {
                        put(&self.aside, MarkdownView::new(&**text));
                        self.displayed = Some(text.clone());
                    }
                }
                self.columns
                    .borrow_mut()
                    .set_title(self.index() + 1, &file.name);
            } else {
                self.overview();
            }
        }
        self.cards.clear();
        if self.folder.is_none() {
            let s = space();
            let mut grid = Grid::fitting(144.).with_gap(s.s2);
            for id in [401, 402] {
                let Some(space) = data.file(id) else { continue };
                let count = data
                    .files
                    .iter()
                    .filter(|file| {
                        file.what != Stored::Folder
                            && data.path(file.parent).iter().any(|f| f.id == id)
                    })
                    .count();
                let files = match count {
                    0 => "No files".to_owned(),
                    1 => "1 file".to_owned(),
                    n => format!("{n} files"),
                };
                let card = shared(
                    Card::new()
                        .with_variant(CardVariant::Dense)
                        .with_title(format!("{} space", space.name))
                        .with_subtitle(files)
                        .with_action(true),
                );
                grid = grid.push(card.clone());
                self.cards.push((id, card));
            }
            put(&self.spaces, padded(grid, s.s3, s.s2));
        } else {
            put(&self.spaces, Space::fixed(0., 0.));
        }
        let entries = data.files_in(self.folder);
        self.order = entries.iter().map(|f| f.id).collect();
        self.list.borrow_mut().set_keyed(entries.iter().map(|f| {
            let picture = if let Stored::Picture(which) = f.what {
                Some(
                    self.pictures
                        .entry(which)
                        .or_insert_with(|| super::pictures::picture(which))
                        .clone(),
                )
            } else {
                None
            };
            item(&data, f, picture)
        }));
        if entries.is_empty() {
            put(
                &self.content,
                EmptyState::new("Empty folder", "Upload a file or create a folder here."),
            );
        } else {
            put(&self.content, self.drag.clone());
        }
        self.actions();
        self.status();
        let mut recent: Vec<_> = data
            .files
            .iter()
            .filter(|f| f.what != Stored::Folder)
            .collect();
        recent.sort_by_key(|f| std::cmp::Reverse(f.changed));
        self.recent_ids = recent.iter().map(|f| f.id).collect();
        let mut list = self.recent.borrow_mut();
        list.set_items(
            recent
                .iter()
                .map(|f| {
                    ListRowItem::new(f.id.to_string(), &f.name)
                        .with_description(format!(
                            "{} · {}",
                            path(&data, f.parent),
                            data.person(f.by).name
                        ))
                        .with_meta(f.changed.short())
                })
                .collect(),
        );
        for file in recent {
            let icon = match file.what {
                Stored::Picture(_) => IconName::Picture,
                Stored::Sheet(_) => IconName::Grid,
                Stored::Words(_) => IconName::Note,
                _ => IconName::File,
            };
            list.set_row_icon(&file.id.to_string(), icon);
        }
    }

    fn react(&mut self, root: &mut Root, event: &Event) {
        super::sharing::Sharing::react(&mut self.sharing, &self.desk, root);
        let space = self
            .cards
            .iter()
            .find(|(_, card)| card.borrow_mut().was_clicked())
            .map(|(id, _)| *id);
        if let Some(id) = space {
            self.show(id);
            root.repaint();
            return;
        }
        if self.storage.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("storage", 0));
        }
        if self.trash.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("trash", 0));
        }
        if self.incoming.borrow_mut().was_clicked() {
            self.desk.go(Target::Page("shared", 0));
        }
        if self.history.borrow_mut().was_clicked() {
            if let Some(id) = self.open {
                self.desk.go(Target::Page("history", id));
            }
        }
        if self.share.borrow_mut().was_clicked() {
            if let Some(id) = self.open {
                self.share(id, false);
            }
        }
        if self.folder_share.borrow_mut().was_clicked() {
            if let Some(id) = self.folder {
                self.share(id, false);
            }
        }
        // The built-in Back button already closes a full-page preview.
        let beside = self.columns.borrow().visible().len() > 1;
        if beside != (self.close_slot.id() == self.close.id()) {
            if beside {
                put(&self.close_slot, self.close.clone());
            } else {
                put(&self.close_slot, Space::fixed(0., 0.));
            }
            root.repaint();
        }
        if let Some(reader) = &mut self.reader {
            let notes = self.marks.entry(reader.id).or_default();
            reader.react(&self.desk, root, notes, &mut self.hidden);
        }
        if let Some(answer) = root.take_answer("file-conflict") {
            if let Some(plan) = self.conflict.take() {
                if answer == DialogResult::Confirmed {
                    self.apply(plan.change, plan.dest, true);
                }
            }
        }
        let back = self.columns.borrow_mut().take_change();
        if let Some(index) = back {
            if index < self.index() {
                self.browse(self.parent);
            } else {
                self.overview();
            }
        }
        if self.close.borrow_mut().was_clicked() {
            self.overview();
        }
        let up = self.path.borrow_mut().take_activated();
        if let Some(key) = up {
            if key == "links" {
                self.desk.go(Target::Page("links", 0));
            } else if key == "members" {
                self.desk.go(Target::Page("members", 0));
            } else {
                self.browse(key.parse().ok());
            }
        }
        if self.new_upload.borrow_mut().was_clicked() {
            self.start_upload();
        }
        self.progress(root, event);
        let proposed = self.list.borrow_mut().take_rename();
        if let Some((key, name)) = proposed {
            if let Ok(id) = key.parse() {
                let result = if rusty_gui::untrusted::is_path_component(name.trim()) {
                    self.desk.store.borrow_mut().rename_file(id, &name)
                } else {
                    Err("Choose a name without a path or control characters.".to_owned())
                };
                if let Err(why) = result {
                    self.desk.trouble(why);
                    self.rename(root, &key);
                }
            }
        }
        let action = self.tools.borrow_mut().take_action();
        if let Some(action) = action {
            self.act(root, &action);
        }
        let dropped = self.drag.borrow_mut().take_move();
        if let Some((keys, to)) = dropped {
            if let Ok(to) = to.parse() {
                let ids = keys.iter().filter_map(|s| s.parse().ok()).collect();
                self.apply(Change::Move(ids), Some(to), false);
            }
        }
        let opened = self.list.borrow_mut().take_opened();
        if let Some(id) = opened.and_then(|i| self.order.get(i)).copied() {
            self.show(id);
        }
        if self.recent.borrow_mut().was_activated() {
            let row = self.recent.borrow().selected_index();
            if let Some(id) = row.and_then(|i| self.recent_ids.get(i)).copied() {
                self.show(id);
            }
        }
        if self.destinations.borrow_mut().was_activated() {
            let row = self.destinations.borrow().selected_index();
            if let Some(to) = row.and_then(|i| self.folders.get(i)).copied() {
                let ids = std::mem::take(&mut self.moving);
                self.overview();
                self.apply(Change::Move(ids), to, false);
            }
        }
        if self.list.borrow_mut().take_selection_changed() {
            self.actions();
        }
    }
}
