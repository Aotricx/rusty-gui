//! Shows the pages of a PDF. See [`PdfView`].
use super::{
    ActivityState, Button, ButtonVariant, SecureInput, TextBox,
    agent::common::{
        Chrome, Doc, Field, Model, Shell, Stop, metrics, model_action, model_caret, model_event,
        model_layout, model_measure, model_paint, para_height, text_width,
    },
    agent::kit::Copier,
    code_surface::ScrollPane,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, IconName, Insets, Key, LayoutNode, Modifiers, MouseButton, OverlapPolicy, Point,
    Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    clipboard::Clipboard,
    files::PickedFile,
    image::ImageData,
    input::{CursorIcon, StillPress},
    layout_engine::ScrollAxes,
    pdf::{
        PdfAsk, PdfHeading, PdfLink, PdfNews, PdfPart, PdfReader, PdfSource, PdfSummary, PdfTarget,
        PdfText,
    },
    untrusted::{display_text, is_safe_link},
};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    ops::Range,
    sync::Arc,
};

mod marks;
mod page_issues;
mod search_session;
pub use marks::PdfMark;
pub use search_session::{PdfSearchHit, PdfSearchProgress, PdfSearchSession, PdfVisibleHit};

const PAGES: u64 = 1;
const BACK: u64 = 2;
const ON: u64 = 3;
const NUMBER: u64 = 4;
const SMALLER: u64 = 5;
const PERCENT: u64 = 6;
const LARGER: u64 = 7;
const FIT: u64 = 8;
const TURN: u64 = 9;
const FIND: u64 = 10;
const QUERY: u64 = 11;
const HIT_BACK: u64 = 12;
const HIT_ON: u64 = 13;
const FOUND: u64 = 14;
const FIND_CLOSE: u64 = 15;
const NOTE: u64 = 16;

/// Logical pixels for each point at 100 %.
const FULL: f32 = 96. / 72.;
/// The steps of the buttons, in parts of 100 %.
const STEPS: [f32; 17] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 3., 4., 6., 8.,
];
/// A page with more pixels than this is drawn small as a whole, and sharp where it is seen.
const MOST_PIXELS: f32 = if cfg!(target_arch = "wasm32") {
    6_000_000.
} else {
    14_000_000.
};
/// Parts of a page begin and end on a grid, so that a small step does not need a new one.
const GRID: f32 = 256.;
/// The size has to stand still this long before it is drawn sharp.
const SETTLE_MS: f32 = 90.;
/// A short wait is not worth a word.
const PATIENCE_MS: f32 = 300.;
/// Pages above and below what is seen whose pictures are kept.
const KEPT_PAGES: usize = 3;
/// Pages whose letters are kept.
const KEPT_TEXTS: usize = 64;
/// Letters of a page that are read aloud.
const SPOKEN: usize = 6000;

/// How large the pages of a [`PdfView`] are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PdfZoom {
    /// As wide as the view.
    Width,
    /// A whole page fits into the view.
    Page,
    /// This many times their size on paper, from 0.1 to 8.
    Scale(f32),
}

/// What the owner of a [`PdfView`] may want to know.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfViewEvent {
    /// The document is open, and [`PdfView::headings`] and the others have something to say.
    Opened,
    /// A person pressed a link that leaves the document. It is a web or mail address; whether it is
    /// opened is for the owner to decide.
    Address(String),
    /// Another page is read now, counted from 0.
    Page(usize),
    /// The document cannot be shown, for this reason. The view shows it as well.
    Failed(String),
}

enum Stage {
    Opening,
    Locked(Box<Lock>),
    Open,
    Failed(String),
}

/// The question for the password.
struct Lock {
    input: SecureInput,
    button: Button,
    /// Whether the button has the focus and not the field.
    on_button: bool,
    wrong: bool,
    /// Whether an answer is on its way.
    trying: bool,
    card: Rect,
    hint: Rect,
}

/// The selected portion of one loaded page, in document coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfSelection {
    /// Page number starting at zero.
    pub page: usize,
    /// UTF-8 byte offsets in the page text.
    pub range: Range<usize>,
    /// Line rectangles in points before the view's rotation.
    pub lines: Vec<Rect>,
}

/// A place in the text of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    page: usize,
    at: usize,
}
struct Hit {
    page: usize,
    lines: Vec<Rect>,
}
#[derive(Clone)]
struct Read {
    text: Arc<PdfText>,
    links: Vec<PdfLink>,
}
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Letter,
    Word,
    Line,
}

/// Shows the pages of a PDF below each other, with search, selection, links, zoom and turning.
///
/// The pages come from a [`PdfSource`], usually a [`PdfReader`], which reads and draws them without
/// any other program. They are pictures in the scene like everything else, also in a browser.
///
/// With the pages in focus the arrows, Space, Page Up, Page Down, Home and End move, `+` and `-`
/// change the size, `0` fits the width, `9` fits a page, `R` turns and Tab goes from link to link.
/// The shortcut key with F searches, with C copies and with A selects everything.
///
/// ```no_run
/// use rusty_gui::{files::PickedFile, widgets::PdfView};
///
/// let file = PickedFile::from_path("report.pdf")?;
/// let view = PdfView::open(&file);
/// # Ok::<(), rusty_gui::files::FileError>(())
/// ```
pub struct PdfView {
    shell: Shell,
    issues: page_issues::Issues,
    marks: marks::Marks,
    session: PdfSearchSession,
    source: Box<dyn PdfSource>,
    stage: Stage,
    summary: PdfSummary,
    /// The height in points of all pages before each one, and of all together at the end.
    tops: Vec<f64>,
    widest: f32,
    tools: bool,
    zoom: PdfZoom,
    turns: u8,
    /// Logical pixels for each point, of the widest page when `even` is set.
    k: f32,
    /// Whether every page is as wide as the widest one.
    even: bool,
    device: f32,
    pad: f32,
    gap: f32,
    pane: ScrollPane,
    fields: Vec<Field>,
    pictures: HashMap<usize, Vec<(PdfPart, Arc<ImageData>)>>,
    asked: Vec<PdfPart>,
    texts: HashMap<usize, Read>,
    reading: BTreeSet<usize>,
    /// How long the size has not changed.
    settled: f32,
    waited: f32,
    finding: bool,
    query: String,
    hits: Vec<Hit>,
    hit: Option<usize>,
    searched: bool,
    select: Option<(Spot, Spot)>,
    unit: Unit,
    dragging: Option<Point>,
    still: StillPress,
    /// A copy that waits for the letters of some pages.
    copying: bool,
    copier: Copier,
    pressed_link: Option<(usize, usize)>,
    link: Option<(usize, usize)>,
    page: usize,
    events: VecDeque<PdfViewEvent>,
}
impl std::fmt::Debug for PdfView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfView")
            .field("pages", &self.page_count())
            .field("page", &self.page)
            .field("zoom", &self.zoom)
            .finish_non_exhaustive()
    }
}

/// Where a rectangle of a page of `size` is after `turns` quarters clockwise.
fn turned(r: Rect, size: Size, turns: u8) -> Rect {
    match turns % 4 {
        1 => Rect::new(size.height - r.bottom(), r.x, r.height, r.width),
        2 => Rect::new(
            size.width - r.right(),
            size.height - r.bottom(),
            r.width,
            r.height,
        ),
        3 => Rect::new(r.y, size.width - r.right(), r.height, r.width),
        _ => r,
    }
}
fn swapped(size: Size, turns: u8) -> Size {
    if turns % 2 == 1 {
        Size::new(size.height, size.width)
    } else {
        size
    }
}

