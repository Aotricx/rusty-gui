//! Snapshot undo/redo for scene edits.

use super::scene::Element;

/// One restorable state: the elements and which of them are selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// All elements, deleted ones included, in z-order.
    pub elements: Vec<Element>,
    /// Selected element ids.
    pub selection: Vec<String>,
}

/// Bounded undo and redo stacks of [`Snapshot`]s.
///
/// `record` stores the state *before* an edit; `undo` and `redo` swap the current state
/// with the stored one, so each edit costs one clone of the scene.
#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    limit: usize,
}
impl Default for History {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 200,
        }
    }
}
impl History {
    /// Remembers the state before an edit and clears the redo stack.
    pub fn record(&mut self, before: Snapshot) {
        if self.undo.last() == Some(&before) {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    /// Steps back, given the current state; returns the state to show.
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }
    /// Steps forward, given the current state.
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }
    /// Whether undo is possible.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// Whether redo is possible.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Forgets all history (after loading another scene).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
