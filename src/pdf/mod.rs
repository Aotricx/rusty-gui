//! Reads PDF documents and draws their pages, with nothing but this library.
//!
//! ```no_run
//! use rusty_gui::pdf::{PdfDocument, PdfPart};
//!
//! let bytes = std::fs::read("report.pdf")?;
//! let document = PdfDocument::open(bytes)?;
//! if let Some(size) = document.page_size(0) {
//!     let picture = document.draw(PdfPart::whole(0, size, 2.0));
//!     println!("{} pages, {:?}", document.page_count(), picture.is_some());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A document is data from somebody else. It can draw, name addresses and nothing more: scripts,
//! forms that send something and files inside a document are never run or opened.
//! [`PdfView`](crate::widgets::PdfView) shows one with scrolling, search and selection.

mod budget;
pub use budget::PdfLimits;
mod cmap;
mod color;
mod crypt;
mod detected_headings;
mod fax;
mod file;
mod filter;
mod font;
mod function;
mod image;
mod jbig2;
mod jpx;
mod names;
mod object;
mod page;
mod paint;
mod quote;
mod shade;
mod source;
mod system;
mod text;
mod text_search;
mod type1;

use crate::geometry::{Rect, Size};
use crate::scene::ImageData;
use crypt::Refused;
pub use detected_headings::{DetectedHeading, DetectedHeadings};
use file::File;
use function::numbers;
use object::{Dict, Lexer, Object};
use page::{Job, Shared, words};
use paint::{Area, Matrix, Surface};
pub use quote::{PdfQuote, QuoteMatch};
pub use source::{PageIssue, PageOperation, PdfAsk, PdfNews, PdfReader, PdfSource, PdfSummary};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
pub use text::{PdfLetter, PdfText};
pub use text_search::SearchOptions;

/// Pages one document can have, and branches of the lists that lead to them.
const MAX_PAGES: usize = 1_000_000;
const MAX_LIST: usize = 1_000_000;
const MAX_DEPTH: usize = 64;
/// Pixels of one drawing.
const MAX_PIXELS: u64 = 1 << 27;

/// Why a document does not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfError {
    /// Reading exceeded a resource limit.
    TooLarge,
    /// It has a password, and the one that was given is not it.
    Password,
    /// It is encrypted in a way that needs more than a password, such as a certificate.
    Encryption,
    /// It is not a PDF, or too much of it is missing.
    Broken,
}
impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Password => "This document needs its password.",
            Self::Encryption => "This document is encrypted in a way that is not supported.",
            Self::TooLarge => "This PDF is too large to show here",
            Self::Broken => "This is not a PDF document, or it is damaged.",
        })
    }
}
impl std::error::Error for PdfError {}

/// A part of a page at one magnification, in pixels of the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfPart {
    /// The page, counted from 0.
    pub page: usize,
    /// Pixels for each point. A point is 1/72 of an inch.
    pub scale: f32,
    /// Pixels to the left of the part.
    pub x: u32,
    /// Pixels above the part.
    pub y: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Quarters by which a person turned it, clockwise. All other numbers are for the page as it
    /// is after that.
    pub turns: u8,
}
impl PdfPart {
    /// A whole page. `size` is that of [`PdfDocument::page_size`].
    pub fn whole(page: usize, size: Size, scale: f32) -> Self {
        let side = |v: f32| (v * scale).round().max(1.) as u32;
        Self {
            page,
            scale,
            x: 0,
            y: 0,
            width: side(size.width),
            height: side(size.height),
            turns: 0,
        }
    }
}

/// Where a link or a heading leads.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfTarget {
    /// A place in the same document.
    Page {
        /// The page, counted from 0.
        page: usize,
        /// Points from the top of the page, when it names a place.
        top: Option<f32>,
    },
    /// An address outside. Check it as you check every address somebody else wrote.
    Address(String),
}
/// A place on a page that leads somewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfLink {
    /// In points from the top left corner of the page.
    pub rect: Rect,
    /// Where it leads.
    pub target: PdfTarget,
}
/// One line of the table of contents.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfHeading {
    /// What it says.
    pub title: String,
    /// 0 for the outermost.
    pub depth: usize,
    /// Where it leads.
    pub target: Option<PdfTarget>,
}

