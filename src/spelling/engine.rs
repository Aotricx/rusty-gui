//! The thread that asks the checker, and what it has answered.
use super::{Checker, words};
use crate::WidgetId;
use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed},
    },
};

/// Pieces of text whose answer is remembered.
const REMEMBERED: usize = 8192;

pub(super) type Marks = Arc<[Range<usize>]>;

/// What waits for the checker and what it said.
#[derive(Default)]
struct State {
    /// `None` while the answer is on its way.
    known: HashMap<Arc<str>, Option<Marks>>,
    queue: Vec<(WidgetId, Arc<str>)>,
    orders: Vec<Order>,
    answers: Vec<(u64, Vec<String>)>,
}

/// What a person asked for, which goes before any text.
enum Order {
    Suggest(u64, String, Range<usize>),
    Learn(String),
    Ignore(String),
}

static ENABLED: AtomicBool = AtomicBool::new(true);
/// Whether the system may be asked, see [`use_system`].
static SYSTEM: AtomicBool = AtomicBool::new(false);
static WINDOWED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// 0 not known, 1 a checker is there, 2 there is none.
static FOUND: AtomicU8 = AtomicU8::new(0);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static WORK: Condvar = Condvar::new();
/// Grows with everything that can change what is underlined.
static NEWS: AtomicU64 = AtomicU64::new(1);
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Own {
    checker: Box<dyn Checker>,
    state: State,
}

thread_local! {
    static OWN: RefCell<Option<Own>> = const { RefCell::new(None) };
}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn set_enabled(on: bool) {
    if ENABLED.swap(on, Relaxed) != on {
        NEWS.fetch_add(1, Relaxed);
    }
}
pub(super) fn is_enabled() -> bool {
    ENABLED.load(Relaxed)
}
pub(super) fn is_available() -> Option<bool> {
    if OWN.with_borrow(Option::is_some) {
        return Some(true);
    }
    match FOUND.load(Relaxed) {
        0 => None,
        found => Some(found == 1),
    }
}
pub(super) fn use_checker(checker: Box<dyn Checker>) {
    let state = State::default();
    OWN.set(Some(Own { checker, state }));
    NEWS.fetch_add(1, Relaxed);
}
pub(super) fn use_system() {
    SYSTEM.store(true, Relaxed);
}
/// A window of the system is about to open, with a loop that runs what the main thread has to do.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(crate) fn start_with_window() {
    WINDOWED.store(true, Relaxed);
    use_system();
}
/// Whether the loop of the windows runs, or is about to.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn has_window() -> bool {
    WINDOWED.load(Relaxed)
}
pub(super) fn news() -> u64 {
    NEWS.load(Relaxed)
}

/// Whether anybody can answer.
pub(super) fn answers() -> bool {
    is_enabled()
        && (OWN.with_borrow(Option::is_some) || SYSTEM.load(Relaxed) && FOUND.load(Relaxed) != 2)
}

/// What is known about `pieces`, which are all that `field` shows. Asks for the rest, and no longer
/// for what the field showed before.
pub(super) fn check(field: WidgetId, pieces: &[&str]) -> Vec<Option<Marks>> {
    let own = OWN.with_borrow_mut(|own| {
        let own = own.as_mut()?;
        let found = own.state.wanted(field, pieces);
        if own.state.queue.is_empty() {
            return Some(found);
        }
        for (_, text) in std::mem::take(&mut own.state.queue) {
            let marks = own.checker.misspelled(&text);
            own.state.learned(text, marks);
        }
        Some(own.state.wanted(field, pieces))
    });
    if let Some(found) = own {
        return found;
    }
    start();
    let mut slot = state();
    let state = slot.get_or_insert_default();
    let found = state.wanted(field, pieces);
    let waits = !state.queue.is_empty();
    drop(slot);
    if waits {
        WORK.notify_one();
    }
    found
}

impl State {
    fn wanted(&mut self, field: WidgetId, pieces: &[&str]) -> Vec<Option<Marks>> {
        let known = &mut self.known;
        self.queue.retain(|(from, text)| {
            let keep = *from != field || pieces.contains(&text.as_ref());
            if !keep {
                known.remove(text);
            }
            keep
        });
        if known.len() > REMEMBERED {
            known.retain(|_, marks| marks.is_none());
        }
        let queue = &mut self.queue;
        let look = |piece: &&str| {
            if let Some(marks) = known.get(*piece) {
                return marks.clone();
            }
            let text: Arc<str> = Arc::from(*piece);
            known.insert(text.clone(), None);
            queue.push((field, text));
            None
        };
        pieces.iter().map(look).collect()
    }

