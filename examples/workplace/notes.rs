//! Folders, notes ordered by last change, and one live Markdown page.
use super::{data::*, parts::*, pictures::picture};
use rusty_gui::{
    code::{Document, Finder},
    prelude::*,
    scene::ImageData,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const ALL: &str = "All notes";
/// No folder of notes, but the page with what was deleted.
const TRASH: &str = "/trash";

fn tool(icon: IconName, label: &str) -> Shared<IconButton> {
    shared(IconButton::new(icon, label).with_variant(IconButtonVariant::Ghost))
}

/// What a slash at the beginning of a line offers: a key, its name, the Markdown a person could
/// type instead, what is put into the note and which part of that is selected then.
const BLOCKS: &[(&str, &str, &str, &str, std::ops::Range<usize>)] = &[
    ("h1", "Heading 1", "#", "# ", 2..2),
    ("h2", "Heading 2", "##", "## ", 3..3),
    ("h3", "Heading 3", "###", "### ", 4..4),
    ("bullets", "Bulleted list", "-", "- ", 2..2),
    ("numbers", "Numbered list", "1.", "1. ", 3..3),
    ("todo", "Checklist", "- [ ]", "- [ ] ", 6..6),
    ("quote", "Quote", ">", "> ", 2..2),
    ("code", "Code block", "```", "```\n\n```\n", 4..4),
    (
        "table",
        "Table",
        "| | |",
        "| Column | Column |\n| --- | --- |\n|  |  |\n",
        2..8,
    ),
    ("divider", "Divider", "---", "---\n\n", 5..5),
];

// Only files in this workspace may supply pixels. Pasted URLs never make a request.
fn image_index(data: &Data, id: u64) -> Option<usize> {
    match data.file(id)?.what {
        Stored::Picture(index) => Some(index),
        _ => None,
    }
}

/// The Markdown of a link to a note, or of a picture in Files.
fn link_to(key: &str, data: &Data) -> Option<String> {
    let (kind, id) = key.split_once('/')?;
    let id = id.parse().ok()?;
    let (mark, label) = match kind {
        "notes" => ("", &data.note(id)?.title),
        "files" => ("!", &data.file(id)?.name),
        _ => return None,
    };
    let url = format!("https://example.com/{key}");
    let doc = SourceBlocks::parse(label.as_str());
    let link = FormatEdit::plan(&doc, 0..label.len(), FormatStyle::Link(&url))?;
    Some(format!("{mark}{}", link.text()))
}

#[derive(PartialEq)]
struct Picture {
    byte: usize,
    alt: String,
    file: u64,
    index: Option<usize>,
}

/// The way of a changed note to the server. The text itself is safe on this device at once.
#[derive(Clone, Copy, PartialEq)]
enum Save {
    /// Goes out after a pause of the writer.
    Waiting(f32),
    Sending(f32),
    /// Did not arrive. Goes out again by itself.
    Failed(f32),
}
impl Save {
    const PAUSE: f32 = 1_500.;
    const RETRY: f32 = 5_000.;
    fn send() -> Self {
        Self::Sending(400.)
    }
    /// The next state after some time, or None once the server has it.
    fn after(self, dt_ms: f32, data: &mut Data) -> Option<Self> {
        match self {
            Self::Waiting(left) if left > dt_ms => Some(Self::Waiting(left - dt_ms)),
            Self::Failed(left) if left > dt_ms => Some(Self::Failed(left - dt_ms)),
            Self::Sending(left) if left > dt_ms => Some(Self::Sending(left - dt_ms)),
            Self::Waiting(_) | Self::Failed(_) => Some(Self::send()),
            Self::Sending(_) if data.failing_saves > 0 => {
                data.failing_saves -= 1;
                Some(Self::Failed(Self::RETRY))
            }
            Self::Sending(_) => None,
        }
    }
}

struct Editor {
    id: u64,
    note: Shared<LiveNote>,
    /// The note with the menu of blocks around it.
    field: Shared<Completion<Shared<LiveNote>>>,
    byline: Shared<Text>,
    status: Slot,
    resolve: Shared<Button>,
    history: Shared<IconButton>,
    share: Shared<IconButton>,
    download: Shared<IconButton>,
    delete: Shared<IconButton>,
    add: Shared<MenuButton>,
    options: Vec<MenuItem>,
    find: Shared<SearchField>,
    matches: Finder,
    count: Shared<Text>,
    previous: Shared<IconButton>,
    next: Shared<IconButton>,
    actions: Slot,
    pictures: Vec<Picture>,
    pixels: BTreeMap<usize, Arc<ImageData>>,
    pending: Vec<(PictureToken, usize)>,
}

impl Editor {
    fn new(item: &Note) -> Self {
        let share = tool(IconName::People, "Share note");
        let delete = tool(IconName::Trash, "Delete note");
        let add = shared(MenuButton::new("Add", []));
        let note = shared(LiveNote::new(SourceBlocks::parse(&item.source)));
        Self {
            id: item.id,
            field: shared(Completion::new(note.clone())),
            note,
            status: slot(Space::fill()),
            resolve: shared(Button::new("Resolve edits")),
            byline: shared(Text::new("").tone(Tone::Neutral).with_tab_stop(false)),
            actions: slot(
                Row::new()
                    .with_gap(space().touch_gap)
                    .push(add.clone())
                    .push(delete.clone()),
            ),
            history: tool(IconName::Clock, "Note history"),
            download: tool(IconName::Download, "Save a copy to Files"),
            share,
            add,
            options: vec![],
            pictures: vec![],
            pixels: BTreeMap::new(),
            pending: vec![],
            delete,
            find: shared(
                SearchField::new()
                    .with_label("Find in note")
                    .with_placeholder("Find"),
            ),
            matches: Finder::new(),
            count: shared(Text::new("").tone(Tone::Neutral).with_tab_stop(false)),
            previous: tool(IconName::ChevronUp, "Previous match"),
            next: tool(IconName::ChevronDown, "Next match"),
        }
    }

    fn refresh_menu(&mut self, data: &Data) {
        fn group(options: &mut Vec<MenuItem>, items: impl Iterator<Item = MenuItem>) {
            let mut items = items.peekable();
            if items.peek().is_some() {
                options.push(MenuItem::Separator);
                options.extend(items);
            }
        }
        let mut options = vec![MenuItem::action("task", "Checklist item")];
        let links = data.notes.iter().filter(|n| n.id != self.id).map(|item| {
            MenuItem::action(
                format!("notes/{}", item.id),
                format!("Link to {}", item.title),
            )
        });
        let images = data
            .files
            .iter()
            .filter(|f| matches!(f.what, Stored::Picture(_)))
            .map(|file| {
                MenuItem::action(
                    format!("files/{}", file.id),
                    format!("Picture from {}", file.name),
                )
            });
        group(&mut options, links);
        group(&mut options, images);
        if options != self.options {
            *self.add.borrow_mut() = MenuButton::new("Add", options.clone());
            self.options = options;
        }
    }

    /// Offers blocks after a slash at the beginning of a line, and other notes to link to.
    fn offer(&self, data: &Data) {
        let mut field = self.field.borrow_mut();
        if let Some(chosen) = field.take_intent() {
            self.insert(&chosen, data);
        }
        let asked = {
            let note = self.note.borrow();
            let typed = note.leading_query('/');
            typed.map(|r| (r.clone(), note.source()[r.start + 1..r.end].to_lowercase()))
        };
        let Some((range, query)) = asked else {
            return field.dismiss();
        };
        let Some(token) = field.begin(range) else {
            return;
        };
        let blocks = BLOCKS.iter().filter(|b| {
            let name = b.1.to_lowercase();
            b.0.starts_with(&query)
                || name.split(' ').any(|w| w.starts_with(&query))
                || name.starts_with(&query)
        });
        let blocks = blocks.map(|b| Suggestion::new(b.0, b.1).with_status(b.2));
        let others = data.notes.iter().filter(|n| n.id != self.id);
        let named = others.filter(|n| !query.is_empty() && n.title.to_lowercase().contains(&query));
        let links = named.map(|n| {
            Suggestion::new(format!("notes/{}", n.id), n.title.clone()).with_status("Link")
        });
        let rows = blocks.chain(links).map(CompletionItem::from_suggestion);
        field.supply(token, rows.collect());
    }

    fn insert(&self, chosen: &CompletionIntent, data: &Data) {
        let mut note = self.note.borrow_mut();
        let range = chosen.range.clone();
        if let Some(block) = BLOCKS.iter().find(|b| b.0 == chosen.key) {
            note.insert_block(range, block.3, block.4.clone());
        } else if let Some(link) = link_to(&chosen.key, data) {
            let end = link.len();
            note.insert_block(range, &link, end..end);
        }
    }

    // Append a block in a single undo step, without replacing any selected text.
    fn append(&self, key: &str, data: &Data) -> bool {
        let mut note = self.note.borrow_mut();
        let mut text = String::new();
        if !note.source().is_empty() && !note.source().ends_with("\n\n") {
            text.push_str(if note.source().ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            });
        }
        if key == "task" {
            text.push_str("- [ ] ");
        } else {
            let Some(link) = link_to(key, data) else {
                return false;
            };
            text.push_str(&link);
            text.push_str("\n\n");
        }
        let end = note.source().len();
        note.document()
            .plan(end..end, &text)
            .is_some_and(|edit| note.apply_edit(edit))
    }

    fn refresh_pictures(&mut self, data: &Data) {
        let mut note = self.note.borrow_mut();
        let images: Vec<_> = note
            .document()
            .blocks()
            .iter()
            .filter_map(|block| {
                let line = note.source()[block.range.clone()].trim();
                let (alt, file) = line
                    .strip_prefix("![")?
                    .strip_suffix(')')?
                    .split_once("](https://example.com/files/")?;
                let file = file.parse().ok()?;
                Some(Picture {
                    byte: block.range.start,
                    alt: alt.into(),
                    file,
                    index: image_index(data, file),
                })
            })
            .collect();
        if self.pictures == images {
            return;
        }
        self.pending.clear();
        for image in &images {
            let mut block = PictureBlock::new(image.file.to_string(), &image.alt);
            let state = match image.index {
                Some(index) => match self.pixels.get(&index) {
                    Some(pixels) => ImageState::Ready(pixels.clone()),
                    None => {
                        self.pending.push((block.token(), index));
                        ImageState::Loading
                    }
                },
                None => ImageState::Unavailable,
            };
            block.set_state(block.token(), state);
            note.attach_picture(image.byte, block);
        }
        self.pictures = images;
    }

    // Draw one requested picture per frame. Identical sources share their pixels,
    // including while typing shifts the positions of images below the caret.
    fn load_picture(&mut self, root: &mut Root) {
        if let Some((token, index)) = self.pending.pop() {
            let image = self.pixels.entry(index).or_insert_with(|| picture(index));
            self.note
                .borrow_mut()
                .set_picture_state(token, ImageState::Ready(image.clone()));
            root.repaint();
        }
    }

    fn picture_action(&mut self, desk: &Desk) {
        let mut note = self.note.borrow_mut();
        let Some(action) = note.take_picture_action() else {
            return;
        };
        let token = match action {
            PictureAction::Open(t) | PictureAction::Copy(t) | PictureAction::Retry(t) => t,
        };
        let Some(id) = note.picture_key(token).and_then(|key| key.parse().ok()) else {
            return;
        };
        let Some(index) = image_index(&desk.store.borrow(), id) else {
            desk.trouble("This picture is no longer available.");
            return;
        };
        match action {
            PictureAction::Open(_) => desk.go(Target::File(id)),
            PictureAction::Copy(_) => {
                let image = self.pixels.entry(index).or_insert_with(|| picture(index));
                let bytes = rusty_gui::png::encode_png(image.width(), image.height(), image.rgba());
                if SystemClipboard::new().write_image(&bytes).is_ok() {
                    desk.say("Picture copied", None);
                } else {
                    desk.trouble("Could not copy the picture.");
                }
            }
            PictureAction::Retry(_) => {
                self.pending.push((token, index));
            }
        }
    }

    fn clear_match(&self) {
        let mut note = self.note.borrow_mut();
        if let Some(range) = self.matches.current_match() {
            if note.selection().as_ref() == Some(&range) {
                note.activate_at(range.end);
            }
        }
    }

    fn search(&mut self, edited: bool) {
        let changed = self.find.borrow_mut().take_changed();
        let back = self.previous.borrow_mut().was_clicked();
        let next = self.next.borrow_mut().was_clicked();
        if !changed && !back && !next && !edited {
            return;
        }
        let query = self.find.borrow();
        if query.value().is_empty() {
            if changed {
                self.clear_match();
                self.matches = Finder::new();
                put(
                    &self.actions,
                    Row::new()
                        .with_gap(space().touch_gap)
                        .push(self.add.clone())
                        .push(self.delete.clone()),
                );
            }
            return;
        }
        if changed || edited {
            let mut matches = Finder::new();
            matches.set_query(query.value());
            let note = self.note.borrow();
            let near = if changed {
                0
            } else {
                note.selection().map_or(0, |r| r.start)
            };
            matches.update(&Document::new(note.source()), near);
            drop(note);
            if changed && matches.current().is_none() {
                self.clear_match();
            }
            self.matches = matches;
            let mut count = Container::new(self.count.clone());
            count.spec.align_y = Alignment::Center;
            if self.matches.matches().len() < 2 {
                put(&self.actions, count);
            } else {
                let steps = Row::new()
                    .with_gap(space().touch_gap)
                    .push_sized(count, Sizing::shrink().with_height(Length::Fill))
                    .push(self.previous.clone())
                    .push(self.next.clone());
                put(&self.actions, steps);
            }
        } else if back {
            self.matches.backward();
        } else {
            self.matches.forward();
        }
        let n = self.matches.matches().len();
        let count = match self.matches.current() {
            Some(i) => {
                let more = if self.matches.truncated() { "+" } else { "" };
                format!("{} of {n}{more}", i + 1)
            }
            None => "No matches".into(),
        };
        self.count.borrow_mut().set_text(count);
        // Recount while editing, but never take the caret away from the writer.
        if !edited {
            if let Some(range) = self.matches.current_match() {
                self.note.borrow_mut().select_bytes(range);
            }
        }
    }
}

