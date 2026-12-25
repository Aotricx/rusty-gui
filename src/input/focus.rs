//! Ordered keyboard focus with nested modal scopes.

use std::collections::{HashMap, HashSet};

use crate::{Key, WidgetId};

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

/// Arrow-key axis of a roving focus group (WAI-ARIA APG toolbar, radio group, tab list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupOrientation {
    /// Left / Right arrows move between members.
    #[default]
    Horizontal,
    /// Up / Down arrows move between members.
    Vertical,
    /// All four arrows move between members (grids, radio groups).
    Both,
}

impl GroupOrientation {
    /// `Some(true)` to move forward / `Some(false)` backward for an arrow `key` on this axis.
    #[must_use]
    pub const fn direction(self, key: Key) -> Option<bool> {
        let horizontal = matches!(self, Self::Horizontal | Self::Both);
        let vertical = matches!(self, Self::Vertical | Self::Both);
        match key {
            Key::ArrowRight if horizontal => Some(true),
            Key::ArrowLeft if horizontal => Some(false),
            Key::ArrowDown if vertical => Some(true),
            Key::ArrowUp if vertical => Some(false),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct Group {
    orientation: GroupOrientation,
    members: Vec<WidgetId>,
    /// Roving tab stop: the member Tab lands on.
    active: Option<WidgetId>,
}

/// Sort key of a tab slot: positive `tab_index` first (ascending), then document order.
type SlotKey = (u8, i32, usize);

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
    tab_index: HashMap<WidgetId, i32>,
    groups: HashMap<WidgetId, Group>,
    member_of: HashMap<WidgetId, WidgetId>,
    /// Lazily rebuilt Tab order; `None` whenever registration, scopes, groups or roving
    /// stops changed since the last traversal.
    order: Option<Vec<(SlotKey, WidgetId)>>,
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
        self.order = None;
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
        if let Some(id) = target {
            if let Some(group) = self.member_of.get(&id).and_then(|g| self.groups.get_mut(g)) {
                if group.active != Some(id) {
                    group.active = Some(id);
                    self.order = None;
                }
            }
        }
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

    /// Sets the `tabindex` of a control: positive values are visited first in ascending order
    /// (ties in document order), `0` follows document order, and negative values are
    /// reachable only programmatically ([`Self::focus`] or pointer), never by Tab.
    pub fn set_tab_index(&mut self, id: WidgetId, index: i32) {
        self.tab_index.insert(id, index);
        self.order = None;
    }

    /// Declares `group` as a roving-tabindex group: Tab visits one member (the last focused,
    /// initially the first) and arrow keys ([`Self::group_key`]) move among the members.
    pub fn define_group(&mut self, group: WidgetId, orientation: GroupOrientation) {
        self.groups.entry(group).or_insert(Group {
            orientation,
            members: Vec::new(),
            active: None,
        });
        if let Some(g) = self.groups.get_mut(&group) {
            g.orientation = orientation;
        }
        self.order = None;
    }

    /// Adds a registered control to `group` (document order = call order).
    /// Moves it out of its previous group. Ignored when the new group was not defined.
    pub fn add_to_group(&mut self, id: WidgetId, group: WidgetId) {
        if !self.groups.contains_key(&group) {
            return;
        }
        if let Some(old) = self.member_of.insert(id, group) {
            if old == group {
                return;
            }
            if let Some(previous) = self.groups.get_mut(&old) {
                previous.members.retain(|&member| member != id);
                previous.active = previous.active.filter(|&active| active != id);
            }
        }
        if let Some(g) = self.groups.get_mut(&group) {
            g.members.push(id);
            if self.focused == Some(id) {
                g.active = Some(id);
            }
        }
        self.order = None;
    }

    /// Carries each roving group's last focused member over from the registry of the previous
    /// layout, so Tab still returns to it after a rebuild.
    pub(crate) fn inherit_group_stops(&mut self, previous: &Self) {
        for (id, group) in &mut self.groups {
            let last = previous.groups.get(id).and_then(|g| g.active);
            if let Some(member) = last.filter(|m| group.members.contains(m)) {
                group.active = Some(member);
                self.order = None;
            }
        }
    }

    /// The group containing `id`, if any.
    #[must_use]
    pub fn group_of(&self, id: WidgetId) -> Option<WidgetId> {
        self.member_of.get(&id).copied()
    }

    /// Whether any modal scope is active.
    #[must_use]
    pub fn has_scope(&self) -> bool {
        !self.scopes.is_empty()
    }

    /// Activates `scope_id` as a focus trap without moving focus (used when rebuilding the
    /// registry after layout, where the current focus is restored by the caller).
    pub(crate) fn enter_scope_quiet(&mut self, scope_id: WidgetId) {
        self.scopes.push(Scope {
            id: scope_id,
            restore_to: None,
            awaiting_initial_focus: false,
        });
        self.order = None;
    }

    fn first_eligible_member(&self, group: &Group) -> Option<usize> {
        group
            .members
            .iter()
            .filter_map(|m| self.positions.get(m).copied())
            .filter(|&i| self.eligible(&self.entries[i]))
            .min()
    }

    fn key_for(&self, index: usize) -> SlotKey {
        let id = self.entries[index].id;
        let (slot, tab) = match self.member_of.get(&id).and_then(|g| self.groups.get(g)) {
            Some(group) => {
                let first = group
                    .members
                    .iter()
                    .filter_map(|m| self.positions.get(m).copied())
                    .min()
                    .unwrap_or(index);
                (first, self.tab_index.get(&self.entries[first].id))
            }
            None => (index, self.tab_index.get(&id)),
        };
        match tab.copied().unwrap_or(0) {
            t if t > 0 => (0, t, slot),
            _ => (1, 0, slot),
        }
    }

    /// Controls in Tab order (one roving member per group), rebuilt lazily after changes.
    pub fn tab_order(&mut self) -> Vec<WidgetId> {
        self.ensure_order();
        self.order
            .as_ref()
            .map(|o| o.iter().map(|(_, id)| *id).collect())
            .unwrap_or_default()
    }

    fn ensure_order(&mut self) {
        if self.order.is_some() {
            return;
        }
        let mut slots: Vec<(SlotKey, WidgetId)> = Vec::new();
        let mut seen_groups = HashSet::new();
        for (i, entry) in self.entries.iter().enumerate() {
            if !self.eligible(entry) {
                continue;
            }
            let group = self
                .member_of
                .get(&entry.id)
                .and_then(|g| self.groups.get(g).map(|group| (*g, group)));
            let (rep, tab) = match group {
                Some((gid, group)) => {
                    if !seen_groups.insert(gid) {
                        continue;
                    }
                    let first = self.first_eligible_member(group).unwrap_or(i);
                    let rep = group
                        .active
                        .filter(|a| {
                            self.positions
                                .get(a)
                                .is_some_and(|&p| self.eligible(&self.entries[p]))
                        })
                        .unwrap_or(self.entries[first].id);
                    let leader = group
                        .members
                        .iter()
                        .filter_map(|m| self.positions.get(m).copied())
                        .min()
                        .unwrap_or(first);
                    (rep, self.tab_index.get(&self.entries[leader].id).copied())
                }
                None => (entry.id, self.tab_index.get(&entry.id).copied()),
            };
            if tab.unwrap_or(0) < 0 {
                continue;
            }
            slots.push((
                self.key_for(self.positions.get(&rep).copied().unwrap_or(i)),
                rep,
            ));
        }
        slots.sort_by_key(|(key, _)| *key);
        self.order = Some(slots);
    }

    fn traverse(&mut self, backwards: bool) -> Option<WidgetId> {
        self.ensure_order();
        let from = self
            .focused
            .and_then(|id| self.positions.get(&id).copied())
            .map(|i| self.key_for(i));
        let order = self.order.as_deref().unwrap_or_default();
        let next = match from {
            None if backwards => order.last(),
            None => order.first(),
            Some(key) if backwards => order
                .iter()
                .rev()
                .find(|(k, _)| *k < key)
                .or_else(|| order.last()),
            Some(key) => order
                .iter()
                .find(|(k, _)| *k > key)
                .or_else(|| order.first()),
        }
        .map(|(_, id)| *id);
        if let Some(id) = next {
            self.set_focus(Some(id));
        }
        self.focused
    }

    /// Moves focus to the next/previous eligible member of the focused control's roving group,
    /// wrapping at the ends. `None` when focus is not in a group or the group has one member.
    pub fn group_step(&mut self, forward: bool) -> Option<WidgetId> {
        let current = self.focused?;
        let group = self.groups.get(self.member_of.get(&current)?)?;
        let eligible: Vec<WidgetId> = group
            .members
            .iter()
            .copied()
            .filter(|m| {
                self.positions
                    .get(m)
                    .is_some_and(|&p| self.eligible(&self.entries[p]))
            })
            .collect();
        let at = eligible.iter().position(|&m| m == current)?;
        let n = eligible.len();
        let target = eligible[if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        }];
        (target != current).then(|| {
            self.set_focus(Some(target));
            target
        })
    }

    /// Roving-focus key handling: arrows on the group's axis step between members and
    /// Home / End jump to the first / last. Returns the newly focused control, or `None` when
    /// the key does not apply (so the caller can let the widget or Tab logic handle it).
    pub fn group_key(&mut self, key: Key) -> Option<WidgetId> {
        let current = self.focused?;
        let group = self.groups.get(self.member_of.get(&current)?)?;
        let orientation = group.orientation;
        if let Some(forward) = orientation.direction(key) {
            return self.group_step(forward);
        }
        let ends = match key {
            Key::Home => true,
            Key::End => false,
            _ => return None,
        };
        let mut target = group.members.iter().copied().filter(|m| {
            self.positions
                .get(m)
                .is_some_and(|&p| self.eligible(&self.entries[p]))
        });
        let target = if ends {
            target.next()
        } else {
            target.next_back()
        }?;
        (target != current).then(|| {
            self.set_focus(Some(target));
            target
        })
    }

    /// Traps focus in a modal and selects its first enabled control.
    /// Passing `None` saves the current focus for restoration.
    pub fn push_scope(&mut self, scope_id: WidgetId, restore_to: Option<WidgetId>) {
        self.order = None;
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
            self.order = None;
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
                self.order = None;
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
        self.order = None;
        for group in self.groups.values_mut() {
            group.members.retain(|m| !removed.contains(m));
            group.active = group.active.filter(|a| !removed.contains(a));
        }
        self.groups
            .retain(|id, g| !removed.contains(id) && !g.members.is_empty());
        self.member_of
            .retain(|id, g| !removed.contains(id) && self.groups.contains_key(g));
        self.tab_index.retain(|id, _| !removed.contains(id));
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