impl PdfView {
    /// Shows what `source` gives.
    #[must_use]
    pub fn new(source: impl PdfSource + 'static) -> Self {
        let field = |key, input| Field { key, input };
        let mut shell = Shell::new();
        shell.nav.focus_on(PAGES);
        Self {
            shell,
            issues: page_issues::Issues::default(),
            marks: marks::Marks::default(),
            session: PdfSearchSession::default(),
            source: Box::new(source),
            stage: Stage::Opening,
            summary: PdfSummary::default(),
            tops: vec![0.],
            widest: 0.,
            tools: true,
            zoom: PdfZoom::Width,
            turns: 0,
            k: FULL,
            even: true,
            device: 1.,
            pad: 0.,
            gap: 0.,
            pane: ScrollPane::new(),
            fields: vec![
                field(
                    NUMBER,
                    TextBox::new()
                        .with_label("Page number")
                        .with_kind(crate::TextKind::Number)
                        .with_value("1"),
                ),
                field(
                    QUERY,
                    TextBox::new()
                        .with_label("Search in the document")
                        .with_placeholder("Search"),
                ),
            ],
            pictures: HashMap::new(),
            asked: Vec::new(),
            texts: HashMap::new(),
            reading: BTreeSet::new(),
            settled: f32::MAX,
            waited: 0.,
            finding: false,
            query: String::new(),
            hits: Vec::new(),
            hit: None,
            searched: true,
            select: None,
            unit: Unit::Letter,
            dragging: None,
            still: StillPress::default(),
            copying: false,
            copier: Copier::new(),
            pressed_link: None,
            link: None,
            page: 0,
            events: VecDeque::new(),
        }
    }
    /// Shows a file a person chose or dropped.
    #[must_use]
    pub fn open(file: &PickedFile) -> Self {
        Self::new(PdfReader::open(file))
    }
    /// Leaves out the row of buttons, for an owner that has its own.
    #[must_use]
    pub fn without_tools(mut self) -> Self {
        self.tools = false;
        self
    }
    /// Copies to another clipboard than that of the system.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.copier.set(clipboard);
        self
    }
    /// How large the pages are at first.
    #[must_use]
    pub fn with_zoom(mut self, zoom: PdfZoom) -> Self {
        self.zoom = zoom;
        self
    }
    /// The next thing that happened.
    pub fn take_event(&mut self) -> Option<PdfViewEvent> {
        self.events.pop_front()
    }
    /// How many pages the document has. 0 until it is open.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.summary.sizes.len()
    }
    /// The page that is read now, counted from 0.
    #[must_use]
    pub fn page(&self) -> usize {
        self.page
    }
    /// What the document calls itself.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.summary.title.as_deref()
    }
    /// The table of contents, for a list beside the pages. [`Self::go_to`] shows the target.
    #[must_use]
    pub fn headings(&self) -> &[PdfHeading] {
        &self.summary.headings
    }
    /// How large the pages are.
    #[must_use]
    pub fn zoom(&self) -> PdfZoom {
        self.zoom
    }
    /// Changes how large the pages are. The place that is read stays where it is.
    pub fn set_zoom(&mut self, zoom: PdfZoom) {
        let zoom = match zoom {
            PdfZoom::Scale(s) if s.is_finite() => PdfZoom::Scale(s.clamp(STEPS[0], STEPS[16])),
            PdfZoom::Scale(_) => return,
            other => other,
        };
        self.resize(zoom, None);
    }
    /// Shows a page, counted from 0. `top` is a place on it in points from its top.
    pub fn go_to(&mut self, page: usize, top: Option<f32>) {
        let Some(size) = self.summary.sizes.get(page) else {
            return;
        };
        let y = match top.filter(|t| t.is_finite()) {
            // Turned pages have the place at a side, so their beginning has to do.
            Some(top) if self.turns == 0 => top.clamp(0., size.height) * self.k(page) - self.pad,
            _ => -self.pad.min(self.gap),
        };
        let x = self.pane.offset().x;
        self.pane.set_offset(x, self.top(page) + y);
        self.moved();
    }
    /// Turns all pages by a quarter, clockwise.
    pub fn turn(&mut self) {
        let page = self.page;
        self.turns = (self.turns + 1) % 4;
        self.pictures.clear();
        self.measure_pages();
        self.k = self.fitting();
        self.settled = f32::MAX;
        self.configure();
        self.go_to(page, None);
    }
    /// Looks for a text, as a person does with the search field. Empty ends the search.
    pub fn find(&mut self, what: &str) {
        self.finding = !what.trim().is_empty();
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == QUERY) {
            f.input.set_value(what);
        }
        self.search(what);
    }
    /// Shows the search field with the keyboard in it, for a search command of your own.
    pub fn open_search(&mut self) {
        if matches!(self.stage, Stage::Open) {
            self.open_find();
        }
    }
    /// What is selected, as far as the letters of its pages are here.
    #[must_use]
    pub fn selected_text(&self) -> String {
        let Some((from, to)) = self.range() else {
            return String::new();
        };
        let mut out = String::new();
        for page in from.page..=to.page {
            if let (Some(read), Some(range)) = (self.texts.get(&page), self.chosen(page)) {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(read.text.slice(range));
            }
        }
        out
    }

    /// Selected text ranges and lines in reading order. Unloaded pages are omitted.
    #[must_use]
    pub fn selection_ranges(&self) -> Vec<PdfSelection> {
        let mut ranges: Vec<_> = self
            .texts
            .iter()
            .filter_map(|(&page, read)| {
                let range = self.chosen(page).filter(|r| !r.is_empty())?;
                let lines = read.text.rects(range.clone());
                Some(PdfSelection { page, range, lines })
            })
            .collect();
        ranges.sort_unstable_by_key(|s| s.page);
        ranges
    }

    /// Whether the pointer is still dragging a text selection.
    #[must_use]
    pub fn is_selecting(&self) -> bool {
        self.dragging.is_some() && self.select.is_some()
    }

    /// The interval of pages in the viewport, empty until laid out and open.
    #[must_use]
    pub fn visible_pages(&self) -> Range<usize> {
        if matches!(self.stage, Stage::Open) {
            self.seen()
        } else {
            0..0
        }
    }

    /// Project a box in original page points into logical window coordinates.
    /// Returns only the intersection with the paper and the viewport.
    #[must_use]
    pub fn page_rect(&self, page: usize, rect: Rect) -> Option<Rect> {
        if !self.visible_pages().contains(&page)
            || rect.is_empty()
            || ![rect.x, rect.y, rect.width, rect.height]
                .iter()
                .all(|v| v.is_finite())
        {
            return None;
        }
        let paper = self.place(page).intersection(&self.pane.viewport)?;
        self.over(page, rect).intersection(&paper)
    }

    /// Page and original point at the center of the reading line, a third down
    /// the viewport. A gap resolves to the nearest edge of the page being read.
    #[must_use]
    pub fn reading_position(&self) -> Option<(usize, Point)> {
        let page = self.page;
        if !self.visible_pages().contains(&page) {
            return None;
        }
        let view = self.pane.viewport;
        let r = self.place(page);
        let k = self.k(page);
        let local = Point::new(
            (view.center().x - r.x).clamp(0., r.width) / k,
            (view.y + view.height / 3. - r.y).clamp(0., r.height) / k,
        );
        Some((page, self.unturned(page, local)))
    }

    /// Effective zoom of the current page in units of [`PdfZoom::Scale`].
    /// Also reports manual zoom. Absent before layout or without an open page.
    #[must_use]
    pub fn fit_scale(&self) -> Option<f32> {
        self.visible_pages()
            .contains(&self.page)
            .then(|| self.percent())
    }

    // Where the pages are.

    fn size(&self, page: usize) -> Size {
        let size = self.summary.sizes.get(page).copied().unwrap_or(Size::ZERO);
        swapped(size, self.turns)
    }
    /// How much larger than the widest page this one is drawn.
    fn part(&self, page: usize) -> f32 {
        if self.even {
            self.widest / self.size(page).width.max(f32::EPSILON)
        } else {
            1.
        }
    }
    /// Logical pixels for each point of a page.
    fn k(&self, page: usize) -> f32 {
        self.k * self.part(page)
    }
    fn measure_pages(&mut self) {
        self.tops.clear();
        self.even = self.zoom == PdfZoom::Width;
        let mut y = 0f64;
        let wide = |s: &Size| swapped(*s, self.turns).width;
        self.widest = self.summary.sizes.iter().map(wide).fold(0., f32::max);
        for page in 0..self.page_count() {
            self.tops.push(y);
            y += f64::from(self.size(page).height * self.part(page));
        }
        self.tops.push(y);
    }
    /// The top of a page in the whole of them, in logical pixels.
    fn top(&self, page: usize) -> f32 {
        let points = self.tops.get(page).copied().unwrap_or(0.);
        self.pad + (points * f64::from(self.k)) as f32 + self.gap * page as f32
    }
    fn whole(&self) -> Size {
        let count = self.page_count();
        let gaps = self.gap * count.saturating_sub(1) as f32;
        let points = self.tops.last().copied().unwrap_or(0.);
        Size::new(
            self.widest * self.k + self.pad * 2.,
            (points * f64::from(self.k)) as f32 + gaps + self.pad * 2.,
        )
    }
    /// Where a page is in the window, on whole pixels of the screen.
    fn place(&self, page: usize) -> Rect {
        let (view, offset) = (self.pane.viewport, self.pane.offset());
        let size = self.size(page);
        let k = self.k(page);
        let (w, h) = (size.width * k, size.height * k);
        let wide = self.pane.state.content_size.width;
        let snap = |v: f32| (v * self.device).round() / self.device;
        Rect::new(
            snap(view.x - offset.x + (wide - w) * 0.5),
            snap(view.y - offset.y + self.top(page)),
            w,
            h,
        )
    }
    /// The page at a height in the whole of them, or the next one below.
    fn page_at(&self, y: f32) -> usize {
        let last = self.page_count().saturating_sub(1);
        let (mut from, mut to) = (0, last);
        while from < to {
            let mid = (from + to) / 2;
            if self.top(mid) + self.size(mid).height * self.k(mid) <= y {
                from = mid + 1;
            } else {
                to = mid;
            }
        }
        from
    }
    /// The pages that are seen.
    fn seen(&self) -> Range<usize> {
        if self.page_count() == 0 || self.pane.viewport.is_empty() {
            return 0..0;
        }
        let y = self.pane.offset().y;
        let last = self.page_at(y + self.pane.viewport.height);
        let last = if self.top(last) < y + self.pane.viewport.height {
            last + 1
        } else {
            last
        };
        let first = self.page_at(y);
        first..last.max(first + 1)
    }
    /// The page under a point of the window or the nearest one, and the place on it in points.
    fn locate(&self, pos: Point) -> (usize, Point) {
        let y = pos.y - self.pane.viewport.y + self.pane.offset().y;
        let page = self.page_at(y);
        let r = self.place(page);
        let k = self.k(page);
        (page, Point::new((pos.x - r.x) / k, (pos.y - r.y) / k))
    }
    /// The same place on the page as the document counts it, before it was turned.
    fn unturned(&self, page: usize, p: Point) -> Point {
        let size = self.size(page);
        let r = turned(Rect::new(p.x, p.y, 0., 0.), size, (4 - self.turns) % 4);
        Point::new(r.x, r.y)
    }
    /// A place on a page, as the document counts it, in the window.
    fn over(&self, page: usize, r: Rect) -> Rect {
        let size = self.summary.sizes.get(page).copied().unwrap_or(Size::ZERO);
        let (r, p, k) = (turned(r, size, self.turns), self.place(page), self.k(page));
        Rect::new(p.x + r.x * k, p.y + r.y * k, r.width * k, r.height * k)
    }

    // Size and movement.

    /// What the wanted size is in logical pixels for each point.
    fn fitting(&self) -> f32 {
        let view = self.pane.viewport;
        let room = Size::new(
            (view.width - self.pad * 2.).max(1.),
            (view.height - self.gap * 2.).max(1.),
        );
        let widest = self.widest.max(1.);
        let k = match self.zoom {
            PdfZoom::Scale(s) => s * FULL,
            PdfZoom::Width => room.width / widest,
            PdfZoom::Page => {
                let size = self.size(self.page);
                (room.width / size.width.max(1.)).min(room.height / size.height.max(1.))
            }
        };
        k.clamp(FULL * 0.02, FULL * STEPS[16])
    }
    fn percent(&self) -> f32 {
        self.k(self.page) / FULL
    }
    fn configure(&mut self) {
        let whole = self.whole();
        self.pane.reshape(whole);
    }
    /// Another size. What is at `at`, or in the middle at the top, stays there.
    fn resize(&mut self, zoom: PdfZoom, at: Option<Point>) {
        let view = self.pane.viewport;
        let at = at.unwrap_or(Point::new(view.center().x, view.y + self.gap));
        let (page, held) = self.locate(at);
        self.zoom = zoom;
        let k = self.fitting();
        let even = zoom == PdfZoom::Width;
        if (k - self.k).abs() < 1e-4 && even == self.even {
            return;
        }
        self.k = k;
        if even != self.even {
            self.measure_pages();
        }
        let k = self.k(page);
        self.settled = 0.;
        self.configure();
        let now = self.place(page);
        let offset = self.pane.offset();
        self.pane.set_offset(
            offset.x + now.x + held.x * k - at.x,
            offset.y + now.y + held.y * k - at.y,
        );
        self.moved();
    }
    fn step_zoom(&mut self, up: bool, at: Option<Point>) -> EventResponse {
        let now = self.percent();
        let next = if up {
            STEPS.iter().find(|s| **s > now * 1.01)
        } else {
            STEPS.iter().rev().find(|s| **s < now * 0.99)
        };
        if let Some(next) = next {
            self.resize(PdfZoom::Scale(*next), at);
        }
        waiting()
    }
    fn scroll(&mut self, by: f32) -> EventResponse {
        let o = self.pane.offset();
        if self.pane.set_offset(o.x, o.y + by) {
            self.moved();
        }
        waiting()
    }
    /// Brings a place of a page into view, a third from the top when it was not there.
    fn reveal(&mut self, page: usize, r: Rect) {
        let r = self.over(page, r);
        let view = self.pane.viewport;
        let inside = r.y >= view.y && r.bottom() <= view.bottom();
        let across = r.x >= view.x && r.right() <= view.right();
        let o = self.pane.offset();
        let y = if inside {
            o.y
        } else {
            o.y + r.y - view.y - view.height / 3.
        };
        let x = if across {
            o.x
        } else {
            o.x + r.center().x - view.center().x
        };
        self.pane.set_offset(x, y);
        self.moved();
    }
    /// After the pages moved.
    fn moved(&mut self) {
        if self.page_count() == 0 {
            return;
        }
        let view = self.pane.viewport;
        // The page that has the line a third from the top is the one that is read.
        let mut page = self.page_at(self.pane.offset().y + view.height / 3.);
        if self.pane.offset().y >= self.pane.state.max_offset_y() && view.height > 0. {
            page = self.seen().end.saturating_sub(1).max(page);
        }
        if page != self.page {
            self.page = page;
            self.events.push_back(PdfViewEvent::Page(page));
            self.show_number();
        }
    }
    fn show_number(&mut self) {
        let text = (self.page + 1).to_string();
        let typing = self.shell.nav.focus == Some(NUMBER);
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == NUMBER) {
            if !typing && f.input.value() != text {
                f.input.set_value(text);
            }
        }
    }

    // What the source is asked, and what it says.

    /// The parts that are needed, the most important first.
    fn wanted(&self) -> Vec<PdfPart> {
        let seen = self.seen();
        if seen.is_empty() {
            return Vec::new();
        }
        let view = self.pane.viewport;
        let mut whole = Vec::new();
        let mut sharp = Vec::new();
        let near = [seen.end, seen.start.wrapping_sub(1)];
        let near = near.into_iter().filter(|p| *p < self.page_count());
        for page in seen.clone().chain(near) {
            let size = self.size(page);
            let scale = self.k(page) * self.device;
            let (w, h) = (size.width * scale, size.height * scale);
            let turns = self.turns;
            let all = |scale: f32| PdfPart {
                turns,
                ..PdfPart::whole(page, size, scale)
            };
            if w * h <= MOST_PIXELS {
                whole.push(all(scale));
                continue;
            }
            whole.push(all(scale * (MOST_PIXELS / 8. / (w * h)).sqrt()));
            let r = self.place(page);
            let Some(shown) = r.intersection(&view).filter(|_| seen.contains(&page)) else {
                continue;
            };
            let low = |v: f32| ((v * self.device / GRID).floor() - 1.).max(0.) * GRID;
            let high = |v: f32, most: f32| {
                (((v * self.device / GRID).ceil() + 1.) * GRID).min(most.round().max(1.))
            };
            let (x, y) = (low(shown.x - r.x), low(shown.y - r.y));
            sharp.push(PdfPart {
                page,
                scale,
                x: x as u32,
                y: y as u32,
                width: (high(shown.right() - r.x, w) - x).max(1.) as u32,
                height: (high(shown.bottom() - r.y, h) - y).max(1.) as u32,
                turns,
            });
        }
        // Something of each page first, then the sharp parts.
        whole.extend(sharp);
        whole.retain(|p| {
            let have = self.pictures.get(&p.page);
            !have.is_some_and(|all| all.iter().any(|(have, _)| have == p))
        });
        whole
    }
    fn is_whole(&self, part: &PdfPart) -> bool {
        let size = self.size(part.page);
        (part.x, part.y) == (0, 0)
            && part.width as f32 + 1. >= size.width * part.scale
            && part.height as f32 + 1. >= size.height * part.scale
    }
    fn is_waiting(&self) -> bool {
        match &self.stage {
            Stage::Opening => true,
            Stage::Locked(lock) => lock.trying,
            Stage::Failed(_) => false,
            Stage::Open => {
                !self.asked.is_empty()
                    || !self.reading.is_empty()
                    || !self.searched
                    || self.settled < SETTLE_MS
            }
        }
    }
    /// Asks for what is missing.
    fn need(&mut self) {
        if !matches!(self.stage, Stage::Open) {
            return;
        }
        if self.settled >= SETTLE_MS {
            let mut wanted = self.wanted();
            self.issues.filter_parts(&mut wanted);
            if wanted != self.asked {
                self.source.ask(PdfAsk::Draw(wanted.clone()));
                self.asked = wanted;
            }
        }
        let seen = self.seen();
        let kept = seen.start.saturating_sub(KEPT_PAGES)..seen.end + KEPT_PAGES;
        self.pictures.retain(|page, _| kept.contains(page));
        let chosen = self.range().map(|(a, b)| a.page..=b.page);
        let copied = chosen.filter(|_| self.copying);
        if self.texts.len() > KEPT_TEXTS && copied.is_none() {
            self.texts.retain(|page, _| kept.contains(page));
        }
        for page in seen.chain(copied.into_iter().flatten()) {
            if !self.texts.contains_key(&page)
                && !self.issues.blocks_text(page)
                && self.reading.insert(page)
            {
                self.source.ask(PdfAsk::Read(page));
            }
        }
    }
    /// Takes what is ready. Whether anything a person sees has changed.
    fn hear(&mut self) -> bool {
        let mut changed = false;
        while let Some(news) = self.source.news() {
            changed = true;
            if matches!(
                news,
                PdfNews::Opened(_) | PdfNews::Failed(_) | PdfNews::Locked { .. }
            ) {
                self.issues.reset();
                self.asked.clear();
                self.reading.clear();
                self.pictures.clear();
                self.texts.clear();
                self.select = None;
                self.copying = false;
                if matches!(self.stage, Stage::Open) {
                    self.session.cancel();
                    self.set_marks(Vec::new());
                    self.query.clear();
                    self.hits.clear();
                    self.hit = None;
                    self.searched = true;
                }
            }
            match news {
                PdfNews::Opened(summary) => {
                    self.summary = summary;
                    self.summary.sizes.retain(|s| s.width > 0. && s.height > 0.);
                    self.stage = Stage::Open;
                    self.waited = 0.;
                    self.shell.nav.focus_on(PAGES);
                    self.measure_pages();
                    self.k = self.fitting();
                    self.configure();
                    self.pane.set_offset(0., 0.);
                    self.moved();
                    self.events.push_back(PdfViewEvent::Opened);
                }
                PdfNews::Locked { wrong } => match &mut self.stage {
                    Stage::Locked(lock) => {
                        lock.trying = false;
                        lock.wrong = wrong;
                        lock.on_button = false;
                        if wrong {
                            lock.input.clear();
                        }
                    }
                    stage => {
                        *stage = Stage::Locked(Box::new(Lock {
                            input: SecureInput::new("Password of the document")
                                .with_placeholder("Password"),
                            button: Button::new("Open").with_variant(ButtonVariant::Primary),
                            on_button: false,
                            wrong,
                            trying: false,
                            card: Rect::ZERO,
                            hint: Rect::ZERO,
                        }));
                    }
                },
                PdfNews::Failed(why) => {
                    self.events.push_back(PdfViewEvent::Failed(why.clone()));
                    self.stage = Stage::Failed(why);
                }
                PdfNews::Drawn(part, picture) => {
                    self.issues.drawn(part);
                    self.asked.retain(|p| *p != part);
                    if part.turns % 4 != self.turns || part.page >= self.page_count() {
                        continue;
                    }
                    let whole = self.is_whole(&part);
                    let wholes: Vec<bool> = self
                        .pictures
                        .get(&part.page)
                        .map(|all| all.iter().map(|(p, _)| self.is_whole(p)).collect())
                        .unwrap_or_default();
                    let all = self.pictures.entry(part.page).or_default();
                    let mut old = wholes.iter();
                    // One of the whole page, and one that is sharp where it is seen.
                    all.retain(|_| old.next() != Some(&whole));
                    if whole {
                        all.insert(0, (part, picture));
                    } else {
                        all.push((part, picture));
                    }
                }
                PdfNews::Read(page, text, mut links) => {
                    links.retain(|l| match &l.target {
                        PdfTarget::Address(to) => is_safe_link(to),
                        PdfTarget::Page { page, .. } => *page < self.summary.sizes.len(),
                    });
                    self.reading.remove(&page);
                    self.finish_read(page, &text);
                    self.texts.insert(page, Read { text, links });
                    if self.copying {
                        self.copy();
                    }
                }
                PdfNews::Found { what, page, places } if what == self.query => {
                    self.accept_hits(page, places);
                }
                PdfNews::Searched(what) if what == self.query => {
                    self.searched = true;
                    if self.hit.is_none() && !self.hits.is_empty() {
                        self.show_hit(0);
                    }
                }
                PdfNews::Found { .. } | PdfNews::Searched(_) => {}
            }
        }
        self.receive_issues() || changed
    }
    fn unlock(&mut self) -> EventResponse {
        if let Stage::Locked(lock) = &mut self.stage {
            if !lock.trying && !lock.input.is_empty() {
                lock.trying = true;
                let password = lock.input.value().to_owned();
                self.source.ask(PdfAsk::Unlock(password));
            }
        }
        waiting()
    }

    // Search.

    fn search(&mut self, what: &str) {
        let what = what.trim();
        if what == self.query {
            return;
        }
        self.issues.clear_search();
        what.clone_into(&mut self.query);
        self.hits.clear();
        self.hit = None;
        self.searched = what.is_empty();
        self.source.ask(PdfAsk::Find(what.to_owned()));
    }
    fn show_hit(&mut self, n: usize) {
        let Some(hit) = self.hits.get(n) else { return };
        self.hit = Some(n);
        if let Some(line) = hit.lines.first().copied() {
            self.reveal(hit.page, line);
        }
    }
    fn next_hit(&mut self, back: bool) -> EventResponse {
        let count = self.hits.len();
        if count > 0 {
            let now = self.hit.unwrap_or(0);
            let next = if back { now + count - 1 } else { now + 1 };
            self.show_hit(next % count);
        }
        waiting()
    }
    fn open_find(&mut self) -> EventResponse {
        self.finding = true;
        self.shell.nav.focus_on(QUERY);
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == QUERY) {
            f.input.select_all();
        }
        EventResponse {
            request_focus: true,
            ..waiting()
        }
    }
    fn close_find(&mut self) -> EventResponse {
        self.finding = false;
        self.search("");
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == QUERY) {
            f.input.set_value("");
        }
        self.shell.nav.focus_on(PAGES);
        EventResponse::HANDLED_REPAINT
    }
    /// How many places were found, in words.
    fn tally(&self) -> String {
        let more = if self.searched { "" } else { "…" };
        match (self.hit, self.hits.len()) {
            _ if self.query.is_empty() => String::new(),
            (_, 0) if self.searched => "Nothing found".into(),
            (_, 0) => "Searching…".into(),
            (at, count) => format!("{} of {count}{more}", at.map_or(1, |n| n + 1)),
        }
    }

    // Letters and links.

    fn spot(&self, pos: Point) -> Option<Spot> {
        let (page, p) = self.locate(pos);
        let at = self
            .texts
            .get(&page)?
            .text
            .nearest(self.unturned(page, p))?;
        Some(Spot { page, at })
    }
    fn range(&self) -> Option<(Spot, Spot)> {
        let (a, b) = self.select?;
        (a != b).then(|| (a.min(b), a.max(b)))
    }
    /// What is selected on a page.
    fn chosen(&self, page: usize) -> Option<Range<usize>> {
        let (from, to) = self.range()?;
        if !(from.page..=to.page).contains(&page) {
            return None;
        }
        let end = self.texts.get(&page)?.text.text().len();
        let from = if page == from.page { from.at } else { 0 };
        let to = if page == to.page { to.at.min(end) } else { end };
        Some(from.min(to)..to)
    }
    /// The word or the line around a place.
    fn around(&self, spot: Spot, unit: Unit) -> (Spot, Spot) {
        let range = match (self.texts.get(&spot.page), unit) {
            (Some(read), Unit::Word) => read.text.word(spot.at),
            (Some(read), Unit::Line) => read.text.line(spot.at),
            _ => spot.at..spot.at,
        };
        let at = |at| Spot { at, ..spot };
        (at(range.start), at(range.end))
    }
    /// Whether there is a letter under a point.
    fn on_text(&self, pos: Point) -> bool {
        let (page, p) = self.locate(pos);
        let read = self.texts.get(&page);
        read.is_some_and(|r| r.text.at(self.unturned(page, p)).is_some())
    }
    /// The link under a point, or the nearest one less than `slop` away.
    fn link_at(&self, pos: Point, slop: f32) -> Option<(usize, usize)> {
        let (page, p) = self.locate(pos);
        let p = self.unturned(page, p);
        let far = |r: Rect| {
            let x = (r.x - p.x).max(p.x - r.right()).max(0.);
            x.hypot((r.y - p.y).max(p.y - r.bottom()).max(0.)) * self.k(page)
        };
        let links = self.texts.get(&page)?.links.iter().enumerate();
        let near = links.map(|(n, l)| (n, far(l.rect)));
        let (n, _) = near
            .filter(|(_, far)| *far <= slop)
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some((page, n))
    }
    fn follow(&mut self, (page, n): (usize, usize)) -> EventResponse {
        let link = self.texts.get(&page).and_then(|r| r.links.get(n));
        match link.map(|l| l.target.clone()) {
            Some(PdfTarget::Address(to)) => self.events.push_back(PdfViewEvent::Address(to)),
            Some(PdfTarget::Page { page, top }) => self.go_to(page, top),
            None => return EventResponse::IGNORED,
        }
        waiting()
    }
    /// The next link among the pages that are seen. `false` when there is none.
    fn step_link(&mut self, back: bool) -> bool {
        let all: Vec<(usize, usize)> = self
            .seen()
            .flat_map(|page| {
                let count = self.texts.get(&page).map_or(0, |r| r.links.len());
                (0..count).map(move |n| (page, n))
            })
            // An edge of the next sheet can be visible without any of its
            // links. Do not scroll past controls on this one to reach them.
            .filter(|&(page, n)| {
                page == self.page
                    || self
                        .texts
                        .get(&page)
                        .and_then(|read| read.links.get(n))
                        .and_then(|link| self.page_rect(page, link.rect))
                        .is_some()
            })
            .collect();
        let now = self.link.and_then(|l| all.iter().position(|x| *x == l));
        let next = match (now, back) {
            (None, false) => Some(0),
            (None, true) => None,
            (Some(n), false) => Some(n + 1),
            (Some(n), true) => n.checked_sub(1),
        };
        self.link = next.and_then(|n| all.get(n)).copied();
        let place = self.link.and_then(|(page, n)| {
            let link = self.texts.get(&page)?.links.get(n)?;
            Some((page, link.rect))
        });
        if let Some((page, rect)) = place {
            self.reveal(page, rect);
        }
        self.link.is_some()
    }
    fn select_all(&mut self) {
        let last = self.page_count().saturating_sub(1);
        let from = Spot { page: 0, at: 0 };
        let to = Spot {
            page: last,
            at: usize::MAX,
        };
        self.select = Some((from, to));
    }
    /// Copies what is selected, as soon as all of its letters are here.
    fn copy(&mut self) {
        let Some((from, to)) = self.range() else {
            self.copying = false;
            return;
        };
        self.copying = (from.page..=to.page).any(|p| !self.texts.contains_key(&p));
        if !self.copying {
            self.copier.copy(&self.selected_text());
        }
    }
}

