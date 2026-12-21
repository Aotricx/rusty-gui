//! A sectioned, reorderable queue of pending messages or todos.
use super::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, Event, EventResponse, IconName, Key, MouseButton, Point, Rect, Semantics, UiContext,
};

/// One queued message or todo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    /// Stable application identifier.
    pub id: String,
    /// Single-line summary.
    pub text: String,
    /// Optional trailing detail such as a timestamp.
    pub detail: Option<String>,
}

impl QueueItem {
    /// Creates an item.
    #[must_use]
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            detail: None,
        }
    }
    /// Adds a muted trailing detail.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// A titled group of queue items. Items reorder within their section.
#[derive(Clone, Debug, Default)]
pub struct QueueSection {
    /// Heading; empty for an untitled section.
    pub title: String,
    /// Items in order.
    pub items: Vec<QueueItem>,
}

impl QueueSection {
    /// Creates a section.
    #[must_use]
    pub fn new(title: impl Into<String>, items: Vec<QueueItem>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
}

/// A completed reorder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueMove {
    /// Identifier of the moved item.
    pub id: String,
    /// Section index.
    pub section: usize,
    /// Original index in the section.
    pub from: usize,
    /// Final index in the section.
    pub to: usize,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    section: usize,
    from: usize,
    to: usize,
}

const ROW: u64 = 0;
const EDIT: u64 = 1;
const REMOVE: u64 = 2;
const HEADING: u64 = 3;

fn key(section: usize, item: usize, kind: u64) -> u64 {
    ((section as u64 + 1) << 32) | ((item as u64 + 1) << 8) | kind
}
fn decode(key: u64) -> Option<(usize, usize, u64)> {
    let section = (key >> 32).checked_sub(1)? as usize;
    let item = ((key >> 8) & 0x00FF_FFFF).checked_sub(1)? as usize;
    Some((section, item, key & 0xFF))
}

/// Queued work with keyboard (Alt+Up/Down, Delete, Enter) and pointer-drag reordering.
#[derive(Debug)]
pub struct Queue {
    shell: Shell,
    sections: Vec<QueueSection>,
    drag: Option<Drag>,
    empty: String,
    reordered: Option<QueueMove>,
    edit: Option<String>,
    removed: Option<String>,
}

