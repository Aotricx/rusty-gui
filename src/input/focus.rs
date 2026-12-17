//! Ordered keyboard focus with nested modal scopes.

use std::collections::{HashMap, HashSet};

use crate::WidgetId;

/// One control in document tab order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusableEntry {
    /// Stable control identity.
    pub id: WidgetId,
    /// Whether this control can currently receive focus.
    pub enabled: bool,
    /// Enclosing modal, or `None` for the base document.
    pub scope: Option<WidgetId>,
}

#[derive(Debug)]
struct Scope {
    id: WidgetId,
    restore_to: Option<WidgetId>,
    awaiting_initial_focus: bool,
}

/// Per-window focus registry. Only controls in the innermost active scope
/// (or the base document when no scope is active) may receive focus.
#[derive(Debug, Default)]
pub struct FocusManager {
    entries: Vec<FocusableEntry>,
    positions: HashMap<WidgetId, usize>,
    focused: Option<WidgetId>,
    scopes: Vec<Scope>,
}

impl FocusManager {
    /// Creates an empty registry with no focus.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a control in tab order or updates it without changing its position.
    /// A modal opened before its contents are built takes focus on registration.
    pub fn register(&mut self, entry: FocusableEntry) {
        if let Some(&index) = self.positions.get(&entry.id) {
            self.entries[index] = entry;
        } else {
            self.positions.insert(entry.id, self.entries.len());
            self.entries.push(entry);
        }
        if self.focused == Some(entry.id) && !self.eligible(&entry) {
            self.blur();
        }
        if self.scopes.last().is_some_and(|s| s.awaiting_initial_focus) && self.eligible(&entry) {
            self.set_focus(Some(entry.id));
        }
    }

    fn set_focus(&mut self, target: Option<WidgetId>) {
        self.focused = target;
        if let Some(scope) = self.scopes.last_mut() {
            scope.awaiting_initial_focus = false;
        }
    }

    fn eligible(&self, entry: &FocusableEntry) -> bool {
        entry.enabled && entry.scope == self.scopes.last().map(|s| s.id)
    }

    /// Focuses an enabled control in the active scope. Returns false without
    /// changing focus if the control is missing, disabled or out of scope.
    pub fn focus(&mut self, id: WidgetId) -> bool {
        if self
            .positions
            .get(&id)
            .is_some_and(|&i| self.eligible(&self.entries[i]))
        {
            self.set_focus(Some(id));
            true
        } else {
            false
        }
    }

    /// Clears keyboard focus without changing the active scope.
    pub fn blur(&mut self) {
        self.set_focus(None);
    }

    /// Returns the control receiving keyboard input.
    #[must_use]
    pub fn focused(&self) -> Option<WidgetId> {
        self.focused
    }

    /// Advances Tab focus, wrapping to the first eligible control.
    pub fn tab_next(&mut self) -> Option<WidgetId> {
        self.traverse(false)
    }

    /// Moves Shift+Tab focus backward, wrapping to the last eligible control.
    pub fn tab_prev(&mut self) -> Option<WidgetId> {
        self.traverse(true)
    }

    fn traverse(&mut self, backwards: bool) -> Option<WidgetId> {
        let current = self.focused.and_then(|id| self.positions.get(&id).copied());
        let split = if backwards {
            current.unwrap_or(self.entries.len())
        } else {
            current.map_or(0, |i| i + 1)
        };
        let (before, after) = self.entries.split_at(split);
        let mut ordered = after.iter().chain(before);
        let next = if backwards {
            ordered.rfind(|entry| self.eligible(entry))
        } else {
            ordered.find(|entry| self.eligible(entry))
        };
        if let Some(entry) = next {
            self.set_focus(Some(entry.id));
        }
        self.focused
    }

    /// Traps focus in a modal and selects its first enabled control.
    /// Passing `None` saves the current focus for restoration.
    pub fn push_scope(&mut self, scope_id: WidgetId, restore_to: Option<WidgetId>) {
        self.scopes.push(Scope {
            id: scope_id,
            restore_to: restore_to.or(self.focused),
            awaiting_initial_focus: true,
        });
        self.focused = None;
        self.tab_next();
    }

    /// Leaves the innermost modal and restores its saved focus if still eligible.
    pub fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            self.focused = None;
            if let Some(id) = scope.restore_to {
                self.focus(id);
            }
            if self.focused.is_none() && !self.scopes.is_empty() {
                self.tab_next();
            }
        }
    }

    /// A covered modal can close programmatically while its child remains active.
    /// Transfer the parent's return target so the child skips the closed scope.
    pub(crate) fn remove_scope(&mut self, id: WidgetId) {
        if let Some(index) = self.scopes.iter().rposition(|scope| scope.id == id) {
            if index + 1 == self.scopes.len() {
                self.pop_scope();
            } else {
                let removed = self.scopes.remove(index);
                self.scopes[index].restore_to = removed.restore_to;
            }
        }
    }

    /// Removes vanished controls, invalidates saved targets and unwinds removed scopes.
    pub fn on_widgets_removed(&mut self, removed: &[WidgetId]) {
        if removed.is_empty() {
            return;
        }
        let removed: HashSet<_> = removed.iter().copied().collect();
        self.entries
            .retain(|e| !removed.contains(&e.id) && !e.scope.is_some_and(|s| removed.contains(&s)));
        self.positions.clear();
        self.positions
            .extend(self.entries.iter().enumerate().map(|(i, e)| (e.id, i)));
        self.focused = self.focused.filter(|id| self.positions.contains_key(id));
        for scope in &mut self.scopes {
            scope.restore_to = scope.restore_to.filter(|id| !removed.contains(id));
        }
        for id in removed {
            self.remove_scope(id);
        }
    }
}
