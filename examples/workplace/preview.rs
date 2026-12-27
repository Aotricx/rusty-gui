//! A file of a mail or a chat, looked at without leaving the page.
use super::{data::*, parts::*, pictures::picture};
use rusty_gui::{pdf::PdfReader, prelude::*};

/// Loading a file takes this long the first time.
const LOAD_MS: f32 = 500.;
/// A document that is larger is only saved, so that nobody waits for minutes.
const LARGEST: u64 = 12_000_000;
const STEPS: [f32; 5] = [1., 1.5, 2., 3., 4.];

enum Shown {
    Loading(f32),
    Offline(Shared<Button>),
    Picture(Shared<ImageViewport>),
    Other,
}
pub struct Preview {
    files: Vec<Attached>,
    at: usize,
    shown: Shown,
    head: Slot,
    body: Slot,
    below: Slot,
    before: Shared<IconButton>,
    after: Shared<IconButton>,
    smaller: Shared<IconButton>,
    larger: Shared<IconButton>,
    save: Shared<Button>,
    find: Shared<Button>,
}

impl Data {
    /// What is in an attachment: a file with this name, or what only came along with a mail.
    fn inside(&self, name: &str) -> Stored {
        let file = self.files.iter().find(|f| f.name == name);
        match (file, name) {
            (Some(file), _) => file.what.clone(),
            (_, "Whale 1.png") => Stored::Picture(4),
            (_, "Whale 2.png") => Stored::Picture(5),
            (_, "Names.txt") => Stored::Words(NAMES.into()),
            (_, name) if name.ends_with(".pdf") => Stored::Pdf,
            _ => Stored::Other,
        }
    }
}

