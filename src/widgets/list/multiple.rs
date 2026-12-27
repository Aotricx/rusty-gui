//! Flat lists share the same anchors and range rules as grouped views.
use super::*;
use crate::{GroupRow, GroupSelection, LivePoliteness, Modifiers};

#[derive(Debug, Default)]
pub(super) struct Multiple {
    group: GroupSelection<String>,
    tapping: bool,
}

impl Multiple {
    fn sync(&mut self, items: &[ListRowItem]) -> bool {
        let removed = self.group.sync(items.iter().map(|item| {
            let row = GroupRow::leaf(item.id.clone());
            if item.disabled { row.disabled() } else { row }
        }));
        self.tapping &= !self.group.explicit_keys().is_empty();
        removed > 0
    }
    fn choose(&mut self, key: &String, modifiers: Modifiers) -> bool {
        let keys = self.group.explicit_keys();
        let changed = keys.len() != 1 || !keys.contains(key);
        // A replacement range can have the same size as a different selection.
        let before = (modifiers.shift && !modifiers.primary()).then(|| keys.clone());
        let count = keys.len();
        self.group.select(key, modifiers);
        if modifiers.shift {
            let after = self.group.explicit_keys();
            before.map_or(count != after.len(), |old| &old != after)
        } else {
            modifiers.primary() || changed
        }
    }
}