struct Page {
    dict: Arc<Dict>,
    resources: Arc<Dict>,
    /// Left, bottom, right, top.
    frame: [f64; 4],
    /// Quarters, clockwise.
    turns: u8,
    unit: f64,
}
impl Page {
    /// From the numbers of the document to pixels that count from the top left.
    fn map(&self, scale: f64, turns: u8) -> Matrix {
        let [x0, y0, x1, y1] = self.frame;
        let s = scale * self.unit;
        Matrix(match (self.turns + turns % 4) % 4 {
            1 => [0., s, s, 0., -y0 * s, -x0 * s],
            2 => [-s, 0., 0., s, x1 * s, -y0 * s],
            3 => [0., -s, -s, 0., y1 * s, x1 * s],
            _ => [s, 0., 0., -s, -x0 * s, y1 * s],
        })
    }
    fn size(&self) -> [f64; 2] {
        let [x0, y0, x1, y1] = self.frame;
        let (w, h) = ((x1 - x0) * self.unit, (y1 - y0) * self.unit);
        if self.turns % 2 == 1 { [h, w] } else { [w, h] }
    }
}

struct Inner {
    shared: Arc<Shared>,
    pages: Vec<Page>,
    /// The page that has an object number.
    numbers: HashMap<u32, usize>,
    names: OnceLock<HashMap<Vec<u8>, Object>>,
}

/// An opened document. Copies share everything, also between threads.
#[derive(Clone)]
pub struct PdfDocument(Arc<Inner>);
impl std::fmt::Debug for PdfDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfDocument")
            .field("pages", &self.page_count())
            .finish()
    }
}

/// What a page gets from the branch it hangs on.
#[derive(Clone, Default)]
struct Given {
    resources: Object,
    media: Object,
    crop: Object,
    rotate: Object,
}
impl Given {
    fn with(&self, dict: &Dict) -> Self {
        let own = |key: &str, or: &Object| match dict.raw(key) {
            Object::Null => or.clone(),
            other => other.clone(),
        };
        Self {
            resources: own("Resources", &self.resources),
            media: own("MediaBox", &self.media),
            crop: own("CropBox", &self.crop),
            rotate: own("Rotate", &self.rotate),
        }
    }
}

fn sorted([x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}
fn frame(file: &File, object: &Object) -> Option<[f64; 4]> {
    let list = file.get(object);
    let list: Vec<f64> = list
        .list()?
        .iter()
        .filter_map(|v| file.get(v).number())
        .collect();
    let out = sorted(list.try_into().ok()?);
    let whole = out.iter().all(|v| v.is_finite() && v.abs() < 1e7);
    (whole && out[2] - out[0] >= 0.01 && out[3] - out[1] >= 0.01).then_some(out)
}
fn dict_of(file: &File, object: &Object) -> Option<Arc<Dict>> {
    match file.get(object) {
        Object::Dict(dict) => Some(dict),
        other => other.dict().cloned().map(Arc::new),
    }
}
fn to_rect([x0, y0, x1, y1]: [f64; 4]) -> Rect {
    Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)
}
/// A dictionary written here.
fn own_dict(text: &str) -> Arc<Dict> {
    match Lexer::new(text.as_bytes(), 0).value() {
        Some(Object::Dict(dict)) => dict,
        _ => Arc::default(),
    }
}

