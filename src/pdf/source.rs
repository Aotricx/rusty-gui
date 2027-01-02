//! Where the pages of a [`PdfView`](crate::widgets::PdfView) come from.
use super::{PageWork, PdfDocument, PdfError, PdfHeading, PdfLimits, PdfLink, PdfPart, PdfText};
use crate::files::{PickedFile, Reply};
use crate::geometry::{Rect, Size};
use crate::scene::ImageData;
use std::collections::VecDeque;
use std::sync::Arc;

/// What a view wants from its source.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfAsk {
    /// Try this password.
    Unlock(String),
    /// Draw these parts, the most important first. They stand for all that were asked before, so
    /// what is not among them is not needed any more.
    Draw(Vec<PdfPart>),
    /// Read the letters and links of this page.
    Read(usize),
    /// Look for this on all pages, instead of what was looked for before. Empty for nothing.
    Find(String),
}

/// What a source has for its view.
#[derive(Clone, Debug)]
pub enum PdfNews {
    /// The document is open.
    Opened(PdfSummary),
    /// It needs a password. `wrong` when one was tried that is not it.
    Locked {
        /// Whether a password was tried and refused. False after one was sent says that it could
        /// not be tried, so what the person typed stays.
        wrong: bool,
    },
    /// It cannot be shown, for a reason a person can read.
    Failed(String),
    /// A part that was asked for.
    Drawn(PdfPart, Arc<ImageData>),
    /// The letters and links of a page.
    Read(usize, Arc<PdfText>, Vec<PdfLink>),
    /// What was found on a page: for each place the lines it covers.
    Found {
        /// What was looked for.
        what: String,
        /// The page, counted from 0.
        page: usize,
        /// In points from the top left corner of the page.
        places: Vec<Vec<Rect>>,
    },
    /// All pages were looked at.
    Searched(String),
}

/// What a view knows about a document before it draws anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfSummary {
    /// The size of each page in points.
    pub sizes: Vec<Size>,
    /// What the document calls itself.
    pub title: Option<String>,
    /// The table of contents.
    pub headings: Vec<PdfHeading>,
}

/// The specific page work that failed. Carry the original request so a late
/// report cannot disable a different zoom level or search.
#[derive(Clone, Debug, PartialEq)]
pub enum PageOperation {
    /// Rendering this part at the requested scale and rotation.
    Draw(PdfPart),
    /// Reading text and links.
    Read,
    /// Searching for this query.
    Search(String),
}

/// A recoverable error on one page. Keep private details out of the reason.
#[derive(Clone, PartialEq)]
pub struct PageIssue {
    /// Zero-based page.
    pub page: usize,
    /// Which request failed.
    pub operation: PageOperation,
    /// Explanation for the reader.
    pub reason: String,
}
impl PageIssue {
    /// Reports an observed failure. A slow reply alone is not a failure.
    pub fn new(page: usize, operation: PageOperation, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            page,
            operation,
            reason: crate::untrusted::display_text(&reason).into_owned(),
        }
    }
}
impl std::fmt::Debug for PageIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageIssue")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

/// Gives a [`PdfView`](crate::widgets::PdfView) what it shows. [`PdfReader`] does it with a file
/// that is here; an app can bring its own, for example for a document on another computer.
///
/// All calls come from the thread of the window and must not wait.
pub trait PdfSource {
    /// Takes a request. The answer comes later with [`Self::news`].
    fn ask(&mut self, ask: PdfAsk);
    /// The next thing that is ready. Asked in every frame while the view waits for something.
    fn news(&mut self) -> Option<PdfNews>;
    /// Next individual page failure, without waiting. Sources that cannot
    /// distinguish these errors need no separate channel.
    fn take_page_issue(&mut self) -> Option<PageIssue> {
        None
    }
}

/// Reads a document that is here. It works on a thread of its own, and in a browser, which has
/// none for it, in short turns between the frames.
pub struct PdfReader {
    limits: PdfLimits,
    file: Option<Reply<Vec<u8>>>,
    failed: Option<String>,
    hands: Hands,
}
impl std::fmt::Debug for PdfReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfReader")
    }
}
impl PdfReader {
    /// Reads a file a person chose or dropped.
    pub fn open(file: &PickedFile) -> Self {
        Self::open_with_limits(file, PdfLimits::default())
    }
    /// Reads a chosen file with the given limits, checking its size before loading.
    pub fn open_with_limits(file: &PickedFile, limits: PdfLimits) -> Self {
        let fits = file.size() <= limits.input_bytes as u64;
        Self {
            limits,
            file: fits.then(|| file.read(0, limits.input_bytes.saturating_add(1))),
            failed: (!fits).then(|| PdfError::TooLarge.to_string()),
            hands: Hands::new(),
        }
    }
    /// Reads a document from memory.
    pub fn from_bytes(bytes: impl Into<Arc<Vec<u8>>>) -> Self {
        Self::from_bytes_with_limits(bytes, PdfLimits::default())
    }
    /// Reads a document in memory with the given limits.
    pub fn from_bytes_with_limits(bytes: impl Into<Arc<Vec<u8>>>, limits: PdfLimits) -> Self {
        let mut hands = Hands::new();
        hands.give(Order::Open(bytes.into(), limits));
        Self {
            limits,
            file: None,
            failed: None,
            hands,
        }
    }
}
impl PdfSource for PdfReader {
    fn ask(&mut self, ask: PdfAsk) {
        self.hands.give(Order::Ask(ask));
    }
    fn news(&mut self) -> Option<PdfNews> {
        match self.file.as_mut().and_then(Reply::take) {
            Some(Ok(bytes)) => {
                self.file = None;
                self.hands.give(Order::Open(Arc::new(bytes), self.limits));
            }
            Some(Err(why)) => {
                self.file = None;
                self.failed = Some(why.to_string());
            }
            None => {}
        }
        if let Some(why) = self.failed.take() {
            return Some(PdfNews::Failed(why));
        }
        self.hands.news()
    }
    fn take_page_issue(&mut self) -> Option<PageIssue> {
        self.hands.issue()
    }
}