pub struct Notes {
    desk: Desk,
    columns: Shared<PageColumns>,
    folders: Shared<NavigationTree>,
    folder: &'static str,
    names: BTreeSet<&'static str>,
    create: Shared<IconButton>,
    list: Shared<List>,
    collection: Slot,
    order: Vec<u64>,
    header: Slot,
    tools: Slot,
    body: Slot,
    sharing: Option<super::sharing::Sharing>,
    editor: Option<Editor>,
    /// Notes that the server does not have yet.
    unsaved: BTreeMap<u64, Save>,
    again: Shared<Button>,
}

impl Notes {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let folders = shared(NavigationTree::new([]));
        let create = tool(IconName::Edit, "New note");
        let list = shared(
            List::new(vec![])
                .with_label("Notes in this folder")
                .with_variant(ListVariant::Inset)
                .with_excerpts(true),
        );
        let collection = slot(list.clone());
        let header = slot(Space::fixed(0., 0.));
        let tools = slot(Space::fixed(0., 0.));
        let body = slot(Space::fill());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Notes", padded(folders.clone(), s.s2, s.s2))
                        .with_width(180., 212., 320.),
                )
                .column(
                    PageColumn::new(ALL, collection.clone())
                        .with_width(280., 348., 520.)
                        .with_tools(create.clone()),
                )
                .column(
                    PageColumn::new("Note", body.clone())
                        .with_width(396., 620., 2_000.)
                        .with_header(header.clone())
                        .with_tools(tools.clone()),
                ),
        );
        columns.borrow_mut().show(1);
        let notes = Self {
            desk,
            columns: columns.clone(),
            folders,
            folder: ALL,
            names: Default::default(),
            create,
            list,
            collection,
            order: vec![],
            header,
            tools,
            body,
            sharing: None,
            editor: None,
            unsaved: BTreeMap::new(),
            again: shared(Button::new("Try now")),
        };
        (notes, columns)
    }

    /// Sends what is not saved yet, also what was written in a note one has left since.
    fn save(&mut self, root: &mut Root, event: &Event) {
        let store = self.desk.store.clone();
        let mut data = store.borrow_mut();
        let at_once = matches!(event, Event::KeyDown { key: Key::Character('s' | 'S'), modifiers, .. }
            if modifiers.primary() && !modifiers.shift && !modifiers.alt);
        if at_once || self.again.borrow_mut().was_clicked() {
            for save in self.unsaved.values_mut() {
                *save = Save::send();
            }
        }
        if self.unsaved.is_empty() || !data.online {
            return;
        }
        if let Event::Tick { dt_ms } = event {
            let was = self.unsaved.clone();
            self.unsaved
                .retain(|_, save| match save.after(*dt_ms, &mut data) {
                    Some(next) => {
                        *save = next;
                        true
                    }
                    None => false,
                });
            let kind = |saves: &BTreeMap<u64, Save>| {
                let all = saves.iter();
                let all = all.map(|(id, save)| (*id, std::mem::discriminant(save)));
                all.collect::<Vec<_>>()
            };
            let changed = kind(&was) != kind(&self.unsaved);
            drop(data);
            if changed {
                self.refresh();
                root.repaint();
            } else {
                self.count_down();
            }
        }
        root.request_tick();
    }

    /// The words change every second, the button beside them stays.
    fn count_down(&self) {
        let Some(editor) = &self.editor else { return };
        if let Some(Save::Failed(left)) = self.unsaved.get(&editor.id) {
            let seconds = (left / 1_000.).ceil();
            let words = format!("Not saved. Next try in {seconds:.0} s");
            let mut line = editor.byline.borrow_mut();
            if line.display_text() != words {
                line.set_text(words);
            }
        }
    }

    pub fn share(&mut self, id: u64) {
        self.sharing = Some(super::sharing::Sharing::open(&self.desk, id, false));
    }

    fn show(&mut self, id: u64) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        let Some(note) = data.note(id) else {
            self.desk.trouble("This note is no longer available.");
            return;
        };
        if self.folder != ALL {
            self.folder = note.folder;
        }
        if self.editor.as_ref().is_none_or(|e| e.id != id) {
            self.edit(note);
        }
        drop(data);
        self.refresh();
        self.columns.borrow_mut().show(2);
    }

    fn edit(&mut self, item: &Note) {
        let editor = Editor::new(item);
        put(&self.header, editor.find.clone());
        let byline = Row::new()
            .with_gap(space().s2)
            .with_align(Alignment::Center)
            .push_sized(editor.status.clone(), rest())
            .push(editor.download.clone())
            .push(editor.history.clone())
            .push(editor.share.clone());
        put(&self.tools, editor.actions.clone());
        let page_content = Column::new()
            .with_gap(space().s2)
            .push_sized(padded(byline, space().s2, 0.), rest())
            .push_sized(editor.field.clone(), Sizing::fill());
        put(&self.body, page(page_content, 800.));
        self.editor = Some(editor);
    }

    fn follow(&self, url: &str) {
        if let Some(id) = url
            .strip_prefix("https://example.com/notes/")
            .and_then(|id| id.parse().ok())
        {
            self.desk.go(Target::Note(id));
        } else {
            self.desk.say(
                format!("Link to {}", rusty_gui::untrusted::display_text(url)),
                None,
            );
        }
    }
}

