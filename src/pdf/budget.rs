//! A file owns the counters. A thread borrows them for one turn of the reader,
//! so two documents, concurrent page jobs and pauses between frames stay separate.
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Resource allowances for [opening a PDF](super::PdfDocument::open_with_limits).
/// Byte charges are cumulative estimates of decoding work, including repeated
/// reads. They are shared by all clones. They do not measure process memory.
#[derive(Clone, Copy, Debug)]
pub struct PdfLimits {
    /// Maximum source length.
    pub input_bytes: usize,
    /// Total allowance for parsing, streams and decoded data.
    pub document_bytes: usize,
    /// Part of that allowance available to any one page.
    pub page_bytes: usize,
    /// Maximum output from a compressed stream.
    pub stream_bytes: usize,
    /// Maximum pixels in a requested drawing.
    pub pixels: u64,
    /// Levels of lists, dictionaries and page branches (at most 64).
    pub nesting: usize,
    /// Maximum content operators per page job, including nested forms.
    pub operators: usize,
    /// Cooperative time allowance for opening or one page job. Waiting
    /// between incremental drawing turns does not count.
    pub time: Duration,
}
impl Default for PdfLimits {
    fn default() -> Self {
        Self {
            input_bytes: 64 << 20,
            document_bytes: 192 << 20,
            page_bytes: 64 << 20,
            stream_bytes: 24 << 20,
            pixels: 16 << 20,
            nesting: 64,
            operators: 1_000_000,
            time: Duration::from_secs(2),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}
#[cfg(target_arch = "wasm32")]
fn now() -> f64 {
    crate::platform::portable::now_ms() / 1000.
}

#[derive(Default)]
struct Used {
    total: usize,
    pages: HashMap<usize, usize>,
    failed: bool,
}
pub(super) struct Budget {
    pub limits: PdfLimits,
    used: Mutex<Used>,
}
struct Turn {
    budget: Arc<Budget>,
    page: Option<usize>,
    end: f64,
}
thread_local! {
    static TURN: RefCell<Option<Turn>> = const { RefCell::new(None) };
}
pub(super) struct Scope<'a> {
    previous: Option<Turn>,
    left: &'a mut f64,
}
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        if let Some(turn) = TURN.replace(self.previous.take()) {
            *self.left = turn.end - now();
            if *self.left <= 0. {
                turn.budget.fail();
            }
        }
    }
}

impl Budget {
    pub fn new(limits: PdfLimits) -> Arc<Self> {
        Arc::new(Self {
            limits,
            used: Mutex::default(),
        })
    }
    pub fn scope<'a>(self: &Arc<Self>, page: Option<usize>, left: &'a mut f64) -> Scope<'a> {
        let turn = Turn {
            budget: self.clone(),
            page,
            end: now() + *left,
        };
        Scope {
            previous: TURN.replace(Some(turn)),
            left,
        }
    }
    fn used(&self) -> std::sync::MutexGuard<'_, Used> {
        self.used
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn fail(&self) {
        self.used().failed = true;
    }
    pub fn exhausted(&self) -> bool {
        self.used().failed
    }
    fn charge<T>(&self, make: impl FnOnce(usize) -> Option<(usize, T)>) -> Option<T> {
        let (page, late) = TURN.with_borrow(|t| {
            t.as_ref()
                .map_or((None, false), |t| (t.page, now() >= t.end))
        });
        let mut used = self.used();
        if used.failed || late {
            used.failed = true;
            return None;
        }
        let mut left = self.limits.document_bytes - used.total;
        if let Some(p) = page {
            left =
                left.min(self.limits.page_bytes - used.pages.get(&p).copied().unwrap_or_default());
        }
        // Decoders here only use their local allowance. No callbacks to the file.
        let Some((n, value)) = make(left).filter(|(n, _)| *n <= left) else {
            used.failed = true;
            return None;
        };
        used.total += n;
        if let Some(p) = page {
            *used.pages.entry(p).or_default() += n;
        }
        Some(value)
    }
    pub fn spend(&self, n: usize) -> bool {
        self.charge(|_| Some((n, ()))).is_some()
    }
    pub fn expand(&self, decode: impl FnOnce(usize) -> Option<Vec<u8>>) -> Vec<u8> {
        self.charge(|left| {
            let data = decode(left.min(self.limits.stream_bytes))?;
            Some((data.len(), data))
        })
        .unwrap_or_default()
    }
}

// The lexer also reads short, built-in strings without a document.
pub(super) fn token(depth: usize, bytes: usize) -> bool {
    TURN.with_borrow(|turn| {
        turn.as_ref().is_none_or(|t| {
            if depth > t.budget.limits.nesting.min(super::MAX_DEPTH) {
                t.budget.fail();
                return false;
            }
            t.budget.spend(bytes)
        })
    })
}