impl Queue {
    /// Creates a queue from sections.
    #[must_use]
    pub fn new(sections: Vec<QueueSection>) -> Self {
        Self {
            shell: Shell::new(),
            sections,
            drag: None,
            empty: "Nothing queued".into(),
            reordered: None,
            edit: None,
            removed: None,
        }
    }
    /// Creates a queue with one untitled section.
    #[must_use]
    pub fn from_items(items: Vec<QueueItem>) -> Self {
        Self::new(vec![QueueSection::new("", items)])
    }
    /// Replaces the empty-state wording.
    #[must_use]
    pub fn with_empty_text(mut self, text: impl Into<String>) -> Self {
        self.empty = text.into();
        self
    }
    /// Sections in their current order.
    #[must_use]
    pub fn sections(&self) -> &[QueueSection] {
        &self.sections
    }
    /// Total number of queued items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }
    /// Whether nothing is queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Appends an item to a section.
    pub fn push_item(&mut self, section: usize, item: QueueItem) {
        if let Some(s) = self.sections.get_mut(section) {
            s.items.push(item);
        }
    }
    /// Row hit rectangle after layout.
    #[must_use]
    pub fn row_rect(&self, section: usize, item: usize) -> Option<Rect> {
        self.shell.nav.stop(key(section, item, ROW)).map(|s| s.rect)
    }
    /// Edit button rectangle after layout.
    #[must_use]
    pub fn edit_rect(&self, section: usize, item: usize) -> Option<Rect> {
        self.shell
            .nav
            .stop(key(section, item, EDIT))
            .map(|s| s.rect)
    }
    /// Remove button rectangle after layout.
    #[must_use]
    pub fn remove_rect(&self, section: usize, item: usize) -> Option<Rect> {
        self.shell
            .nav
            .stop(key(section, item, REMOVE))
            .map(|s| s.rect)
    }
    /// Consumes the latest reorder.
    pub fn take_reordered(&mut self) -> Option<QueueMove> {
        self.reordered.take()
    }
    /// Consumes the id of an item the user asked to edit.
    pub fn take_edit_requested(&mut self) -> Option<String> {
        self.edit.take()
    }
    /// Consumes the id of an item the user removed.
    pub fn take_removed(&mut self) -> Option<String> {
        self.removed.take()
    }
    /// Moves an item within its section by `delta` rows; focus follows the item.
    pub fn move_item(&mut self, section: usize, from: usize, delta: isize) -> bool {
        // The rows a drag was measured against are about to change.
        self.drag = None;
        let Some(sec) = self.sections.get(section) else {
            return false;
        };
        let to = from as isize + delta;
        if from >= sec.items.len() || to < 0 || to as usize >= sec.items.len() {
            return false;
        }
        self.apply_move(section, from, to as usize);
        true
    }
    fn apply_move(&mut self, section: usize, from: usize, to: usize) {
        if from == to {
            return;
        }
        let Some(sec) = self.sections.get_mut(section) else {
            return;
        };
        if from >= sec.items.len() || to >= sec.items.len() {
            return;
        }
        let item = sec.items.remove(from);
        let id = item.id.clone();
        sec.items.insert(to, item);
        self.reordered = Some(QueueMove {
            id,
            section,
            from,
            to,
        });
        self.shell.nav.focus_on(key(section, to, ROW));
    }
    fn remove(&mut self, section: usize, item: usize) {
        self.drag = None;
        let Some(sec) = self.sections.get_mut(section) else {
            return;
        };
        if item >= sec.items.len() {
            return;
        }
        self.removed = Some(sec.items.remove(item).id);
        if sec.items.is_empty() {
            self.shell.nav.focus = None;
        } else {
            let next = item.min(sec.items.len() - 1);
            self.shell.nav.focus_on(key(section, next, ROW));
        }
    }
    fn row_at(&self, pos: Point) -> Option<(usize, usize, u64)> {
        self.shell
            .nav
            .stops()
            .iter()
            .rev()
            .find(|s| !s.passive_hit() && s.rect.contains_half_open(pos))
            .and_then(|s| decode(s.key))
    }
    fn drop_target(&self, section: usize, y: f32) -> usize {
        let rows: Vec<Rect> = (0..self.sections[section].items.len())
            .filter_map(|i| self.row_rect(section, i))
            .collect();
        rows.iter()
            .position(|r| y < r.bottom())
            .unwrap_or(rows.len().saturating_sub(1))
    }
}