    fn learned(&mut self, text: Arc<str>, mut marks: Vec<Range<usize>>) {
        marks.retain(|word| words::is_language(&text, word));
        self.known.insert(text, Some(marks.into()));
    }

    /// Forgets every answer after a word became right.
    fn forget(&mut self) {
        self.known.retain(|_, marks| marks.is_none());
    }
}

/// Suggestions on their way.
#[derive(Debug)]
pub(crate) struct Suggesting(u64);

impl Suggesting {
    /// What came, once.
    pub(crate) fn take(&self) -> Option<Vec<String>> {
        let find = |state: &mut State| {
            let at = state.answers.iter().position(|(id, _)| *id == self.0)?;
            Some(state.answers.swap_remove(at).1)
        };
        if OWN.with_borrow(Option::is_some) {
            return OWN.with_borrow_mut(|own| find(&mut own.as_mut()?.state));
        }
        find(state().as_mut()?)
    }
}

/// Asks what could be meant by the word at `word` in `text`.
pub(crate) fn suggest(text: &str, word: Range<usize>) -> Suggesting {
    let id = NEXT.fetch_add(1, Relaxed);
    order(Order::Suggest(id, text.to_owned(), word));
    Suggesting(id)
}
pub(crate) fn learn(word: &str) {
    order(Order::Learn(word.to_owned()));
}
pub(crate) fn ignore(word: &str) {
    order(Order::Ignore(word.to_owned()));
}

fn order(order: Order) {
    let order = OWN.with_borrow_mut(|own| match own {
        Some(own) => {
            let checker = own.checker.as_mut();
            order.carry_out(checker, |tell| tell(&mut own.state));
            None
        }
        None => Some(order),
    });
    let Some(order) = order else { return };
    start();
    state().get_or_insert_default().orders.push(order);
    WORK.notify_one();
}

impl Order {
    fn carry_out(
        self,
        checker: &mut dyn Checker,
        mut told: impl FnMut(&mut dyn FnMut(&mut State)),
    ) {
        match self {
            Self::Suggest(id, text, word) => {
                let mut found = checker.suggestions(&text, word);
                told(&mut |state| state.answers.push((id, std::mem::take(&mut found))));
            }
            Self::Learn(word) => {
                checker.learn(&word);
                told(&mut State::forget);
            }
            Self::Ignore(word) => {
                checker.ignore(&word);
                told(&mut State::forget);
            }
        }
        NEWS.fetch_add(1, Relaxed);
    }
}

/// Starts the thread of the system's checker at the first text.
fn start() {
    if STARTED.swap(true, Relaxed) {
        return;
    }
    let work = || {
        let mut checker = crate::platform::spelling::system();
        FOUND.store(if checker.is_some() { 1 } else { 2 }, Relaxed);
        NEWS.fetch_add(1, Relaxed);
        while let Some(checker) = checker.as_mut() {
            answer(checker.as_mut());
        }
        // Whoever asked meanwhile hears that nothing comes.
        if let Some(state) = state().as_mut() {
            state.queue.clear();
            state.known.clear();
        }
    };
    let started = std::thread::Builder::new()
        .name("spelling".into())
        .spawn(work);
    if started.is_err() {
        // A page has no threads, and no checker either.
        FOUND.store(2, Relaxed);
        NEWS.fetch_add(1, Relaxed);
    }
}

/// Waits for one thing to do and does it.
fn answer(checker: &mut dyn Checker) {
    let mut slot = state();
    let (order, text) = loop {
        let waiting = slot.get_or_insert_default();
        if !waiting.orders.is_empty() {
            break (Some(waiting.orders.remove(0)), None);
        }
        // What was typed last is what the person looks at.
        if let Some((_, text)) = waiting.queue.pop() {
            break (None, Some(text));
        }
        slot = WORK.wait(slot).unwrap_or_else(PoisonError::into_inner);
    };
    drop(slot);
    if let Some(order) = order {
        order.carry_out(checker, |tell| tell(state().get_or_insert_default()));
    }
    if let Some(text) = text {
        let marks = checker.misspelled(&text);
        state().get_or_insert_default().learned(text, marks);
        NEWS.fetch_add(1, Relaxed);
    }
}