enum Order {
    Open(Arc<Vec<u8>>, PdfLimits),
    Ask(PdfAsk),
}

/// Does what was asked, a little at a time.
#[derive(Default)]
struct Engine {
    limits: PdfLimits,
    bytes: Option<Arc<Vec<u8>>>,
    document: Option<PdfDocument>,
    password: Option<String>,
    parts: VecDeque<PdfPart>,
    work: Option<(PdfPart, PageWork)>,
    pages: VecDeque<usize>,
    /// What is looked for, and the next page to look at.
    search: Option<(String, usize)>,
    news: VecDeque<PdfNews>,
    issues: VecDeque<PageIssue>,
}
impl Engine {
    fn take(&mut self, order: Order) {
        match order {
            Order::Open(bytes, limits) => {
                *self = Self {
                    limits,
                    bytes: Some(bytes),
                    password: Some(String::new()),
                    ..Self::default()
                };
            }
            Order::Ask(PdfAsk::Unlock(password)) => self.password = Some(password),
            Order::Ask(PdfAsk::Draw(parts)) => {
                if self.work.as_ref().is_some_and(|(p, _)| !parts.contains(p)) {
                    self.work = None;
                }
                let now = self.work.as_ref().map(|(p, _)| *p);
                self.parts = parts.into_iter().filter(|p| Some(*p) != now).collect();
            }
            Order::Ask(PdfAsk::Read(page)) => {
                if !self.pages.contains(&page) {
                    self.pages.push_back(page);
                }
            }
            Order::Ask(PdfAsk::Find(what)) => {
                self.search = (!what.trim().is_empty()).then_some((what, 0));
            }
        }
    }
    fn is_idle(&self) -> bool {
        if self.document.is_none() {
            return self.password.is_none() || self.bytes.is_none();
        }
        self.work.is_none()
            && self.parts.is_empty()
            && self.pages.is_empty()
            && self.search.is_none()
    }
    /// The next small piece. Pictures come before letters, and the search comes last.
    fn go_on(&mut self) {
        self.advance();
        if self
            .document
            .as_ref()
            .is_some_and(|d| d.0.shared.file.budget.exhausted())
        {
            *self = Self::default();
            self.news
                .push_back(PdfNews::Failed(PdfError::TooLarge.to_string()));
        }
    }
    fn advance(&mut self) {
        let Some(document) = &self.document else {
            self.unlock();
            return;
        };
        if let Some((part, mut work)) = self.work.take() {
            if work.go_on(64) {
                self.work = Some((part, work));
            } else if let Some(picture) = work.picture() {
                self.news.push_back(PdfNews::Drawn(part, Arc::new(picture)));
            } else {
                self.draw_failed(part);
            }
        } else if let Some(part) = self.parts.pop_front() {
            self.work = document.drawing(part).map(|work| (part, work));
            if self.work.is_none() {
                self.draw_failed(part);
            }
        } else if let Some(page) = self.pages.pop_front() {
            if let Some(text) = document.text(page) {
                let links = document.links(page);
                self.news
                    .push_back(PdfNews::Read(page, Arc::new(text), links));
            } else {
                self.issues.push_back(PageIssue::new(
                    page,
                    PageOperation::Read,
                    "Could not read page text",
                ));
            }
        } else if let Some((what, page)) = self.search.take() {
            if page >= document.page_count() {
                self.news.push_back(PdfNews::Searched(what));
                return;
            }
            let Some(text) = document.text(page) else {
                self.issues.push_back(PageIssue::new(
                    page,
                    PageOperation::Search(what.clone()),
                    "Could not search this page",
                ));
                self.search = Some((what, page + 1));
                return;
            };
            let places: Vec<Vec<Rect>> = text
                .find(&what)
                .into_iter()
                .map(|range| text.rects(range))
                .collect();
            if !places.is_empty() {
                let what = what.clone();
                self.news.push_back(PdfNews::Found { what, page, places });
            }
            self.search = Some((what, page + 1));
        }
    }
    fn draw_failed(&mut self, part: PdfPart) {
        self.issues.push_back(PageIssue::new(
            part.page,
            PageOperation::Draw(part),
            "Could not draw this page",
        ));
    }
    fn unlock(&mut self) {
        let (Some(bytes), Some(password)) = (&self.bytes, self.password.take()) else {
            return;
        };
        let news = match PdfDocument::open_with_limits(Arc::clone(bytes), &password, self.limits) {
            Ok(document) => {
                let sizes = (0..document.page_count()).filter_map(|n| document.page_size(n));
                let summary = PdfSummary {
                    sizes: sizes.collect(),
                    title: document.title(),
                    headings: document.headings(),
                };
                self.bytes = None;
                self.document = Some(document);
                PdfNews::Opened(summary)
            }
            Err(PdfError::Password) => PdfNews::Locked {
                wrong: !password.is_empty(),
            },
            Err(why) => PdfNews::Failed(why.to_string()),
        };
        self.news.push_back(news);
    }
}