impl List {
    /// Enables ranges, primary-modifier toggles, select all, and hold-to-select.
    /// Hold Cmd/Ctrl and use the up and down arrows to move without selecting.
    /// Cmd/Ctrl+Space toggles the row at the cursor without opening it.
    /// Supply unique row IDs. Ordinary clicks still open one row.
    #[must_use]
    pub fn with_multiple(mut self, enabled: bool) -> Self {
        if enabled && self.multiple.is_none() {
            let mut state = Multiple::default();
            state.sync(&self.items);
            if let Some(i) = self.selected {
                state.group.select(&self.items[i].id, Modifiers::default());
            }
            self.multiple = Some(Box::new(state));
        } else if !enabled {
            self.selected = self.selected_index();
            self.multiple = None;
        }
        self
    }
    /// Selected IDs in current display order, including offscreen rows.
    #[must_use]
    pub fn selected_ids(&self) -> Vec<&str> {
        match &self.multiple {
            Some(state) => state.group.selected_leaves().map(String::as_str).collect(),
            None => self
                .selected
                .iter()
                .map(|&i| self.items[i].id.as_str())
                .collect(),
        }
    }
    /// Whether rows show checks, because several are chosen or a held finger began it. Then is the
    /// time to offer commands for all of them.
    #[must_use]
    pub fn is_choosing(&self) -> bool {
        self.show_checks()
    }
    /// What a drag from this point takes along: all chosen rows from one of them, else the row.
    /// For a [`DragArea`](crate::widgets::DragArea).
    #[must_use]
    pub fn ids_at(&self, pos: Point) -> Vec<String> {
        match self.rows.hit(pos, &|i| !self.items[i].disabled) {
            Some(i) if self.is_chosen(i) => {
                self.selected_ids().into_iter().map(String::from).collect()
            }
            Some(i) => vec![self.items[i].id.clone()],
            None => vec![],
        }
    }
    /// Returns true once when the set of chosen rows has changed.
    pub fn take_selection_changed(&mut self) -> bool {
        std::mem::take(&mut self.selection_changed)
    }
    /// Deselects every row and leaves touch selection mode.
    pub fn clear_selection(&mut self) {
        self.selection_changed |= self.selected_index().is_some();
        if let Some(state) = &mut self.multiple {
            state.group.clear();
            state.tapping = false;
        }
        self.selected = None;
    }
    pub(super) fn is_chosen(&self, i: usize) -> bool {
        self.multiple.as_ref().map_or_else(
            || self.selected == Some(i),
            |state| state.group.is_explicit(&self.items[i].id),
        )
    }
    pub(super) fn show_checks(&self) -> bool {
        self.multiple
            .as_ref()
            .is_some_and(|state| state.tapping || state.group.explicit_keys().len() > 1)
    }
    pub(super) fn list_semantics(&self) -> Semantics {
        let root =
            Semantics::new(AccessRole::ListBox).named(self.label.as_deref().unwrap_or("Items"));
        if let Some(state) = &self.multiple {
            root.with_text_value(format!("{} selected", state.group.explicit_keys().len()))
                .live(LivePoliteness::Polite)
        } else {
            root
        }
    }
    pub(super) fn refresh_selection(&mut self, items: &[ListRowItem]) {
        let chosen = self.selected.map(|i| &self.items[i].id);
        let retained = items
            .iter()
            .position(|r| !r.disabled && Some(&r.id) == chosen);
        let initial = || items.iter().position(|r| r.selected && !r.disabled);
        if let Some(state) = &mut self.multiple {
            self.selection_changed |= state.sync(items);
            self.selected =
                retained.or_else(|| items.iter().position(|r| state.group.is_explicit(&r.id)));
            if state.group.explicit_keys().is_empty() {
                if let Some(i) = initial() {
                    self.selection_changed |= state.choose(&items[i].id, Modifiers::default());
                    self.selected = Some(i);
                }
            }
        } else {
            self.selected = retained.or_else(initial);
            self.selection_changed |= self.selected.map(|i| &items[i].id) != chosen;
        }
    }
    pub(super) fn choose(&mut self, i: usize, modifiers: Modifiers) {
        self.selection_changed |= match &mut self.multiple {
            Some(state) => state.choose(&self.items[i].id, modifiers),
            None => self.selected != Some(i),
        };
        self.selected = Some(i);
    }
    pub(super) fn choose_one(&mut self, i: usize) {
        if let Some(state) = &mut self.multiple {
            state.tapping = false;
        }
        self.choose(i, Modifiers::default());
    }
    pub(super) fn move_cursor(&mut self, i: usize) {
        if let Some(state) = &mut self.multiple {
            state.group.set_focus(&self.items[i].id);
            self.selected = Some(i);
        } else {
            self.choose_one(i);
        }
    }
    pub(super) fn click(&mut self, i: usize, mut modifiers: Modifiers) {
        if let Some(state) = &self.multiple {
            if state.tapping {
                modifiers = Modifiers {
                    ctrl: true,
                    meta: true,
                    ..Default::default()
                };
            }
            if modifiers.primary() || modifiers.shift {
                self.choose(i, modifiers);
                if let Some(state) = &mut self.multiple {
                    state.tapping &= !state.group.explicit_keys().is_empty();
                }
                return;
            }
        }
        self.choose_one(i);
        self.activated = true;
    }
    pub(super) fn hold(&mut self, pos: Point, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if self.multiple.is_none() || !ctx.compact {
            return None;
        }
        let i = self.rows.hit(pos, &|i| !self.items[i].disabled)?;
        if !self.body(i, ctx).contains_half_open(pos) {
            return None;
        }
        self.rows.forget();
        self.accessories.reset();
        if !self.multiple.as_ref()?.tapping {
            self.choose_one(i);
            self.multiple.as_mut()?.tapping = true;
        }
        Some(EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
    pub(super) fn selection_key(&mut self, key: Key, m: Modifiers) -> bool {
        if self.multiple.is_none() {
            return false;
        }
        match key {
            Key::Character(' ') if m.primary() && !m.alt => {
                let Some(i) = self.cursor() else {
                    return false;
                };
                self.choose(i, Modifiers { shift: false, ..m });
                self.rows.reveal(i);
                true
            }
            // Control with Command is for the application, as to archive a mail.
            Key::Character('a' | 'A') if m.primary() && !m.alt && !(m.ctrl && m.meta) => {
                let Some(first) = self.items.iter().position(|r| !r.disabled) else {
                    return false;
                };
                let Some(last) = self.items.iter().rposition(|r| !r.disabled) else {
                    return false;
                };
                let cursor = self.selected.unwrap_or(first);
                if let Some(state) = &mut self.multiple {
                    let before = state.group.explicit_keys().len();
                    state
                        .group
                        .select(&self.items[first].id, Modifiers::default());
                    state.group.select(
                        &self.items[last].id,
                        Modifiers {
                            shift: true,
                            ..Default::default()
                        },
                    );
                    state.group.set_focus(&self.items[cursor].id);
                    self.selection_changed |= before != state.group.explicit_keys().len();
                }
                self.selected = Some(cursor);
                true
            }
            Key::Escape if self.show_checks() => {
                if let Some(i) = self.selected_index() {
                    self.choose_one(i);
                    self.rows.reveal(i);
                }
                true
            }
            _ => false,
        }
    }
}