impl Screen for Notes {
    fn react(&mut self, root: &mut Root, event: &Event) {
        super::sharing::Sharing::react(&mut self.sharing, &self.desk, root);
        self.save(root, event);
        if let Some(editor) = &self.editor {
            if editor.resolve.borrow_mut().was_clicked() {
                self.desk.go(Target::Page("conflict", editor.id));
                return;
            }
            if editor.history.borrow_mut().was_clicked() {
                self.desk.go(Target::Page("history", editor.id));
                return;
            }
            if editor.share.borrow_mut().was_clicked() {
                self.share(editor.id);
            }
        }
        let folder = self.folders.borrow_mut().take_event();
        if let Some(NavigationEvent::Open { destination, .. }) = folder {
            if destination == TRASH {
                self.folders.borrow_mut().select(self.folder);
                return self.desk.go(Target::Page("trash", 1));
            }
            self.folder = self.names.get(destination.as_str()).copied().unwrap_or(ALL);
            self.refresh();
            self.columns.borrow_mut().show(1);
        }
        if self.create.borrow_mut().was_clicked() {
            self.desk.go(Target::Command("note"));
        }
        if self.list.borrow_mut().was_activated() {
            if let Some(id) = self
                .list
                .borrow()
                .selected_index()
                .and_then(|i| self.order.get(i))
            {
                self.desk.go(Target::Note(*id));
            }
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        if let Some(key) = editor.add.borrow_mut().take_activated() {
            if !editor.append(&key, &self.desk.store.borrow()) {
                self.desk.trouble("Could not add this to the note.");
            }
        }
        if editor.download.borrow_mut().was_clicked() {
            let note = editor.note.borrow();
            let title = self
                .desk
                .store
                .borrow()
                .note(editor.id)
                .map(|n| n.title.clone());
            let title = title.filter(|t| !t.trim().is_empty());
            // A title may hold what a file name must not.
            let name = title
                .unwrap_or("Untitled".into())
                .replace(['/', '\\', ':'], "-");
            let words = note.source().to_owned();
            let bytes = words.len() as u64;
            self.desk.keep(
                &format!("{name}.md"),
                Stored::Words(Cow::Owned(words)),
                bytes,
            );
        }
        editor.offer(&self.desk.store.borrow());
        let mut note = editor.note.borrow_mut();
        let edited = note.take_edit().is_some();
        if edited {
            while note.take_edit().is_some() {}
            let wait = Save::Waiting(Save::PAUSE);
            self.unsaved.insert(editor.id, wait);
            root.request_tick();
            self.desk
                .store
                .borrow_mut()
                .write_note(editor.id, note.source());
        }
        let link = note.take_activated_link();
        drop(note);
        if matches!(event, Event::Tick { .. }) {
            editor.load_picture(root);
        }
        editor.picture_action(&self.desk);
        editor.search(edited);
        if editor.delete.borrow_mut().was_clicked() {
            let undo = self.desk.store.borrow_mut().delete_note(editor.id);
            self.desk.say("Note deleted", undo);
            self.columns.borrow_mut().show(1);
        }
        if let Some(url) = link {
            self.follow(&url);
        }
    }

    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        // An empty folder stays available after its last note has gone.
        self.names.extend(data.notes.iter().map(|n| n.folder));
        let all = NavigationNode::new(ALL, ALL).with_icon(IconName::Note);
        let trash = NavigationNode::new(TRASH, "Trash").with_icon(IconName::Trash);
        let nodes = self
            .names
            .iter()
            .map(|&f| NavigationNode::new(f, f).with_icon(IconName::Folder));
        self.folders
            .borrow_mut()
            .set_nodes(std::iter::once(all).chain(nodes).chain([trash]));
        self.folders.borrow_mut().select(self.folder);
        self.columns.borrow_mut().set_title(1, self.folder);

        let mut notes: Vec<_> = data
            .notes
            .iter()
            .filter(|n| self.folder == ALL || self.folder == n.folder)
            .collect();
        notes.sort_by_key(|n| std::cmp::Reverse((n.changed, n.id)));
        self.order = notes.iter().map(|n| n.id).collect();
        let open = self.editor.as_ref().map(|e| e.id);
        let selected = notes
            .iter()
            .find(|n| Some(n.id) == open)
            .or_else(|| notes.first());
        if let Some(item) = selected {
            if self
                .editor
                .as_ref()
                .is_none_or(|e| e.id != item.id || e.note.borrow().source() != item.source)
            {
                self.edit(item);
            }
            if let Some(editor) = &mut self.editor {
                editor.refresh_menu(&data);
                editor.refresh_pictures(&data);
                let detail = if item.source.is_empty() {
                    "Start writing below. Use # for a title.".to_owned()
                } else {
                    let author = if item.by == ME {
                        "You"
                    } else {
                        data.person(item.by).name
                    };
                    match self.unsaved.get(&item.id) {
                        Some(Save::Waiting(_)) => format!("{author} · Editing"),
                        Some(Save::Sending(_)) => format!("{author} · Saving…"),
                        _ => format!("{author} · {}", item.changed.short()),
                    }
                };
                let status = if data.online {
                    detail
                } else {
                    format!("Offline · {detail}")
                };
                editor.byline.borrow_mut().set_text(status);
                if data.incoming_edit.as_ref().is_some_and(|e| e.id == item.id) {
                    put(&editor.status, editor.resolve.clone());
                } else if data.online && matches!(self.unsaved.get(&item.id), Some(Save::Failed(_)))
                {
                    let row = || {
                        Row::new()
                            .with_gap(space().s2)
                            .with_align(Alignment::Center)
                    };
                    let narrow = row().push(Text::new("Not saved")).push(self.again.clone());
                    let wide = row()
                        .push(Icon::new(IconName::Warning))
                        .push_sized(editor.byline.clone(), rest())
                        .push(self.again.clone());
                    put(&editor.status, Responsive::new(narrow, wide));
                } else {
                    put(&editor.status, editor.byline.clone());
                }
            }
            put(&self.collection, self.list.clone());
            self.count_down();
        } else {
            put(
                &self.collection,
                EmptyState::new("No notes yet", "Choose New note to start writing."),
            );
            self.editor = None;
            put(&self.header, Space::fixed(0., 0.));
            put(&self.tools, Space::fixed(0., 0.));
            put(&self.body, Space::fill());
        }
        let rows = notes
            .iter()
            .map(|n| {
                let text = n
                    .source
                    .strip_prefix("# ")
                    .map_or(n.source.as_str(), |heading| {
                        heading.split_once('\n').map_or("", |(_, body)| body)
                    });
                let detail = if self.folder == ALL {
                    n.folder
                } else if n.by == ME {
                    "You"
                } else {
                    data.person(n.by).name
                };
                let title = if n.title.is_empty() {
                    "Untitled"
                } else {
                    &n.title
                };
                ListRowItem::new(n.id.to_string(), title)
                    .with_description(if data.settings.note_previews {
                        format!("{detail}\n{}", parse_markdown(text).plain_text(140))
                    } else {
                        detail.to_owned()
                    })
                    .with_meta(match self.unsaved.get(&n.id) {
                        Some(Save::Failed(_)) => "Not saved".into(),
                        _ => n.changed.short(),
                    })
            })
            .collect();
        let mut list = self.list.borrow_mut();
        list.set_items(rows);
        list.set_selected_id(selected.map(|n| n.id.to_string()).as_deref());
    }

    fn open(&mut self, target: &Target) {
        match target {
            Target::Note(id) => self.show(*id),
            Target::Command("note") => {
                let folder = if self.folder == ALL {
                    "Private"
                } else {
                    self.folder
                };
                let id = self.desk.store.borrow_mut().new_note(folder);
                self.show(id);
            }
            _ => {}
        }
    }

    fn busy(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| !e.pending.is_empty())
    }

    fn deep(&self) -> bool {
        self.columns.borrow().shown() == 2
    }
}