impl Model for Queue {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let mut y = o.y + m.pad;
        if self.is_empty() {
            d.text(Rect::new(ix, y, iw, m.row), &self.empty, m.copy, p.muted);
            y += m.row;
        }
        for (si, sec) in self.sections.iter().enumerate() {
            if !sec.title.is_empty() {
                let h = t.control_heights.xs;
                let row = Rect::new(ix, y, iw, h);
                d.stop(
                    Stop::new(
                        key(si, 0, HEADING),
                        row,
                        format!("{}, {} items", sec.title, sec.items.len()),
                    )
                    .passive(AccessRole::Heading(3)),
                );
                let count = sec.items.len().to_string();
                let cw = text_width(&count, m.label);
                d.text(
                    Rect::new(ix + s.s2, y, (iw - cw - s.s4).max(0.), h),
                    &sec.title,
                    m.label,
                    p.muted,
                );
                d.text(
                    Rect::new(row.right() - s.s2 - cw, y, cw, h),
                    &count,
                    m.label,
                    p.muted,
                );
                y += h + m.gap;
            }
            let n = sec.items.len();
            let mut tops = Vec::with_capacity(n);
            for (i, item) in sec.items.iter().enumerate() {
                let row = Rect::new(ix, y, iw, m.row);
                tops.push(y);
                if self
                    .drag
                    .is_some_and(|dr| dr.section == si && dr.from == i && dr.to != i)
                {
                    d.rect(row, t.radii.md, Some(p.press), None);
                }
                d.stop(
                    Stop::new(
                        key(si, i, ROW),
                        row,
                        format!("{}, {} of {}", item.text, i + 1, n),
                    )
                    .chrome(Chrome::Row)
                    .role(AccessRole::ListItem)
                    .arrow()
                    .shortcut("Alt+Up/Down reorder, Delete remove"),
                );
                d.icon(
                    Rect::new(row.x + s.s2, row.center().y - m.icon * 0.5, m.icon, m.icon),
                    IconName::Menu,
                    p.muted,
                );
                let remove = Rect::new(row.right() - m.row, row.y, m.row, m.row);
                // Touch targets keep their distance.
                let between = if ctx.compact { s.touch_gap } else { 0. };
                let edit = Rect::new(remove.x - between - m.row, row.y, m.row, m.row);
                d.stop(
                    Stop::new(key(si, i, EDIT), edit, format!("Edit {}", item.text))
                        .chrome(Chrome::Icon(IconName::Edit)),
                );
                d.stop(
                    Stop::new(key(si, i, REMOVE), remove, format!("Remove {}", item.text))
                        .chrome(Chrome::Icon(IconName::Trash)),
                );
                let tx = row.x + s.s2 + m.icon + s.s2;
                let mut tw = (edit.x - tx - s.s1).max(0.);
                if let Some(detail) = &item.detail {
                    let dw = text_width(detail, m.label).min(tw * 0.4);
                    d.text(
                        Rect::new(edit.x - s.s2 - dw, y, dw, m.row),
                        detail,
                        m.label,
                        p.muted,
                    );
                    tw = (tw - dw - s.s2).max(0.);
                }
                d.text(Rect::new(tx, y, tw, m.row), &item.text, m.copy, p.text);
                y += m.row + m.gap;
            }
            if let Some(dr) = self.drag.filter(|dr| dr.section == si && dr.from != dr.to) {
                if let Some(&top) = tops.get(dr.to) {
                    let line = if dr.from < dr.to {
                        top + m.row + m.gap * 0.5
                    } else {
                        top - m.gap * 0.5
                    };
                    d.rect(
                        Rect::new(
                            ix + s.s1,
                            line - t.focus_width * 0.5,
                            iw - s.s2,
                            t.focus_width,
                        ),
                        t.radii.pill,
                        Some(p.accent_ink),
                        None,
                    );
                }
            }
        }
        y += m.pad - m.gap;
        d.height = (y - o.y).max(m.row);
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::List).named(format!("Queue, {} items", self.len()))
    }
    fn node_name(&self) -> &'static str {
        "Queue"
    }
    fn activate(&mut self, k: u64, _ctx: &UiContext<'_>) -> EventResponse {
        let Some((si, i, kind)) = decode(k) else {
            return EventResponse::IGNORED;
        };
        match kind {
            EDIT => {
                self.edit = self
                    .sections
                    .get(si)
                    .and_then(|s| s.items.get(i))
                    .map(|x| x.id.clone());
            }
            REMOVE => self.remove(si, i),
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        match e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.drag = self.row_at(*pos).and_then(|(section, from, kind)| {
                    (kind == ROW).then_some(Drag {
                        section,
                        from,
                        to: from,
                    })
                });
                None
            }
            Event::PointerMove(pos) => {
                let dr = self.drag?;
                let to = self.drop_target(dr.section, pos.y);
                self.drag = Some(Drag { to, ..dr });
                Some(EventResponse::HANDLED_REPAINT)
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } => {
                let dr = self.drag.take()?;
                if dr.from == dr.to {
                    return None;
                }
                self.shell.nav.pressed = None;
                self.apply_move(dr.section, dr.from, dr.to);
                Some(EventResponse::HANDLED_REPAINT)
            }
            Event::FocusLost => {
                self.drag = None;
                None
            }
            Event::KeyDown {
                key: k, modifiers, ..
            } if ctx.is_focused(self.shell.id) => {
                if *k == Key::Escape && self.drag.take().is_some() {
                    return Some(EventResponse::HANDLED_REPAINT);
                }
                let focus = self.shell.nav.focus_key(ctx, self.shell.id)?;
                let (si, i, kind) = decode(focus)?;
                if kind != ROW {
                    return None;
                }
                let handled = match k {
                    Key::ArrowUp if modifiers.alt => self.move_item(si, i, -1),
                    Key::ArrowDown if modifiers.alt => self.move_item(si, i, 1),
                    Key::Delete | Key::Backspace => {
                        self.remove(si, i);
                        true
                    }
                    Key::Enter => {
                        self.edit = self.sections.get(si)?.items.get(i).map(|x| x.id.clone());
                        true
                    }
                    _ => false,
                };
                handled.then_some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
}
model_widget!(Queue);