impl Preview {
    pub fn open(root: &mut Root, desk: &Desk, files: Vec<Attached>, at: usize) -> Self {
        let button = |icon, name: &str| {
            shared(IconButton::new(icon, name).with_variant(IconButtonVariant::Ghost))
        };
        let mut preview = Self {
            files,
            at,
            shown: Shown::Other,
            head: slot(Space::fixed(0., 0.)),
            body: slot(Space::fill()),
            below: slot(Space::fixed(0., 0.)),
            before: button(IconName::ChevronLeft, "Previous file"),
            after: button(IconName::ChevronRight, "Next file"),
            smaller: button(IconName::Minus, "Smaller"),
            larger: button(IconName::Plus, "Larger"),
            save: main_button("Save to Files"),
            find: shared(Button::new("Open in Files")),
        };
        preview.load(root, desk);
        let s = space();
        let page = Column::new()
            .with_gap(s.s3)
            .push_sized(preview.head.clone(), rest())
            .push_sized(preview.body.clone(), Sizing::fill())
            .push_sized(preview.below.clone(), rest());
        let dialog = Dialog::new("Preview")
            .with_size(DialogSize::Lg)
            .with_body_height(s.s8 * 16.)
            .with_content(page, Some(preview.save.id()));
        root.show("preview", dialog);
        preview
    }
    fn file(&self) -> Option<&Attached> {
        self.files.get(self.at)
    }
    /// Shows the file, or asks for it first.
    fn load(&mut self, root: &mut Root, desk: &Desk) {
        let Some(file) = self.file().cloned() else {
            return;
        };
        let data = desk.store.borrow();
        let too_large = file.bytes > LARGEST;
        if too_large || data.looked_at.contains(&file.name) {
            drop(data);
            self.show(desk, too_large);
        } else if data.online {
            self.shown = Shown::Loading(LOAD_MS);
            put(&self.body, Skeleton::new());
            root.request_tick();
        } else {
            let again = shared(Button::new("Try again"));
            let words = "The file was not loaded before the connection went away.";
            let page = Column::new()
                .with_gap(space().s4)
                .push(EmptyState::new("You’re offline", words))
                .push(again.clone());
            put(&self.body, page);
            self.shown = Shown::Offline(again);
        }
        self.header();
        let mut below = Row::new().with_gap(space().s2).push(self.save.clone());
        if desk
            .store
            .borrow()
            .files
            .iter()
            .any(|f| f.name == file.name)
        {
            below = below.push(self.find.clone());
        }
        put(&self.below, below);
        root.repaint();
    }
    fn header(&self) {
        let Some(file) = self.file() else { return };
        let s = space();
        let mut about = size(file.bytes);
        if self.files.len() > 1 {
            about = format!("{} of {}, {about}", self.at + 1, self.files.len());
        }
        let words = Column::new()
            .with_gap(s.s0_5)
            .push(Text::new(&file.name).weight(FontWeight::SemiBold))
            .push(Text::new(about).tone(Tone::Neutral));
        let mut row = Row::new()
            .with_gap(s.s1)
            .with_align(Alignment::Center)
            .push_sized(words, rest());
        if matches!(self.shown, Shown::Picture(_)) {
            row = row.push(self.smaller.clone()).push(self.larger.clone());
        }
        if self.files.len() > 1 {
            row = row.push(self.before.clone()).push(self.after.clone());
        }
        put(&self.head, row);
    }
    fn show(&mut self, desk: &Desk, too_large: bool) {
        let Some(file) = self.file().cloned() else {
            return;
        };
        let data = desk.store.borrow();
        self.shown = Shown::Other;
        if too_large {
            let words = "It is too large for a preview. Save it and open it in Files.";
            put(&self.body, EmptyState::new("No preview", words));
            return;
        }
        match data.inside(&file.name) {
            Stored::Picture(which) => {
                let mut view = ImageViewport::new(picture(which)).with_alt(&file.name);
                view.set_mode(ImageMode::Fit);
                let view = shared(view);
                put(&self.body, view.clone());
                self.shown = Shown::Picture(view);
            }
            Stored::Pdf => {
                let known = data.files.iter().find(|f| f.name == file.name);
                let view = match known {
                    Some(file) => super::files::pdf(file.id),
                    None => PdfView::new(PdfReader::from_bytes(offer())),
                };
                put(&self.body, view);
            }
            Stored::Words(text) => put(&self.body, MarkdownView::new(&text)),
            Stored::Sheet(rows) => {
                let shape = (rows.len(), rows.first().map_or(0, |r| r.len()));
                let cell = move |r: usize, c: usize| Some(rows.get(r)?.get(c)?.to_string());
                put(
                    &self.body,
                    MatrixView::new(shape, cell)
                        .with_header(true)
                        .with_label(&file.name),
                );
            }
            Stored::Folder | Stored::Other => {
                let words = "Files of this kind open in the program they were made with.";
                put(&self.body, EmptyState::new("No preview", words));
            }
        }
    }
    fn zoom(&self, larger: bool) {
        let Shown::Picture(view) = &self.shown else {
            return;
        };
        let now = view.borrow().zoom();
        let next = if larger {
            STEPS.into_iter().find(|&step| step > now + 0.01)
        } else {
            STEPS.into_iter().rev().find(|&step| step < now - 0.01)
        };
        if let Some(step) = next {
            view.borrow_mut().set_mode(ImageMode::Factor(step));
        }
    }
    pub fn react(preview: &mut Option<Self>, root: &mut Root, desk: &Desk, event: &Event) {
        let Some(open) = preview else { return };
        if root.take_answer("preview").is_some() || !root.is_dialog_open() {
            *preview = None;
            return;
        }
        if let (Shown::Loading(left), Event::Tick { dt_ms }) = (&mut open.shown, event) {
            *left -= dt_ms;
            if *left <= 0. {
                if let Some(file) = open.file() {
                    desk.store.borrow_mut().looked_at.push(file.name.clone());
                }
                open.load(root, desk);
            }
        }
        if matches!(open.shown, Shown::Loading(_)) {
            root.request_tick();
        }
        let again = matches!(&open.shown, Shown::Offline(b) if b.borrow_mut().was_clicked());
        if again {
            open.load(root, desk);
        }
        let last = open.files.len().saturating_sub(1);
        let mut to = open.at;
        if open.before.borrow_mut().was_clicked() {
            to = to.checked_sub(1).unwrap_or(last);
        }
        if open.after.borrow_mut().was_clicked() {
            to = if to == last { 0 } else { to + 1 };
        }
        if to != open.at {
            open.at = to;
            open.load(root, desk);
        }
        if open.smaller.borrow_mut().was_clicked() {
            open.zoom(false);
        }
        if open.larger.borrow_mut().was_clicked() {
            open.zoom(true);
        }
        let Some(file) = open.file().cloned() else {
            return;
        };
        if open.save.borrow_mut().was_clicked() {
            root.close_dialog();
            desk.attachment(AttachmentEvent::Save(file.name.clone()), &open.files);
        }
        if open.find.borrow_mut().was_clicked() {
            let data = desk.store.borrow();
            let known = data.files.iter().find(|f| f.name == file.name);
            if let Some(known) = known {
                root.close_dialog();
                desk.go(Target::File(known.id));
            }
        }
    }
}

const NAMES: &str = "# The painters\n\n\
    1. Mara, blue whale\n2. Tom, the whale with a hat\n3. Ines, mother and child\n\
    4. Jonas, sperm whale\n\nAll 24 come from class 3b.";

/// An offer as a document. Its table of contents of bytes is counted here.
fn offer() -> Vec<u8> {
    let lines = [
        (13, 46, 552, "OFFER 2041   /   LAMPS"),
        (28, 46, 494, "Sixteen track lights"),
        (13, 46, 440, "Room 3      6 lamps      1,170.00"),
        (13, 46, 418, "Room 7      5 lamps         975.00"),
        (13, 46, 396, "Room 12    5 lamps         975.00"),
        (18, 46, 350, "Together      3,120.00"),
        (13, 46, 300, "Valid until 26 June. The fitting is included."),
    ];
    let mut text = String::from("BT\n");
    for (size, x, y, words) in lines {
        text += &format!("/F {size} Tf\n1 0 0 1 {x} {y} Tm ({words}) Tj\n");
    }
    text += "ET";
    let parts = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 430 610] \
         /Resources << /Font << /F 4 0 R >> >> /Contents 5 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut places = String::from("0000000000 65535 f\r\n");
    for (i, part) in parts.iter().enumerate() {
        places += &format!("{:010} 00000 n\r\n", out.len());
        out += &format!("{} 0 obj\n{part}\nendobj\n", i + 1);
    }
    let start = out.len();
    out += &format!(
        "xref\n0 6\n{places}trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n{start}\n%%EOF\n"
    );
    out.into_bytes()
}
