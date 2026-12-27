//! Per-history unread and follow state.
use std::{collections::HashSet, hash::Hash};

/// Tracks a single history independently of any editor or other open history.
/// Pass only newly delivered, eligible IDs to [`Self::arrived`]. Loading an
/// older page or receiving more text for an existing row is not an arrival.
pub struct ReadingPosition<K> {
    waiting: bool,
    pending: bool,
    divider: Option<K>,
    following: bool,
    seen: HashSet<K>,
    count: usize,
}

impl<K: Eq + Hash> ReadingPosition<K> {
    /// Opens at the first unread key, or follows the tail if all is read.
    pub fn open(first_unread: Option<K>) -> Self {
        Self {
            waiting: false,
            pending: first_unread.is_some(),
            following: first_unread.is_none(),
            divider: first_unread,
            seen: HashSet::new(),
            count: 0,
        }
    }

    /// Defers opening until the app supplies its read marker.
    pub fn waiting() -> Self {
        Self {
            waiting: true,
            following: false,
            ..Self::open(None)
        }
    }

    /// Supplies a delayed marker once. A jump made while waiting takes precedence.
    pub fn resolve(&mut self, first_unread: Option<K>) {
        if self.waiting {
            self.waiting = false;
            self.pending = first_unread.is_some();
            self.following = first_unread.is_none();
            self.divider = first_unread;
        }
    }

    /// Returns the opening key once, as soon as it exists in the loaded page.
    pub fn reveal(&mut self, loaded: impl FnOnce(&K) -> bool) -> Option<&K> {
        let key = self.divider.as_ref()?;
        if !self.pending || !loaded(key) {
            return None;
        }
        self.pending = false;
        Some(key)
    }

    /// Key before which the unread line belongs, even after opening.
    pub fn divider(&self) -> Option<&K> {
        self.divider.as_ref()
    }

    /// Reports whether the viewport reaches the end. A partial page reaching
    /// its end before the opening marker arrives must not consume that marker.
    pub fn observe(&mut self, at_end: bool) {
        if self.waiting || self.pending {
            return;
        }
        self.following = at_end;
        if at_end {
            self.count = 0;
        }
    }

    /// Records each eligible delivery once, even across repeated updates.
    pub fn arrived(&mut self, keys: impl IntoIterator<Item = K>) {
        for k in keys {
            if self.seen.insert(k) && !self.following {
                self.count += 1;
            }
        }
    }

    /// Clears the count and follows the latest content, overriding a pending open.
    pub fn jump(&mut self) {
        self.pending = false;
        self.waiting = false;
        self.observe(true);
    }

    /// Whether new content should stay pinned to the bottom.
    pub fn following(&self) -> bool {
        self.following
    }

    /// Count to display on the jump action.
    pub fn badge(&self) -> usize {
        self.count
    }

    /// Full accessible name of the jump action.
    pub fn jump_label(&self) -> String {
        if self.count == 0 {
            "Jump to latest".into()
        } else {
            format!("Jump to latest · {} new", self.count)
        }
    }
}