fn waiting() -> EventResponse {
    EventResponse {
        request_tick: true,
        ..EventResponse::HANDLED_REPAINT
    }
}

/// What fits into the row of buttons, by how much it is missed.
struct Tools {
    hop: bool,
    percent: bool,
    fit: bool,
    turn: bool,
    zoom: bool,
}

impl PdfView {
    fn number_width(&self, ctx: &UiContext<'_>) -> f32 {
        let digits = self.page_count().max(1).to_string().len().max(2);
        let copy = metrics(ctx).copy;
        let s = ctx.theme.spacing;
        (text_width(&"0".repeat(digits), copy) + s.s2 * 2. + s.s1).max(ctx.control_height())
    }
    fn tool_rows(&self, ctx: &UiContext<'_>) -> f32 {
        if !self.tools {
            return 0.;
        }
        let row = ctx.control_height() + ctx.theme.spacing.s1 * 2.;
        if self.finding { row * 2. } else { row }
    }
    fn draw_tools(&self, doc: &mut Doc, bar: Rect, ctx: &UiContext<'_>) {
        let (t, m) = (ctx.theme, metrics(ctx));
        let s = t.spacing;
        doc.rect(bar, 0., Some(t.palette.surface), None);
        let edge = bar.bottom() - t.border_width() * 0.5;
        doc.line(
            Point::new(bar.x, edge),
            Point::new(bar.right(), edge),
            t.palette.border_subtle,
        );
        let h = ctx.control_height();
        let gap = m.gap;
        let inner = bar.inset(Insets::symmetric(s.s2, s.s1));
        let open = matches!(self.stage, Stage::Open);
        let count = self.page_count();
        let of = format!("of {}", count.max(1));
        let of_width = text_width(&of, m.copy) + s.s1;
        let number = self.number_width(ctx);
        let percent = text_width("800%", m.copy) + s.s3 * 2.;
        // What is always there: the page and the search.
        let mut left_over = inner.width - number - gap - of_width - s.s3 - h;
        let mut take = |width: f32| {
            let fits = left_over >= width;
            left_over -= if fits { width } else { 0. };
            fits
        };
        let has = Tools {
            zoom: take((h + gap) * 2.),
            fit: take(h + gap),
            hop: take((h + gap) * 2.),
            percent: take(percent + gap),
            turn: take(h + gap),
        };
        let icon = |x: f32, key, icon, name: &str, shortcut: &str| {
            let stop = Stop::new(key, Rect::new(x, inner.y, h, h), name).chrome(Chrome::Icon(icon));
            if shortcut.is_empty() {
                stop
            } else {
                stop.shortcut(shortcut)
            }
        };
        let mut x = inner.x;
        if has.hop {
            let first = !open || self.page == 0;
            doc.stop(icon(x, BACK, IconName::ChevronUp, "Previous page", "").disabled(first));
            x += h + gap;
            let last = !open || self.page + 1 >= count;
            doc.stop(icon(x, ON, IconName::ChevronDown, "Next page", "").disabled(last));
            x += h + gap;
        }
        if open {
            let field = Rect::new(x, inner.y, number, h);
            doc.stop(
                Stop::new(NUMBER, field, "Page number")
                    .role(AccessRole::TextBox)
                    .field(0.),
            );
            let text = Rect::new(field.right() + gap, inner.y, of_width, h);
            doc.text(text, &of, m.copy, t.palette.muted);
        }

        let mut right = inner.right();
        let mut place = |width: f32| {
            right -= width;
            let x = right;
            right -= gap;
            x
        };
        doc.stop(
            icon(place(h), FIND, IconName::Search, "Search", "Mod+F")
                .expanded(self.finding)
                .disabled(!open),
        );
        if has.turn {
            doc.stop(
                icon(place(h), TURN, IconName::Refresh, "Turn the pages", "R").disabled(!open),
            );
        }
        if has.fit {
            let (sign, name) = match self.zoom {
                PdfZoom::Width => (IconName::Minimize, "Fit the page"),
                _ => (IconName::Maximize, "Fit the width"),
            };
            doc.stop(icon(place(h), FIT, sign, name, "").disabled(!open));
        }
        if has.zoom {
            let (low, high) = (self.percent() <= STEPS[0], self.percent() >= STEPS[16]);
            doc.stop(icon(place(h), LARGER, IconName::Plus, "Larger", "+").disabled(!open || high));
            if has.percent {
                let r = Rect::new(place(percent), inner.y, percent, h);
                let shown = if open { self.percent() } else { 1. };
                let text = format!("{:.0}%", shown * 100.);
                doc.stop(
                    Stop::new(PERCENT, r, "Actual size")
                        .labelled(text.clone())
                        .described(format!("Shown at {text}"))
                        .chrome(Chrome::Button(ButtonVariant::Ghost))
                        .disabled(!open),
                );
            }
            doc.stop(
                icon(place(h), SMALLER, IconName::Minus, "Smaller", "-").disabled(!open || low),
            );
        }
        if self.finding {
            let y = inner.y + h + s.s1 * 2.;
            let none = self.hits.is_empty();
            let mut right = inner.right();
            for (key, sign, name, off) in [
                (FIND_CLOSE, IconName::Close, "Close the search", false),
                (HIT_ON, IconName::ChevronDown, "Next place", none),
                (HIT_BACK, IconName::ChevronUp, "Previous place", none),
            ] {
                right -= h;
                let r = Rect::new(right, y, h, h);
                doc.stop(
                    Stop::new(key, r, name)
                        .chrome(Chrome::Icon(sign))
                        .disabled(off),
                );
                right -= gap;
            }
            let tally = self.tally();
            let width = text_width(&tally, m.label);
            // On a narrow screen the place for typing matters more.
            if !tally.is_empty() && right - inner.x - width > s.s8 * 2. {
                right -= width + s.s1;
                let r = Rect::new(right, y, width + s.s1, h);
                doc.text(r, &tally, m.label, t.palette.muted);
                doc.stop(Stop::new(FOUND, r, tally).passive(AccessRole::Status));
                right -= gap;
            }
            let field = Rect::new(inner.x, y, (right - inner.x).max(0.), h);
            doc.stop(
                Stop::new(QUERY, field, "Search in the document")
                    .role(AccessRole::SearchBox)
                    .field(0.),
            );
        }
    }
    /// The pages with everything that lies on them.
    fn paint_pages(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, view) = (ctx.theme, self.pane.viewport);
        let p = &t.palette;
        c.fill_rect(view, p.surface_sunken);
        c.push_clip(view);
        for page in self.seen() {
            let r = self.place(page);
            // Paper is white in every theme: the document chose its colors for that.
            c.fill_rect(r, Color::WHITE);
            for (part, picture) in self.pictures.get(&page).into_iter().flatten() {
                let k = self.k(page) / part.scale;
                // At the same size a pixel of the picture is one of the screen.
                let same = (part.scale - self.k(page) * self.device).abs() < part.scale * 1e-4;
                let k = if same { 1. / self.device } else { k };
                let at = Rect::new(
                    r.x + part.x as f32 * k,
                    r.y + part.y as f32 * k,
                    part.width as f32 * k,
                    part.height as f32 * k,
                );
                c.draw_shared_image(picture, at, at, CornerRadii::ZERO, 1.);
            }
            for (n, hit) in self.hits.iter().enumerate().filter(|(_, h)| h.page == page) {
                let now = self.hit == Some(n);
                for line in &hit.lines {
                    let r = self.over(page, *line).inflate(t.spacing.s0_5 * 0.5);
                    let fill = p.warning.with_alpha(if now { 0.4 } else { 0.22 });
                    c.fill_rect(r, fill);
                    if now {
                        c.stroke_rounded_rect(r, CornerRadii::ZERO, t.focus_width * 0.5, p.focus);
                    }
                }
            }
            if let (Some(range), Some(read)) = (self.chosen(page), self.texts.get(&page)) {
                for line in read.text.rects(range) {
                    c.fill_rect(self.over(page, line), p.accent.with_alpha(0.3));
                }
            }
            c.stroke_rounded_rect(r, CornerRadii::ZERO, t.border_width(), p.border);
            let focused = self.link.filter(|(on, _)| *on == page);
            let read = self.texts.get(&page);
            if let Some(link) = focused.zip(read).and_then(|((_, n), r)| r.links.get(n)) {
                if ctx.is_focus_visible(self.shell.id) {
                    let r = self.over(page, link.rect);
                    let radii = CornerRadii::all(t.radii.sm);
                    c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
                }
            }
        }
        for hit in self.session.visible_hits(self) {
            for line in hit.lines {
                c.fill_rect(
                    line,
                    p.warning.with_alpha(if hit.active { 0.4 } else { 0.22 }),
                );
                if hit.active {
                    c.stroke_rounded_rect(line, CornerRadii::ZERO, t.border_width(), p.focus);
                }
            }
        }
        self.marks.highlights(c, ctx);
        if ctx.is_focused(self.shell.id) {
            self.mark(c.current_clip());
        }
        self.pane.paint(c, ctx);
        c.pop_clip();
    }
    /// Tells a touch surface where the ends of the selection are.
    fn mark(&self, clip: Rect) {
        use crate::input::marks::{Marks, report};
        let Some((from, to)) = self.select.filter(|(a, b)| a != b) else {
            return;
        };
        let at = |page: usize, last: bool| {
            let rects = self.texts.get(&page)?.text.rects(self.chosen(page)?);
            let line = if last { rects.last() } else { rects.first() }?;
            let r = self.over(page, *line);
            Some(Rect::new(
                if last { r.right() } else { r.x },
                r.y,
                0.,
                r.height,
            ))
        };
        let (low, high) = (from.min(to), from.max(to));
        if let (Some(a), Some(b)) = (at(low.page, false), at(high.page, true)) {
            let (anchor, head) = if from <= to { (a, b) } else { (b, a) };
            report(Marks {
                anchor,
                head,
                clip,
                editable: false,
            });
        }
    }
    /// What is said instead of the pages.
    fn note(&self) -> Option<(&str, Option<&str>)> {
        match &self.stage {
            Stage::Opening if self.waited > PATIENCE_MS => Some(("Opening the document…", None)),
            Stage::Failed(why) => Some(("The document cannot be shown", Some(why))),
            Stage::Open if self.page_count() == 0 => Some(("The document has no pages", None)),
            _ => None,
        }
    }
    fn lay_lock(&mut self, view: Rect, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let focused = ctx.is_focused(self.shell.id);
        let Stage::Locked(lock) = &mut self.stage else {
            return Vec::new();
        };
        let (t, m) = (ctx.theme, metrics(ctx));
        let s = t.spacing;
        let width = (view.width - s.s4 * 2.).min(s.s8 * 12.).max(0.);
        let pad = s.s5.min(width * 0.1);
        let inner = width - pad * 2.;
        let hint = lock.hint();
        let words = para_height(hint, m.copy, inner);
        let h = ctx.control_height();
        let height = pad * 2. + m.row + words + s.s3 + h + s.s2 + h;
        let c = view.center();
        let y = (c.y - height * 0.5).max(view.y);
        lock.card = Rect::new(c.x - width * 0.5, y, width, height.min(view.bottom() - y));
        let x = lock.card.x + pad;
        lock.hint = Rect::new(x, y + pad + m.row, inner, words);
        let field = Rect::new(x, lock.hint.bottom() + s.s3, inner, h);
        let button = Rect::new(x, field.bottom() + s.s2, inner, h);
        let (on_field, on_button) = lock.contexts(ctx, focused);
        let field = lock.input.layout(field, &on_field);
        let button = lock.button.layout(button, &on_button);
        let title = LayoutNode::new(
            self.shell.id.derived(u32::MAX),
            "This document has a password",
            WidgetRole::Text,
            Rect::new(x, y + pad, inner, m.row),
        );
        let ground =
            |node: LayoutNode| node.with_contrast(t.palette.text, t.palette.surface, false);
        let hint = LayoutNode::new(
            self.shell.id.derived(u32::MAX - 1),
            hint,
            WidgetRole::Text,
            lock.hint,
        )
        .with_semantics(Semantics::new(AccessRole::Status).named(hint));
        vec![ground(title), ground(hint), field, button]
    }
    fn lock_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.shell.id);
        let Stage::Locked(lock) = &mut self.stage else {
            return EventResponse::IGNORED;
        };
        if let Event::PointerDown { pos, .. } = e {
            if !lock.card.contains(*pos) {
                return EventResponse::IGNORED;
            }
        }
        let (on_field, on_button) = lock.contexts(ctx, focused);
        let mut resp = lock.input.handle_event(e, &on_field);
        if resp.request_focus {
            lock.on_button = false;
        }
        if !resp.handled {
            let more = lock.button.handle_event(e, &on_button);
            if more.request_focus {
                lock.on_button = true;
            }
            resp = resp.merge(more);
        }
        if let (
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            },
            true,
            false,
        ) = (e, focused, resp.handled)
        {
            if lock.on_button == modifiers.shift {
                lock.on_button = !modifiers.shift;
                return EventResponse::HANDLED_REPAINT;
            }
        }
        // The two belong to this widget, so it is the one that has the focus.
        resp.release_focus = false;
        if lock.input.take_submitted() || lock.button.was_clicked() {
            return resp.merge(self.unlock());
        }
        resp
    }

    fn pointer(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let view = self.pane.viewport;
        if let Some(r) = self.pane.handle(e, ScrollAxes::BOTH, ctx) {
            // A tap beside the line of a bar belongs to the page below it.
            if let Some(press) = self.pane.take_tap() {
                self.pane.replaying(true);
                let r = press.replay(|e| self.pointer(e, ctx).unwrap_or(EventResponse::IGNORED));
                self.pane.replaying(false);
                return Some(r);
            }
            self.moved();
            return Some(r.merge(EventResponse {
                request_tick: true,
                ..EventResponse::IGNORED
            }));
        }
        let direct = e.pointer_info().is_some_and(|p| p.kind.is_direct());
        // Links are as small as their letters, and a finger is not.
        let slop = if direct { ctx.theme.spacing.s4 } else { 0. };
        match *e {
            Event::Magnify { pos, delta } if view.contains_half_open(pos) && delta.is_finite() => {
                let to = self.percent() * (1. + delta.clamp(-0.5, 1.));
                self.resize(PdfZoom::Scale(to.clamp(STEPS[0], STEPS[16])), Some(pos));
                Some(waiting())
            }
            Event::SmartMagnify { pos } if view.contains_half_open(pos) => {
                let to = if self.zoom == PdfZoom::Width {
                    PdfZoom::Scale((self.percent() * 2.).min(STEPS[16]))
                } else {
                    PdfZoom::Width
                };
                self.resize(to, Some(pos));
                Some(waiting())
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } if view.contains_half_open(pos) => {
                self.shell.nav.focus_on(PAGES);
                self.show_number();
                self.pressed_link = self.link_at(pos, slop);
                self.link = None;
                self.unit = Unit::Letter;
                self.still = StillPress::at(pos);
                if !direct {
                    self.dragging = Some(pos);
                }
                if let (false, Some(spot)) = (direct, self.spot(pos)) {
                    let from = self.select.map(|s| s.0).filter(|_| modifiers.shift);
                    self.select = Some((from.unwrap_or(spot), spot));
                }
                Some(EventResponse {
                    request_focus: true,
                    ..waiting()
                })
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                ..
            } if view.contains_half_open(pos) => {
                self.choose(pos, if count == 2 { Unit::Word } else { Unit::Line });
                self.dragging = (!direct).then_some(pos);
                self.still = StillPress::at(pos);
                self.pressed_link = None;
                Some(EventResponse {
                    request_focus: true,
                    ..waiting()
                })
            }
            Event::LongPress { pos } if view.contains_half_open(pos) && self.on_text(pos) => {
                self.choose(pos, Unit::Word);
                self.pressed_link = None;
                Some(waiting())
            }
            Event::PointerMove(pos) if self.dragging.is_some() => {
                self.dragging = Some(pos);
                if self.still.moved(pos) {
                    self.drag_to(pos);
                }
                Some(EventResponse {
                    cursor: Some(CursorIcon::Text),
                    ..waiting()
                })
            }
            Event::PointerMove(pos) if view.contains_half_open(pos) => {
                let mut r = self.shell.nav.handle(e, ctx, self.shell.id).0;
                r.cursor = Some(if self.pane.on_bar(pos, ctx) {
                    CursorIcon::Default
                } else if self.shell.nav.hover.is_some_and(|k| k >= marks::FIRST)
                    || self.link_at(pos, slop).is_some()
                {
                    CursorIcon::Pointer
                } else if self.on_text(pos) {
                    CursorIcon::Text
                } else {
                    CursorIcon::Default
                });
                Some(r)
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.dragging.is_some() || self.pressed_link.is_some() => {
                self.dragging = None;
                let link = self.pressed_link.take();
                if self.range().is_none() {
                    self.select = None;
                    if link.is_some() && self.link_at(pos, slop) == link {
                        return link.map(|l| self.follow(l));
                    }
                }
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    fn choose(&mut self, pos: Point, unit: Unit) {
        self.unit = unit;
        if let Some(spot) = self.spot(pos) {
            self.select = Some(self.around(spot, unit));
        }
    }
    /// Takes the end of the selection to the pointer, by whole words or lines after a double or
    /// triple press.
    fn drag_to(&mut self, pos: Point) {
        let (Some((from, to)), Some(spot)) = (self.select, self.spot(pos)) else {
            return;
        };
        if self.unit == Unit::Letter {
            self.select = Some((from, spot));
            return;
        }
        let (a, b) = self.around(spot, self.unit);
        let (low, high) = (from.min(to), from.max(to));
        // The first word stays selected on whichever side the pointer is.
        self.select = Some(if a < low {
            (high, a)
        } else {
            (low, b.max(low))
        });
    }
    fn keyed(&mut self, key: Key, m: Modifiers, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let on = self.shell.nav.focus_key(ctx, self.shell.id);
        if m.primary() && !m.alt {
            if let Key::Character(c) = key {
                return match c.to_ascii_lowercase() {
                    'f' => Some(self.open_find()),
                    'g' if self.finding => Some(self.next_hit(m.shift)),
                    'c' if on == Some(PAGES) && self.range().is_some() => {
                        self.copy();
                        Some(waiting())
                    }
                    'a' if on == Some(PAGES) => {
                        self.select_all();
                        Some(waiting())
                    }
                    '+' | '=' => Some(self.step_zoom(true, None)),
                    '-' => Some(self.step_zoom(false, None)),
                    '0' => {
                        self.set_zoom(PdfZoom::Scale(1.));
                        Some(waiting())
                    }
                    _ => None,
                };
            }
        }
        if key == Key::Escape {
            if self.marks.cancel() {
                self.shell.nav.focus_on(PAGES);
                return Some(EventResponse::HANDLED_REPAINT);
            }
            if self.finding {
                return Some(self.close_find());
            }
            if self.select.take().is_some() {
                return Some(EventResponse::HANDLED_REPAINT);
            }
            return None;
        }
        if !m.alt
            && !m.primary()
            && (key == Key::function(3)
                || (key == Key::Enter && on == Some(PAGES) && self.link.is_none()))
        {
            if self.session.active() {
                self.step_search(m.shift);
                return Some(waiting());
            }
            if key == Key::function(3) && self.finding {
                return Some(self.next_hit(m.shift));
            }
        }
        if on == Some(QUERY) && key == Key::Enter {
            return Some(self.next_hit(m.shift));
        }
        if on == Some(NUMBER) && key == Key::Enter {
            return Some(self.jump());
        }
        // On a button the keys still move the pages, except those that press it or go on from it.
        let presses = matches!(key, Key::Character(' ') | Key::Enter | Key::Tab);
        let elsewhere = match on {
            Some(PAGES) => false,
            Some(QUERY | NUMBER) | None => true,
            _ => presses,
        };
        if elsewhere || m.ctrl || m.meta || m.alt {
            return None;
        }
        let line = ctx.theme.spacing.s8 * 1.5;
        let page = (self.pane.viewport.height - ctx.theme.spacing.s8).max(line);
        let across = self.pane.state.can_scroll_x();
        Some(match key {
            Key::ArrowDown => self.scroll(line),
            Key::ArrowUp => self.scroll(-line),
            Key::ArrowLeft | Key::ArrowRight if across => {
                let o = self.pane.offset();
                let by = if key == Key::ArrowRight { line } else { -line };
                self.pane.set_offset(o.x + by, o.y);
                waiting()
            }
            Key::ArrowRight => self.hop(true),
            Key::ArrowLeft => self.hop(false),
            Key::Character(' ') if self.link.is_none() => {
                self.scroll(if m.shift { -page } else { page })
            }
            Key::PageDown => self.scroll(page),
            Key::PageUp => self.scroll(-page),
            Key::Home => self.scroll(f32::MIN / 4.),
            Key::End => self.scroll(f32::MAX / 4.),
            Key::Character('+' | '=') => self.step_zoom(true, None),
            Key::Character('-') => self.step_zoom(false, None),
            Key::Character('0') => {
                self.set_zoom(PdfZoom::Width);
                waiting()
            }
            Key::Character('9') => {
                self.set_zoom(PdfZoom::Page);
                waiting()
            }
            Key::Character('r' | 'R') => {
                self.turn();
                waiting()
            }
            Key::Tab if self.step_link(m.shift) => waiting(),
            Key::Enter => {
                let link = self.link?;
                self.follow(link)
            }
            _ => return None,
        })
    }
    /// To the page whose number was typed.
    fn jump(&mut self) -> EventResponse {
        let field = self.fields.iter().find(|f| f.key == NUMBER);
        let page = field.and_then(|f| f.input.value().trim().parse::<usize>().ok());
        self.shell.nav.focus_on(PAGES);
        if let Some(page) = page {
            self.go_to(page.clamp(1, self.page_count().max(1)) - 1, None);
        }
        self.show_number();
        waiting()
    }
    /// The page before or after.
    fn hop(&mut self, on: bool) -> EventResponse {
        let to = if on {
            (self.page + 1).min(self.page_count().saturating_sub(1))
        } else {
            self.page.saturating_sub(1)
        };
        self.go_to(to, None);
        waiting()
    }
}

impl Lock {
    fn hint(&self) -> &'static str {
        if self.trying {
            "Trying the password…"
        } else if self.wrong {
            "That is not the password. Try it again."
        } else {
            "Enter it to read the document."
        }
    }
    /// The focus of the view, handed to the field and to the button.
    fn contexts<'a>(&self, ctx: &UiContext<'a>, focused: bool) -> (UiContext<'a>, UiContext<'a>) {
        let on = |id: WidgetId, here: bool| UiContext {
            focused: (focused && here).then_some(id),
            ..*ctx
        };
        (
            on(self.input.id(), !self.on_button),
            on(self.button.id(), self.on_button),
        )
    }
}

impl Model for PdfView {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "PDF document"
    }
    fn semantics(&self) -> Semantics {
        let title = self.summary.title.as_deref().unwrap_or("PDF document");
        let s = Semantics::new(AccessRole::Document).named(display_text(title));
        match &self.stage {
            Stage::Failed(why) => s.described(why),
            _ => s,
        }
    }
    fn build(&self, o: Point, width: f32, ctx: &UiContext<'_>) -> Doc {
        // Without a height of its own it is as high as a page is.
        let size = if self.page_count() > 0 {
            self.size(0)
        } else {
            Size::new(1., 1.414)
        };
        let page = width * size.height / size.width.max(f32::EPSILON);
        self.build_bounded(o, width, page.min(width * 2.) + self.tool_rows(ctx), ctx)
    }
    fn build_bounded(&self, o: Point, width: f32, height: f32, ctx: &UiContext<'_>) -> Doc {
        let mut doc = Doc::new();
        doc.height = height;
        let bars = self.tool_rows(ctx);
        if bars > 0. {
            self.draw_tools(&mut doc, Rect::new(o.x, o.y, width, bars), ctx);
        }
        let view = Rect::new(o.x, o.y + bars, width, (height - bars).max(0.));
        if let Some((title, more)) = self.note() {
            let (t, m) = (ctx.theme, metrics(ctx));
            let wide = (width - m.pad * 2.).max(0.);
            let more_height = more.map_or(0., |more| para_height(more, m.copy, wide));
            let y = view.center().y - (m.row + more_height) * 0.5;
            let w = text_width(title, m.copy).min(wide);
            let row = Rect::new(view.center().x - w * 0.5, y, w, m.row);
            doc.strong(row, title, m.copy, t.palette.text);
            if let Some(more) = more {
                let w = text_width(more, m.copy).min(wide);
                let x = view.center().x - w * 0.5;
                doc.para(x, row.bottom(), w + 1., more, m.copy, t.palette.muted);
            } else if matches!(self.stage, Stage::Opening) {
                let at = Point::new(row.x - t.spacing.s4, row.center().y);
                doc.status(at, ActivityState::Working);
            }
            let r = Rect::new(view.x, y, width, (m.row + more_height).min(view.height));
            let said = more.map_or_else(|| title.to_owned(), |more| format!("{title}. {more}"));
            doc.stop(Stop::new(NOTE, r, said).passive(AccessRole::Status));
        } else if matches!(self.stage, Stage::Open) {
            let at = format!("Page {} of {}", self.page + 1, self.page_count());
            doc.stop(
                Stop::new(PAGES, view, "Pages")
                    .described(at)
                    .role(AccessRole::ScrollArea),
            );
            self.retry_buttons(&mut doc, ctx);
            self.marks.buttons(&mut doc, view, &self.shell, ctx);
        }
        doc
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        match key {
            page_issues::RETRY.. => {
                if self.retry_page((key - page_issues::RETRY) as usize) {
                    self.shell.nav.focus_on(PAGES);
                    waiting()
                } else {
                    EventResponse::IGNORED
                }
            }
            marks::FIRST.. => self.marks.activate(key, &mut self.shell.nav),
            BACK => self.hop(false),
            ON => self.hop(true),
            SMALLER => self.step_zoom(false, None),
            LARGER => self.step_zoom(true, None),
            PERCENT => {
                self.set_zoom(PdfZoom::Scale(1.));
                waiting()
            }
            FIT => {
                let next = match self.zoom {
                    PdfZoom::Width => PdfZoom::Page,
                    _ => PdfZoom::Width,
                };
                self.set_zoom(next);
                waiting()
            }
            TURN => {
                self.turn();
                waiting()
            }
            FIND if self.finding => self.close_find(),
            FIND => self.open_find(),
            HIT_BACK => self.next_hit(true),
            HIT_ON => self.next_hit(false),
            FIND_CLOSE => self.close_find(),
            _ => EventResponse::IGNORED,
        }
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if !matches!(self.stage, Stage::Open) {
            return None;
        }
        if let Event::KeyDown { key, modifiers, .. } = e {
            if ctx.is_focused(self.shell.id) {
                return self.keyed(*key, *modifiers, ctx);
            }
            return None;
        }
        if matches!(e, Event::FocusLost) {
            self.dragging = None;
            self.pressed_link = None;
            self.link = None;
            self.pane.handle(e, ScrollAxes::BOTH, ctx);
            return None;
        }
        if let Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } = e {
            if self
                .shell
                .nav
                .stops()
                .iter()
                .any(|s| s.key >= marks::FIRST && s.rect.contains_half_open(*pos))
            {
                self.link = None;
                return None;
            }
            self.marks.cancel();
        }
        if matches!(e, Event::PointerUp { .. })
            && self.shell.nav.pressed.is_some_and(|k| k >= marks::FIRST)
        {
            return None;
        }
        self.pointer(e, ctx)
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
    fn fields_mut(&mut self) -> &mut [Field] {
        &mut self.fields
    }
    fn edited(&mut self, key: u64, _: &UiContext<'_>) {
        if key == QUERY {
            let field = self.fields.iter().find(|f| f.key == QUERY);
            let what = field
                .map(|f| f.input.value().to_owned())
                .unwrap_or_default();
            self.search(&what);
        }
    }
    fn tick(&mut self, dt_ms: f32, _: &UiContext<'_>) -> EventResponse {
        let was = self.note().is_some();
        self.settled = (self.settled + dt_ms).min(f32::MAX);
        self.waited += dt_ms;
        // Beyond the edge the pages come along with a selection.
        let view = self.pane.viewport;
        let mut moved = false;
        if let Some(pos) = self.dragging.filter(|_| !self.still.rests()) {
            let past = (pos.y - view.bottom()).max(0.) + (pos.y - view.y).min(0.);
            if past != 0. && self.range().is_some() {
                self.scroll(past.clamp(-view.height, view.height) * dt_ms / 100.);
                self.drag_to(pos);
                moved = true;
            }
        }
        let changed = self.hear();
        self.copier.tick(dt_ms);
        self.need();
        EventResponse {
            needs_repaint: changed || moved || was != self.note().is_some(),
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, _: &UiContext<'_>) -> bool {
        let dragged = self.dragging.filter(|_| !self.still.rests());
        let pulls = dragged.is_some_and(|pos| {
            let view = self.pane.viewport;
            self.range().is_some() && (pos.y < view.y || pos.y > view.bottom())
        });
        self.is_waiting() || pulls || self.copier.pending()
    }
}

impl Widget for PdfView {
    fn id(&self) -> WidgetId {
        self.shell.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        model_measure(self, c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let s = ctx.theme.spacing;
        let bars = self.tool_rows(ctx).min(r.height);
        let view = Rect::new(r.x, r.y + bars, r.width, r.height - bars);
        let gap = s.s3;
        let pad = if ctx.compact { s.s2 } else { s.s5 };
        let old = self.pane.viewport;
        if (view, gap, pad, ctx.scale_factor) != (old, self.gap, self.pad, self.device) {
            // What was at the top stays there when the window gets another size.
            let held = (!old.is_empty() && self.page_count() > 0)
                .then(|| self.locate(Point::new(old.center().x, old.y)));
            (self.gap, self.pad, self.device) = (gap, pad, ctx.scale_factor.max(0.1));
            self.pane.configure(view, self.whole(), ctx);
            self.k = self.fitting();
            self.configure();
            if let Some((page, at)) = held {
                let x = self.pane.offset().x;
                self.pane
                    .set_offset(x, self.top(page) + at.y * self.k(page));
            }
            self.moved();
            self.need();
        }
        self.project_marks(ctx);
        let lock = self.lay_lock(view, ctx);
        let mut node = model_layout(self, r, ctx);
        if !lock.is_empty() {
            return node.with_children(lock);
        }
        if matches!(self.stage, Stage::Open) {
            let p = &ctx.theme.palette;
            for page in self.seen() {
                let Some(shown) = self.place(page).intersection(&view) else {
                    continue;
                };
                let name = format!("Page {} of {}", page + 1, self.page_count());
                let mut about = Semantics::new(AccessRole::Group).named(name.as_str());
                let read = self.texts.get(&page);
                if let Some(read) = read {
                    let text = read.text.text();
                    let end = text
                        .char_indices()
                        .nth(SPOKEN)
                        .map_or(text.len(), |(n, _)| n);
                    about = about.described(display_text(&text[..end]));
                }
                let id = self.shell.id.derived((page as u32) << 12);
                let mut sheet = LayoutNode::new(id, name.as_str(), WidgetRole::Container, shown)
                    .with_overlap_policy(OverlapPolicy::AllowIntentional)
                    .with_semantics(about);
                let links = read.map(|r| r.links.as_slice()).unwrap_or_default();
                for (n, link) in links.iter().enumerate().take(LINKS) {
                    let Some(r) = self.over(page, link.rect).intersection(&shown) else {
                        continue;
                    };
                    let id = self.shell.id.derived(((page as u32) << 12) + 1 + n as u32);
                    let to = match &link.target {
                        PdfTarget::Address(to) => to.clone(),
                        PdfTarget::Page { page, .. } => format!("Page {}", page + 1),
                    };
                    // Without the wide gaps that a table of contents has between its columns.
                    let words = read.map(|read| read.text.under(link.rect));
                    let name = words
                        .map(|w| w.split_whitespace().collect::<Vec<_>>().join(" "))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| to.clone());
                    sheet.children.push(
                        LayoutNode::new(id, name.as_str(), WidgetRole::Control, r)
                            // Part of the text, whose size is up to the document.
                            .with_interactive(false)
                            .with_contrast(p.text, p.surface, false)
                            .with_semantics(
                                Semantics::new(AccessRole::Link)
                                    .named(display_text(&name))
                                    .described(display_text(&to))
                                    .with_actions(&[AccessActionKind::Press]),
                            ),
                    );
                }
                node.children.push(sheet);
            }
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        match &self.stage {
            Stage::Open => self.paint_pages(c, ctx),
            _ => c.fill_rect(self.pane.viewport, ctx.theme.palette.surface_sunken),
        }
        model_paint(self, c, ctx);
        if let Stage::Locked(lock) = &self.stage {
            let (t, m) = (ctx.theme, metrics(ctx));
            let radii = CornerRadii::all(t.radii.lg);
            c.fill_rounded_rect(lock.card, radii, t.palette.surface);
            c.stroke_rounded_rect(lock.card, radii, t.border_width(), t.palette.border);
            let title = Rect::new(lock.hint.x, lock.hint.y - m.row, lock.hint.width, m.row);
            let ink = t.palette.text;
            super::line_label(
                c,
                title,
                "This document has a password",
                m.copy,
                crate::FontWeight::SemiBold,
                ink,
                false,
            );
            let ink = if lock.wrong && !lock.trying {
                t.palette.danger
            } else {
                t.palette.muted
            };
            super::agent::common::paragraph(c, lock.hint, lock.hint(), m.copy, ink);
            let (field, button) = lock.contexts(ctx, ctx.is_focused(self.shell.id));
            lock.input.paint(c, &field);
            lock.button.paint(c, &button);
        }
    }
    fn wants_tick(&self) -> bool {
        // Waiting counts from the first moment, not only once it was laid out.
        self.shell.animating
            || self.is_waiting()
            || matches!(&self.stage, Stage::Locked(l) if l.input.wants_tick() || l.button.wants_tick())
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        match &self.stage {
            Stage::Locked(lock) => {
                let (field, _) = lock.contexts(ctx, ctx.is_focused(self.shell.id));
                lock.input.ime_cursor_rect(&field)
            }
            _ => model_caret(self, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let locked = matches!(self.stage, Stage::Locked(_));
        let resp = if locked {
            self.lock_event(e, ctx)
        } else {
            EventResponse::IGNORED
        };
        if locked && !matches!(e, Event::Tick { .. }) {
            return resp;
        }
        let was = self.shell.nav.focus;
        let resp = resp.merge(model_event(self, e, ctx));
        if was == Some(NUMBER) && self.shell.nav.focus != was {
            self.show_number();
        }
        self.need();
        if self.is_waiting() && !self.shell.animating {
            self.shell.animating = true;
            return resp.merge(EventResponse {
                request_tick: true,
                ..EventResponse::IGNORED
            });
        }
        resp
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Stage::Locked(lock) = &mut self.stage {
            let (field, button) = lock.contexts(ctx, ctx.is_focused(self.shell.id));
            let mut resp = lock
                .input
                .handle_accessibility_action(target, action, &field);
            if resp.handled {
                lock.on_button = false;
            } else {
                resp = lock
                    .button
                    .handle_accessibility_action(target, action, &button);
                lock.on_button |= resp.handled;
            }
            if lock.input.take_submitted() || lock.button.was_clicked() {
                resp = resp.merge(self.unlock());
            }
            return resp;
        }
        if matches!(action, AccessAction::Press) {
            let link = self.seen().find_map(|page| {
                let count = self.texts.get(&page)?.links.len().min(LINKS);
                let id = |n: usize| ((page as u32) << 12) + 1 + n as u32;
                let n = (0..count).find(|n| self.shell.id.derived(id(*n)) == target)?;
                Some((page, n))
            });
            if let Some(link) = link {
                return self.follow(link);
            }
        }
        model_action(self, target, action, ctx)
    }
}
/// Links of one page a screen reader can go to.
const LINKS: usize = 4000;