impl PdfDocument {
    /// Opens a document that has no password.
    pub fn open(bytes: impl Into<Arc<Vec<u8>>>) -> Result<Self, PdfError> {
        Self::open_with_password(bytes, "")
    }
    /// Opens a document with the password of its reader or of its owner. What its owner does not
    /// want to be done with it, such as copying, is not looked at.
    pub fn open_with_password(
        bytes: impl Into<Arc<Vec<u8>>>,
        password: &str,
    ) -> Result<Self, PdfError> {
        Self::open_with_limits(bytes, password, PdfLimits::default())
    }
    /// Open a document with explicit resource limits. Use an empty password for ordinary files.
    pub fn open_with_limits(
        bytes: impl Into<Arc<Vec<u8>>>,
        password: &str,
        limits: PdfLimits,
    ) -> Result<Self, PdfError> {
        let bytes = bytes.into();
        if bytes.len() > limits.input_bytes || limits.time.is_zero() {
            return Err(PdfError::TooLarge);
        }
        let budget = budget::Budget::new(limits);
        let mut left = limits.time.as_secs_f64();
        let scope = budget.scope(None, &mut left);
        let opened = File::open(bytes, password, budget.clone());
        if budget.exhausted() {
            return Err(PdfError::TooLarge);
        }
        let file = opened.map_err(|e| match e {
            Refused::Password => PdfError::Password,
            Refused::Unknown => PdfError::Encryption,
        })?;
        let root = file.get(file.trailer().raw("Root"));
        if file.budget.exhausted() {
            return Err(PdfError::TooLarge);
        }
        let root = root.dict().ok_or(PdfError::Broken)?;
        let hidden = hidden(&file, root);
        let mut pages = Vec::new();
        let mut known = HashMap::new();
        // Pages are the leaves of a tree. Those still to look at, the first one last.
        let mut open = vec![(root.raw("Pages").clone(), Given::default(), 0)];
        let mut seen = HashSet::new();
        let mut looked = 0;
        while let Some((object, given, depth)) = open.pop() {
            if !budget.spend(128) {
                return Err(PdfError::TooLarge);
            }
            looked += 1;
            if looked > MAX_LIST || pages.len() >= MAX_PAGES {
                return Err(PdfError::TooLarge);
            }
            let number = match &object {
                Object::Ref((number, _)) => Some(*number),
                _ => None,
            };
            let Some(dict) = dict_of(&file, &object) else {
                continue;
            };
            let given = given.with(&dict);
            let kids = file.entry(&dict, "Kids");
            if let (Some(kids), true) = (kids.list(), file.entry(&dict, "Contents").is_null()) {
                // A branch that hangs on itself would never end.
                if depth >= MAX_DEPTH.min(limits.nesting)
                    || !budget.spend(kids.len().saturating_mul(192))
                {
                    return Err(PdfError::TooLarge);
                }
                if number.is_none_or(|n| seen.insert(n)) {
                    let kids = kids.iter().rev();
                    open.extend(kids.map(|k| (k.clone(), given.clone(), depth + 1)));
                }
                continue;
            }
            if let Some(number) = number {
                known.entry(number).or_insert(pages.len());
            }
            pages.push(page(&file, dict, &given));
        }
        drop(scope);
        if budget.exhausted() {
            return Err(PdfError::TooLarge);
        }
        if pages.is_empty() {
            return Err(PdfError::Broken);
        }
        Ok(Self(Arc::new(Inner {
            shared: Arc::new(Shared {
                file,
                fonts: Mutex::default(),
                pictures: Mutex::default(),
                hidden,
            }),
            pages,
            numbers: known,
            names: OnceLock::new(),
        })))
    }

    /// A limit reached after opening the file. Further page requests then return
    /// `None` on this document and all its clones.
    pub fn error(&self) -> Option<PdfError> {
        self.0
            .shared
            .file
            .budget
            .exhausted()
            .then_some(PdfError::TooLarge)
    }
    /// How many pages it has. At least one.
    pub fn page_count(&self) -> usize {
        self.0.pages.len()
    }
    /// The size of a page in points, as it is shown.
    pub fn page_size(&self, page: usize) -> Option<Size> {
        let [w, h] = self.0.pages.get(page)?.size();
        Some(Size::new(w as f32, h as f32))
    }
    /// What the document calls itself.
    pub fn title(&self) -> Option<String> {
        let file = &self.0.shared.file;
        let mut left = file.budget.limits.time.as_secs_f64();
        let _scope = file.budget.scope(None, &mut left);
        let info = file.get(file.trailer().raw("Info"));
        let title = words(file.entry(info.dict()?, "Title").text()?);
        let title = title.trim();
        (!title.is_empty()).then(|| title.to_owned())
    }

