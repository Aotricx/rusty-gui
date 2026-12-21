//! Snapshot undo/redo for scene edits.

use super::scene::Element;
use crate::ipc::JsonValue;
use std::collections::HashMap;
use std::sync::Arc;

/// One restorable state: the elements and which of them are selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// All elements, deleted ones included, in z-order. Snapshots share the elements
    /// that did not change between them.
    pub elements: Vec<Arc<Element>>,
    /// Selected element ids.
    pub selection: Vec<String>,
}

impl Snapshot {
    /// Captures `elements`, reusing those of `previous` that are unchanged.
    pub fn sharing(
        elements: &[Element],
        selection: Vec<String>,
        previous: &[Arc<Element>],
    ) -> Self {
        let old: HashMap<&str, &Arc<Element>> =
            previous.iter().map(|a| (a.id.as_str(), a)).collect();
        let elements = elements
            .iter()
            .map(|e| match old.get(e.id.as_str()) {
                Some(&a) if **a == *e => a.clone(),
                _ => Arc::new(e.clone()),
            })
            .collect();
        Self {
            elements,
            selection,
        }
    }
}

/// Most bytes the two stacks keep, the newest undo step aside.
const BYTE_LIMIT: usize = 64 * 1024 * 1024;

/// Bounded undo and redo stacks of [`Snapshot`]s.
///
/// `record` stores the state *before* an edit; `undo` and `redo` swap the current state
/// with the stored one. The oldest steps are dropped past 200 steps or 64 MiB.
#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    limit: usize,
    byte_limit: usize,
    /// References and size of every distinct element held, by address.
    held: HashMap<usize, (usize, usize)>,
    bytes: usize,
}
impl Default for History {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 200,
            byte_limit: BYTE_LIMIT,
            held: HashMap::new(),
            bytes: 0,
        }
    }
}
impl History {
    /// Remembers the state before an edit and clears the redo stack.
    pub fn record(&mut self, before: Snapshot) {
        if self.undo.last() == Some(&before) {
            return;
        }
        for gone in std::mem::take(&mut self.redo) {
            self.release(&gone);
        }
        self.hold(&before);
        self.undo.push(before);
        while self.undo.len() > 1 && (self.undo.len() > self.limit || self.bytes > self.byte_limit)
        {
            let oldest = self.undo.remove(0);
            self.release(&oldest);
        }
    }
    /// Steps back, given the current state; returns the state to show.
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.undo.pop()?;
        self.release(&prev);
        self.hold(&current);
        self.redo.push(current);
        Some(prev)
    }
    /// Steps forward, given the current state.
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.release(&next);
        self.hold(&current);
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
    /// Approximate bytes held by both stacks, shared elements counted once.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    /// Forgets all history (after loading another scene).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.held.clear();
        self.bytes = 0;
    }

    fn hold(&mut self, s: &Snapshot) {
        self.bytes += overhead(s);
        for e in &s.elements {
            let entry = self.held.entry(Arc::as_ptr(e) as usize).or_insert((0, 0));
            if entry.0 == 0 {
                entry.1 = weight(e);
                self.bytes += entry.1;
            }
            entry.0 += 1;
        }
    }
    /// Undoes [`Self::hold`]; call it while `s` is still alive.
    fn release(&mut self, s: &Snapshot) {
        self.bytes = self.bytes.saturating_sub(overhead(s));
        for e in &s.elements {
            let key = Arc::as_ptr(e) as usize;
            let Some(entry) = self.held.get_mut(&key) else {
                continue;
            };
            entry.0 -= 1;
            if entry.0 == 0 {
                self.bytes = self.bytes.saturating_sub(entry.1);
                self.held.remove(&key);
            }
        }
    }
}

/// Bytes a snapshot takes beside its elements.
fn overhead(s: &Snapshot) -> usize {
    let ids: usize = s.selection.iter().map(|id| 32 + id.len()).sum();
    s.elements.len() * size_of::<Arc<Element>>() + ids
}

/// Approximate size of one element.
fn weight(e: &Element) -> usize {
    let strings = e.id.len() + e.text.len() + e.original_text.len();
    let links = e.link.as_ref().map_or(0, String::len)
        + e.group_ids.iter().map(|g| 32 + g.len()).sum::<usize>()
        + e.bound_elements
            .iter()
            .map(|b| 64 + b.0.len() + b.1.len())
            .sum::<usize>();
    let extras: usize = e.extras.iter().map(|(k, v)| k.len() + json_weight(v)).sum();
    size_of::<Element>()
        + strings
        + links
        + extras
        + e.points.len() * size_of::<(f64, f64)>()
        + e.pressures.len() * size_of::<f64>()
}

fn json_weight(v: &JsonValue) -> usize {
    size_of::<JsonValue>()
        + match v {
            JsonValue::String(s) => s.len(),
            JsonValue::Array(a) => a.iter().map(json_weight).sum(),
            JsonValue::Object(o) => o.iter().map(|(k, v)| k.len() + json_weight(v)).sum(),
            _ => 0,
        }
}

#[cfg(test)]
mod tests {
    use super::super::scene::ElementKind;
    use super::*;

    #[test]
    fn large_distinct_steps_are_dropped_past_the_byte_limit() {
        let mut history = History::default();
        let mut e = Element::new("a", ElementKind::Text, 1);
        for i in 0..100 {
            e.text = "x".repeat(2 * 1024 * 1024);
            e.x = f64::from(i);
            history.record(Snapshot::sharing(std::slice::from_ref(&e), Vec::new(), &[]));
        }
        assert!(history.bytes() <= BYTE_LIMIT, "{}", history.bytes());
        assert!(history.can_undo());
        history.clear();
        assert_eq!(history.bytes(), 0);
    }
}