#[cfg(not(target_arch = "wasm32"))]
use thread::Hands;
#[cfg(not(target_arch = "wasm32"))]
mod thread {
    use super::{Engine, Order, PageIssue, PdfNews};
    use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

    /// A thread that ends when nobody asks it any more.
    pub struct Hands {
        orders: Sender<Order>,
        news: Receiver<PdfNews>,
        issues: Receiver<PageIssue>,
        failed: Option<PdfNews>,
    }
    impl Hands {
        pub fn new() -> Self {
            let (orders, inbox) = channel();
            let (outbox, news) = channel();
            let (errors, issues) = channel();
            // The thread has the only outbox: without a thread the channel is closed.
            let started = std::thread::Builder::new()
                .name("pdf".into())
                .spawn(move || work(&inbox, &outbox, &errors));
            Self {
                orders,
                news,
                issues,
                failed: started.err().map(|e| PdfNews::Failed(e.to_string())),
            }
        }
        pub fn give(&mut self, order: Order) {
            // Fails when the thread has ended, which `news` says.
            let _ = self.orders.send(order);
        }
        pub fn issue(&mut self) -> Option<PageIssue> {
            self.issues.try_recv().ok()
        }
        pub fn news(&mut self) -> Option<PdfNews> {
            self.failed.take().or_else(|| self.news.try_recv().ok())
        }
    }
    fn work(inbox: &Receiver<Order>, outbox: &Sender<PdfNews>, errors: &Sender<PageIssue>) {
        let mut engine = Engine::default();
        loop {
            if engine.is_idle() {
                match inbox.recv() {
                    Ok(order) => engine.take(order),
                    Err(_) => return,
                }
            }
            loop {
                match inbox.try_recv() {
                    Ok(order) => engine.take(order),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            engine.go_on();
            for issue in engine.issues.drain(..) {
                if errors.send(issue).is_err() {
                    return;
                }
            }
            for news in engine.news.drain(..) {
                if outbox.send(news).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
use turns::Hands;
#[cfg(target_arch = "wasm32")]
mod turns {
    use super::{Engine, Order, PageIssue, PdfNews};
    use crate::platform::portable::now_ms;

    /// How long one turn may take. The rest of a frame belongs to the window.
    const TURN_MS: f64 = 9.;

    #[derive(Default)]
    pub struct Hands {
        engine: Engine,
        until: f64,
    }
    impl Hands {
        pub fn new() -> Self {
            Self::default()
        }
        pub fn give(&mut self, order: Order) {
            self.engine.take(order);
        }
        pub fn issue(&mut self) -> Option<PageIssue> {
            self.engine.issues.pop_front()
        }
        /// Works until something is ready or the turn is over. A view asks until there is
        /// nothing, so all calls of a frame share one turn.
        pub fn news(&mut self) -> Option<PdfNews> {
            let mut now = now_ms();
            if now > self.until + TURN_MS / 2. {
                self.until = now + TURN_MS;
            }
            while self.engine.news.is_empty() && !self.engine.is_idle() && now < self.until {
                self.engine.go_on();
                now = now_ms();
            }
            self.engine.news.pop_front()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_over_budget_stops_the_reader_and_reports_one_failure() {
        let mut reader = Engine::default();
        let bytes = include_bytes!("../../examples/pdf_view/lagoon.pdf").to_vec();
        reader.take(Order::Open(
            Arc::new(bytes),
            PdfLimits {
                page_bytes: 1,
                ..Default::default()
            },
        ));
        reader.go_on();
        assert!(matches!(reader.news.pop_front(), Some(PdfNews::Opened(_))));
        reader.take(Order::Ask(PdfAsk::Read(0)));
        reader.take(Order::Ask(PdfAsk::Find("lagoon".into())));
        reader.go_on();
        assert!(matches!(reader.news.pop_front(), Some(PdfNews::Failed(_))));
        assert!(reader.news.is_empty() && reader.issues.is_empty() && reader.is_idle());
    }
}