    /// Draws a part of a page on white. `None` when there is no such page, or nothing of it in
    /// the part, or when [a limit](Self::error) was reached.
    pub fn draw(&self, part: PdfPart) -> Option<ImageData> {
        let mut work = self.drawing(part)?;
        while work.go_on(usize::MAX) {}
        work.picture()
    }
    /// The letters of a page and where they are. Returns `None` for a missing
    /// page or when [a limit](Self::error) was reached.
    pub fn text(&self, page: usize) -> Option<PdfText> {
        let mut work = self.reading(page)?;
        while work.go_on(usize::MAX) {}
        (!self.0.shared.file.budget.exhausted()).then(|| work.text())
    }
    pub(crate) fn drawing(&self, part: PdfPart) -> Option<PageWork> {
        let page = self.0.pages.get(part.page)?;
        if !(part.scale.is_finite() && part.scale > 0.) {
            return None;
        }
        let far = |from: u32, size: u32| i32::try_from(from.checked_add(size)?).ok();
        let mut size = page.size();
        if part.turns % 2 == 1 {
            size.reverse();
        }
        let [w, h] = size;
        let scale = f64::from(part.scale);
        let area = Area {
            x0: i32::try_from(part.x).ok()?,
            y0: i32::try_from(part.y).ok()?,
            x1: far(part.x, part.width)?,
            y1: far(part.y, part.height)?,
        };
        let inside = Area::around([0., 0., w * scale, h * scale]);
        let pixels = u64::from(part.width) * u64::from(part.height);
        let budget = &self.0.shared.file.budget;
        if pixels > MAX_PIXELS.min(budget.limits.pixels) {
            budget.fail();
            return None;
        }
        if budget.exhausted() || area.cut(inside).is_empty() {
            return None;
        }
        // The page is a group of its own that lies on the paper at the end.
        let surface = Surface::new(area, [0; 4]);
        let shared = Arc::clone(&self.0.shared);
        let job = Job::new(shared, page.map(scale, part.turns), area, Some(surface));
        Some(self.work(part.page, job, true))
    }
    pub(crate) fn reading(&self, page: usize) -> Option<PageWork> {
        let own = self.0.pages.get(page)?;
        let [w, h] = own.size();
        let area = Area::around([0., 0., w, h]);
        let job = Job::new(Arc::clone(&self.0.shared), own.map(1., 0), area, None);
        Some(self.work(page, job, false))
    }
    fn work(&self, number: usize, mut job: Job, paints: bool) -> PageWork {
        let file = &self.0.shared.file;
        let mut left = file.budget.limits.time.as_secs_f64();
        let scope = file.budget.scope(Some(number), &mut left);
        let page = &self.0.pages[number];
        let contents = file.entry(&page.dict, "Contents");
        let mut data = Vec::new();
        match &contents {
            Object::List(list) => {
                for part in list.iter().take(MAX_LIST) {
                    if file.budget.exhausted() {
                        break;
                    }
                    if let Some(s) = file.get(part).stream() {
                        let next = file.data_of(s);
                        if !file.budget.spend(next.len() + 1)
                            || data.len().saturating_add(next.len()) >= filter::MAX_OUTPUT
                        {
                            file.budget.fail();
                            break;
                        }
                        data.extend(next);
                        data.push(b'\n');
                    }
                }
            }
            other => {
                if let Some(s) = other.stream() {
                    data = file.data_of(s);
                }
            }
        }
        job.push(data.into(), Arc::clone(&page.resources));
        let mut marks: Vec<Object> = Vec::new();
        if paints {
            let list = file.entry(&page.dict, "Annots");
            marks.extend(list.list().unwrap_or_default().iter().rev().cloned());
        }
        drop(scope);
        PageWork {
            left,
            document: self.clone(),
            page: number,
            job,
            marks,
        }
    }

    /// The links of a page.
    pub fn links(&self, page: usize) -> Vec<PdfLink> {
        let Some(own) = self.0.pages.get(page) else {
            return Vec::new();
        };
        let file = &self.0.shared.file;
        let mut left = file.budget.limits.time.as_secs_f64();
        let _scope = file.budget.scope(Some(page), &mut left);
        let map = own.map(1., 0);
        let marks = file.entry(&own.dict, "Annots");
        let marks = marks
            .list()
            .unwrap_or_default()
            .iter()
            .take_while(|_| !file.budget.exhausted());
        marks
            .filter_map(|mark| {
                let mark = dict_of(file, mark)?;
                if file.entry(&mark, "Subtype").name() != Some("Link") {
                    return None;
                }
                Some(PdfLink {
                    rect: to_rect(map.bounds(frame(file, mark.raw("Rect"))?)),
                    target: self.leads(&mark)?,
                })
            })
            .collect()
    }
    /// The table of contents. Empty when the document has none.
    pub fn headings(&self) -> Vec<PdfHeading> {
        let file = &self.0.shared.file;
        let mut left = file.budget.limits.time.as_secs_f64();
        let _scope = file.budget.scope(None, &mut left);
        let root = file.get(file.trailer().raw("Root"));
        let top = root.dict().map(|r| file.entry(r, "Outlines"));
        let mut out = Vec::new();
        let mut open = Vec::new();
        if let Some(top) = top.as_ref().and_then(Object::dict) {
            open.push((top.raw("First").clone(), 0));
        }
        let mut seen = HashSet::new();
        while let Some((object, depth)) = open.pop() {
            if let Object::Ref((number, _)) = object {
                if !seen.insert(number) {
                    continue;
                }
            }
            let Some(item) = dict_of(file, &object) else {
                continue;
            };
            if out.len() >= MAX_LIST || !file.budget.spend(128) {
                file.budget.fail();
                return Vec::new();
            }
            let title = file.entry(&item, "Title");
            if !file
                .budget
                .spend(title.text().unwrap_or_default().len().saturating_mul(4))
            {
                return Vec::new();
            }
            out.push(PdfHeading {
                title: words(title.text().unwrap_or_default()).trim().to_owned(),
                depth,
                target: self.leads(&item),
            });
            open.push((item.raw("Next").clone(), depth));
            if depth < MAX_DEPTH {
                open.push((item.raw("First").clone(), depth + 1));
            }
        }
        out
    }
    /// Where something with an action or a destination leads.
    fn leads(&self, dict: &Dict) -> Option<PdfTarget> {
        let file = &self.0.shared.file;
        let to = file.entry(dict, "Dest");
        if !to.is_null() {
            return self.place(&to);
        }
        let action = file.entry(dict, "A");
        let action = action.dict()?;
        match file.entry(action, "S").name()? {
            "GoTo" => self.place(&file.entry(action, "D")),
            "URI" => {
                let target = file.entry(action, "URI");
                let bytes = target.text()?;
                if !file.budget.spend(bytes.len().saturating_mul(4)) {
                    return None;
                }
                let address = words(bytes);
                Some(PdfTarget::Address(address.trim().to_owned()))
            }
            "Named" => {
                let last = self.page_count() - 1;
                let page = match file.entry(action, "N").name()? {
                    "FirstPage" => 0,
                    "LastPage" => last,
                    _ => return None,
                };
                Some(PdfTarget::Page { page, top: None })
            }
            _ => None,
        }
    }
    fn place(&self, to: &Object) -> Option<PdfTarget> {
        let file = &self.0.shared.file;
        let named = match to {
            Object::Name(name) => Some(name.chars().map(|c| c as u8).collect::<Vec<u8>>()),
            Object::Text(text) => Some(text.to_vec()),
            _ => None,
        };
        let mut to = to.clone();
        if let Some(name) = named {
            to = file.get(self.0.names.get_or_init(|| destinations(file)).get(&name)?);
        }
        if let Some(dict) = to.dict() {
            to = file.entry(dict, "D");
        }
        let list = to.list()?;
        let page = match list.first()? {
            Object::Ref((number, _)) => *self.0.numbers.get(number)?,
            other => usize::try_from(other.int()?).ok()?,
        };
        let own = self.0.pages.get(page)?;
        let number = |n: usize| list.get(n).map(|v| file.get(v)).and_then(|v| v.number());
        let place = match list.get(1).and_then(Object::name) {
            Some("XYZ") => number(3).map(|y| (number(2).unwrap_or(own.frame[0]), y)),
            Some("FitH" | "FitBH") => number(2).map(|y| (own.frame[0], y)),
            Some("FitR") => number(5).map(|y| (number(2).unwrap_or(0.), y)),
            _ => None,
        };
        let top = place.map(|(x, y)| own.map(1., 0).apply(x, y).1.clamp(0., own.size()[1]) as f32);
        Some(PdfTarget::Page { page, top })
    }
}

fn page(file: &File, dict: Arc<Dict>, given: &Given) -> Page {
    let media = frame(file, &given.media).unwrap_or([0., 0., 612., 792.]);
    let shown = frame(file, &given.crop).map(|c| {
        [
            c[0].max(media[0]),
            c[1].max(media[1]),
            c[2].min(media[2]),
            c[3].min(media[3]),
        ]
    });
    let shown = shown.filter(|c| c[2] - c[0] > 0.01 && c[3] - c[1] > 0.01);
    let turns = file.get(&given.rotate).number().unwrap_or(0.);
    let unit = file.entry(&dict, "UserUnit").number();
    Page {
        resources: dict_of(file, &given.resources).unwrap_or_default(),
        dict,
        frame: shown.unwrap_or(media),
        turns: (turns / 90.).rem_euclid(4.) as u8,
        unit: unit.filter(|u| *u > 0. && *u < 1000.).unwrap_or(1.),
    }
}

/// The groups of content that are off when the document opens.
fn hidden(file: &File, root: &Dict) -> HashSet<u32> {
    let own = file.entry(root, "OCProperties");
    let Some(own) = own.dict() else {
        return HashSet::new();
    };
    let start = file.entry(own, "D");
    let start = start.dict().cloned().unwrap_or_default();
    let list = |dict: &Dict, key: &str| -> HashSet<u32> {
        let list = file.entry(dict, key);
        let list = list.list().unwrap_or_default().iter();
        list.filter_map(|o| match o {
            Object::Ref((number, _)) => Some(*number),
            _ => None,
        })
        .collect()
    };
    let mut out = HashSet::new();
    if file.entry(&start, "BaseState").name() == Some("OFF") {
        let on = list(&start, "ON");
        out = list(own, "OCGs");
        out.retain(|n| !on.contains(n));
    }
    out.extend(list(&start, "OFF"));
    out
}

/// All places the document has a name for.
fn destinations(file: &File) -> HashMap<Vec<u8>, Object> {
    let mut out = HashMap::new();
    let root = file.get(file.trailer().raw("Root"));
    let Some(root) = root.dict() else { return out };
    if let Some(old) = file.entry(root, "Dests").dict() {
        for (name, to) in &old.0 {
            out.insert(name.chars().map(|c| c as u8).collect(), to.clone());
        }
    }
    let names = file.entry(root, "Names");
    let mut open: Vec<Object> = names
        .dict()
        .map(|n| n.raw("Dests").clone())
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    while let Some(object) = open.pop() {
        if let Object::Ref((number, _)) = object {
            if !seen.insert(number) {
                continue;
            }
        }
        let Some(node) = dict_of(file, &object) else {
            continue;
        };
        if open.len() + out.len() > MAX_LIST {
            break;
        }
        let list = file.entry(&node, "Names");
        for pair in list.list().unwrap_or_default().chunks_exact(2) {
            if let Some(name) = file.get(&pair[0]).text() {
                out.insert(name.to_vec(), pair[1].clone());
            }
        }
        // Only references, so that every branch is seen once.
        let kids = file.entry(&node, "Kids");
        let kids = kids.list().unwrap_or_default().iter();
        open.extend(kids.filter(|k| matches!(k, Object::Ref(_))).cloned());
    }
    out
}

/// Paints what lies on a page: notes, stamps, filled forms.
fn annotation(file: &File, job: &mut Job, page: &Page, mark: &Dict) -> Option<()> {
    const HIDDEN: i64 = 2;
    const NO_VIEW: i64 = 32;
    let flags = file.entry(mark, "F").int().unwrap_or(0);
    let kind = file.entry(mark, "Subtype");
    let kind = kind.name()?;
    if flags & (HIDDEN | NO_VIEW) != 0 || kind == "Popup" {
        return None;
    }
    let looks = file.entry(mark, "AP");
    let mut look = looks.dict().map(|d| file.entry(d, "N")).unwrap_or_default();
    if let (Object::Dict(states), Some(state)) = (&look, file.entry(mark, "AS").name()) {
        look = file.entry(states, state);
    }
    let place = frame(file, mark.raw("Rect"));
    if let Some(form) = look.stream() {
        let [x0, y0, x1, y1] = place?;
        let own = Matrix::of(&numbers(file, &form.dict, "Matrix"));
        let size: [f64; 4] = numbers(file, &form.dict, "BBox").try_into().ok()?;
        let [fx0, fy0, fx1, fy1] = own.bounds(size);
        let (sx, sy) = ((x1 - x0) / (fx1 - fx0), (y1 - y0) / (fy1 - fy0));
        if !(sx.is_finite() && sy.is_finite()) {
            return None;
        }
        let fit = Matrix([sx, 0., 0., sy, x0 - fx0 * sx, y0 - fy0 * sy]);
        job.over(form, fit, &page.resources);
        return Some(());
    }
    // Those without a look of their own.
    let color = numbers(file, mark, "C");
    let paint = |fill: bool| match (color.as_slice(), fill) {
        ([g], true) => format!("{g} g "),
        ([g], false) => format!("{g} G "),
        ([r, g, b], true) => format!("{r} {g} {b} rg "),
        ([r, g, b], false) => format!("{r} {g} {b} RG "),
        _ => String::new(),
    };
    let mut text = String::new();
    match kind {
        "Link" => {
            let style = file.entry(mark, "BS");
            let border = numbers(file, mark, "Border");
            let width = match style.dict() {
                Some(style) => file.entry(style, "W").number().unwrap_or(1.),
                None => *border.get(2)?,
            };
            if width <= 0. {
                return None;
            }
            let [x0, y0, x1, y1] = place?;
            text = paint(false);
            text += &format!("{width} w {x0} {y0} {} {} re S", x1 - x0, y1 - y0);
        }
        "Highlight" | "Underline" | "StrikeOut" => {
            let points = numbers(file, mark, "QuadPoints");
            // Two corners above, two below.
            for q in points.chunks_exact(8).take(10_000) {
                let high = (q[1] - q[5]).hypot(q[0] - q[4]);
                if kind == "Highlight" {
                    text += "/M gs ";
                    text += &paint(true);
                    let [a, b, c, d, e, f, g, h] = [q[0], q[1], q[2], q[3], q[4], q[5], q[6], q[7]];
                    text += &format!("{a} {b} m {c} {d} l {g} {h} l {e} {f} l f ");
                } else {
                    let up = if kind == "Underline" { 0.08 } else { 0.45 };
                    let at = |a: f64, b: f64| b + (a - b) * up;
                    text += &paint(false);
                    text += &format!("{} w ", (high * 0.06).max(0.5));
                    let (ax, ay) = (at(q[0], q[4]), at(q[1], q[5]));
                    let (bx, by) = (at(q[2], q[6]), at(q[3], q[7]));
                    text += &format!("{ax} {ay} m {bx} {by} l S ");
                }
            }
        }
        _ => return None,
    }
    let resources = own_dict("<</ExtGState<</M<</BM/Multiply>>>>>>");
    job.push(text.into_bytes().into(), resources);
    Some(())
}

/// A page in the middle of being drawn or read.
pub(crate) struct PageWork {
    left: f64,
    document: PdfDocument,
    page: usize,
    job: Job,
    /// What lies on the page and comes after it, the first one last.
    marks: Vec<Object>,
}
impl PageWork {
    /// Does so many operators more. `false` when nothing is left.
    pub fn go_on(&mut self, operators: usize) -> bool {
        let _scope = self
            .document
            .0
            .shared
            .file
            .budget
            .scope(Some(self.page), &mut self.left);
        for _ in 0..operators {
            if self.document.0.shared.file.budget.exhausted() {
                return false;
            }
            if self.job.step() {
                continue;
            }
            let Some(mark) = self.marks.pop() else {
                return false;
            };
            let inner = &self.document.0;
            let file = &inner.shared.file;
            if let Some(mark) = dict_of(file, &mark) {
                // One that lacks something is left out.
                let _ = annotation(file, &mut self.job, &inner.pages[self.page], &mark);
            }
        }
        true
    }
    pub fn picture(self) -> Option<ImageData> {
        if self.document.0.shared.file.budget.exhausted() {
            return None;
        }
        let mut layer = self.job.finish().0?;
        for pixel in &mut layer.data {
            // The colors are multiplied with how much they cover already.
            let paper = 255 - pixel[3];
            *pixel = pixel.map(|v| v.saturating_add(paper));
        }
        let (w, h) = (layer.area.width() as u32, layer.area.height() as u32);
        ImageData::new(w, h, layer.data.into_flattened())
    }
    pub fn text(self) -> PdfText {
        PdfText::from_page(&self.job.finish().1)
    }
}
