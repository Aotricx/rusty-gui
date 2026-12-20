//! Grouped agent threads with independent keyboard focus and open-thread state.
use super::{
    ActivityState, IconName,
    activity::draw_status,
    agent::kit::{RowList, chevron, focus_ring, panel, row_focus},
    draw_icon, label, line_label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Color, Constraints, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Rect, Semantics, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, font,
};

/// One conversation. IDs must be unique across the sidebar.
#[derive(Debug, Clone)]
pub struct ThreadEntry {
    /// Application conversation identifier.
    pub id: String,
    /// Short human-readable task.
    pub title: String,
    /// Current agent lifecycle stage.
    pub state: ActivityState,
    /// Number of files changed by this conversation.
    pub files: usize,
    /// Whether a new result has arrived since the conversation was opened.
    pub unread: bool,
}

impl ThreadEntry {
    /// Creates a read conversation without changes.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, state: ActivityState) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            state,
            files: 0,
            unread: false,
        }
    }
    /// Sets the changed-file count.
    #[must_use]
    pub fn with_files(mut self, files: usize) -> Self {
        self.files = files;
        self
    }
    /// Marks a result as unread.
    #[must_use]
    pub fn with_unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }
    fn file_label(&self) -> String {
        match self.files {
            0 => String::new(),
            1 => "1 file".into(),
            n => format!("{n} files"),
        }
    }
}

/// One named project or task group.
#[derive(Debug, Clone)]
pub struct ThreadGroup {
    id: String,
    name: String,
    entries: Vec<ThreadEntry>,
    open: bool,
}
impl ThreadGroup {
    /// Creates an expanded group. Use a stable unique group ID for toggle events.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, entries: Vec<ThreadEntry>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            entries,
            open: true,
        }
    }
    /// Sets the initial disclosure state.
    #[must_use]
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.open = expanded;
        self
    }
    fn summary(&self) -> String {
        if !self.open {
            for state in [
                ActivityState::NeedsInput,
                ActivityState::Failed,
                ActivityState::Working,
                ActivityState::Queued,
            ] {
                if self.entries.iter().any(|e| e.state == state) {
                    return state.label().into();
                }
            }
        }
        let unread = self.entries.iter().filter(|e| e.unread).count();
        if unread > 0 {
            return format!("{unread} unread");
        }
        match self.entries.len() {
            1 => "1 thread".into(),
            n => format!("{n} threads"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Row {
    group: usize,
    entry: Option<usize>,
    id: WidgetId,
}

/// A scrollable, single-tab-stop project tree. Arrow keys move focus, Left/Right
/// navigate groups, Enter or Space opens a thread or toggles a group. Folding
/// keeps the current conversation visible until a different one opens.
#[derive(Debug)]
pub struct ThreadSidebar {
    id: WidgetId,
    groups: Vec<ThreadGroup>,
    rows: Vec<Row>,
    selected: Option<String>,
    cursor: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    disabled: bool,
    opened: Option<String>,
    toggled: Option<(String, bool)>,
    bounds: Rect,
    list: RowList,
    reveal: bool,
}

impl ThreadSidebar {
    /// Builds the sidebar in project order.
    #[must_use]
    pub fn new(groups: Vec<ThreadGroup>) -> Self {
        let mut w = Self {
            id: WidgetId::next(),
            groups,
            rows: Vec::new(),
            selected: None,
            cursor: 0,
            hover: None,
            pressed: None,
            disabled: false,
            opened: None,
            toggled: None,
            bounds: Rect::ZERO,
            list: RowList::default(),
            reveal: true,
        };
        w.rebuild();
        w
    }
    /// Opens an initial conversation without emitting an event.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        self.select(id);
        self
    }
    /// Selects an existing thread and marks it read. Returns false for an unknown ID.
    pub fn select(&mut self, id: &str) -> bool {
        let Some(entry) = self
            .groups
            .iter_mut()
            .flat_map(|g| &mut g.entries)
            .find(|e| e.id == id)
        else {
            return false;
        };
        entry.unread = false;
        self.selected = Some(entry.id.clone());
        self.rebuild();
        self.cursor = self.rows.iter().position(|r| self.active(*r)).unwrap_or(0);
        self.reveal = true;
        true
    }
    /// Refreshes one thread by ID without resetting the user's scroll or disclosure choices.
    pub fn update(&mut self, mut entry: ThreadEntry) -> bool {
        let Some(old) = self
            .groups
            .iter_mut()
            .flat_map(|g| &mut g.entries)
            .find(|e| e.id == entry.id)
        else {
            return false;
        };
        if self.selected.as_ref() == Some(&entry.id) {
            entry.unread = false;
        }
        *old = entry;
        true
    }
    /// Returns the currently open conversation ID.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// Takes the latest conversation ID activated by the user.
    pub fn take_opened(&mut self) -> Option<String> {
        self.opened.take()
    }
    /// Takes the latest changed group ID and its expanded state.
    pub fn take_toggled(&mut self) -> Option<(String, bool)> {
        self.toggled.take()
    }
    /// Disables activation, cancelling an in-progress click.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.hover = None;
        self.pressed = None;
    }
    fn rebuild(&mut self) {
        let keep = self.rows.get(self.cursor).map(|r| r.id);
        self.rows.clear();
        let mut next = 0;
        for (group, g) in self.groups.iter().enumerate() {
            self.rows.push(Row {
                group,
                entry: None,
                id: self.id.derived(next),
            });
            next += 1;
            for (i, e) in g.entries.iter().enumerate() {
                if g.open || self.selected.as_ref() == Some(&e.id) {
                    self.rows.push(Row {
                        group,
                        entry: Some(i),
                        id: self.id.derived(next),
                    });
                }
                next += 1;
            }
        }
        self.cursor = self
            .rows
            .iter()
            .position(|r| Some(r.id) == keep)
            .unwrap_or(0);
        self.pressed = None;
        self.hover = None;
    }
    fn entry(&self, row: Row) -> Option<&ThreadEntry> {
        row.entry.map(|i| &self.groups[row.group].entries[i])
    }
    fn active(&self, row: Row) -> bool {
        self.entry(row)
            .is_some_and(|e| Some(&e.id) == self.selected.as_ref())
    }
    fn set_open(&mut self, group: usize, open: bool) {
        let g = &mut self.groups[group];
        if g.open != open {
            g.open = open;
            self.toggled = Some((g.id.clone(), open));
            self.rebuild();
        }
    }
    fn activate(&mut self) {
        let Some(row) = self.rows.get(self.cursor).copied() else {
            return;
        };
        if let Some(entry) = self.entry(row) {
            let id = entry.id.clone();
            self.select(&id);
            self.opened = Some(id);
        } else {
            self.set_open(row.group, !self.groups[row.group].open);
        }
    }
    fn navigate(&mut self, key: &Key) -> bool {
        let Some(row) = self.rows.get(self.cursor).copied() else {
            return false;
        };
        let last = self.rows.len() - 1;
        match key {
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = last,
            Key::ArrowDown => self.cursor = (self.cursor + 1).min(last),
            Key::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            Key::ArrowLeft if row.entry.is_some() => {
                self.cursor = self.rows[..self.cursor]
                    .iter()
                    .rposition(|r| r.entry.is_none())
                    .unwrap_or(0);
            }
            Key::ArrowLeft => self.set_open(row.group, false),
            Key::ArrowRight if row.entry.is_none() => {
                let g = &self.groups[row.group];
                if !g.open {
                    self.set_open(row.group, true);
                } else if !g.entries.is_empty() {
                    self.cursor += 1;
                }
            }
            Key::Enter | Key::Character(' ') => self.activate(),
            _ => return false,
        }
        self.hover = None;
        self.pressed = None;
        true
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        }
    }
    fn stacked(width: f32, t: &Theme) -> bool {
        width < t.type_scale.copy * 32.
    }
    fn height(width: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        if Self::stacked(width, t) {
            let lines = font::line_height(t.type_scale.copy)
                + t.spacing.s1
                + font::line_height(t.type_scale.meta);
            ctx.control_height().max(lines.ceil() + t.spacing.s2 * 2.)
        } else {
            ctx.control_height()
        }
    }
    fn fill(&self, i: usize, t: &Theme) -> Color {
        let p = t.palette;
        if self.hover == Some(i) && self.pressed == Some(i) {
            p.press
        } else if self.hover == Some(i) {
            p.hover
        } else if self.active(self.rows[i]) {
            p.selected
        } else {
            p.surface
        }
    }
    fn describe(&self, row: Row) -> String {
        let g = &self.groups[row.group];
        match self.entry(row) {
            None => format!("{}, {}", g.name, g.summary()),
            Some(e) => {
                let mut name = format!("{}, {}, {}", g.name, e.title, e.state.label());
                if e.files > 0 {
                    name.push_str(&format!(", {} changed", e.file_label()))
                }
                if e.unread {
                    name.push_str(", Unread")
                }
                name
            }
        }
    }
    fn draw_row(&self, c: &mut Canvas<'_>, i: usize, r: Rect, ctx: &UiContext<'_>) {
        let row = self.rows[i];
        let t = ctx.theme;
        let p = t.palette;
        let s = t.spacing;
        let ty = t.type_scale;
        let bg = self.fill(i, t);
        let muted = if p.muted.contrast_ratio(bg) >= 4.5 {
            p.muted
        } else {
            p.text
        };
        let ink = if self.disabled { muted } else { p.text };
        let corners = crate::CornerRadii::all(t.radii.lg).inner(s.s1);
        if bg != p.surface {
            c.fill_rounded_rect(r, corners, bg)
        }
        if self.cursor == i && ctx.is_focus_visible(self.id) && !self.disabled {
            row_focus(c, r, corners, t)
        }
        let center = r.center().y;
        let right = r.right() - s.s3;
        let meta_width = |text: &str| {
            font::measure_text(text, ty.meta, FontWeight::Medium)
                .width
                .ceil()
        };
        let icon = |x| Rect::new(x, center - s.s4 * 0.5, s.s4, s.s4);
        let Some(e) = self.entry(row) else {
            let g = &self.groups[row.group];
            if i > 0 {
                c.fill_rect(
                    Rect::new(
                        r.x + s.s2,
                        r.y - self.list.gap * 0.5,
                        r.width - 2. * s.s2,
                        t.border_width(),
                    ),
                    p.border_subtle,
                );
            }
            let summary = g.summary();
            let disclosure = icon(r.x + s.s2);
            chevron(c, disclosure.center(), g.open, muted, t);
            let folder = icon(disclosure.right() + s.s1);
            draw_icon(c, folder, IconName::Folder, t.input_border_width(), muted);
            let x = folder.right() + s.s2;
            let w = meta_width(&summary).min((right - x).max(0.) * 0.5);
            line_label(
                c,
                Rect::new(x, r.y, right - w - s.s3 - x, r.height),
                &g.name,
                ty.copy,
                FontWeight::SemiBold,
                ink,
                false,
            );
            label(
                c,
                Rect::new(right - w, r.y, w, r.height),
                &summary,
                ty.meta,
                muted,
                false,
            );
            return;
        };
        if self.active(row) {
            let mark = Rect::new(r.x + s.s1, center - s.s2, t.focus_width, s.s4);
            c.fill_rounded_rect(mark, crate::CornerRadii::all(t.radii.pill), p.accent_ink);
        }
        let glyph = icon(r.x + s.s2 + s.s4 + s.s1);
        draw_status(c, glyph.center(), e.state, false, t);
        let x = glyph.right() + s.s2;
        let files = e.file_label();
        let status = e.state.label();
        let mut title = Rect::new(x, r.y, right - x, r.height);
        let mut details = title;
        if Self::stacked(self.bounds.width, t) {
            title.height = font::line_height(ty.copy);
            details.height = font::line_height(ty.meta);
            title.y = center - (title.height + details.height + s.s1) * 0.5;
            details.y = title.bottom() + s.s1;
        } else {
            details.x = right - meta_width("Needs input") - s.s5 - meta_width("9999 files");
            details.width = right - details.x;
            title.width = details.x - s.s4 - x;
        }
        let status_w = meta_width(status).min(details.width);
        label(
            c,
            Rect::new(details.x, details.y, status_w, details.height),
            status,
            ty.meta,
            muted,
            false,
        );
        if e.files > 0 {
            let w = meta_width(&files).min(details.width - status_w - s.s2);
            label(
                c,
                Rect::new(right - w, details.y, w, details.height),
                &files,
                ty.meta,
                muted,
                false,
            );
        }
        if e.unread {
            let w = meta_width("New") + 2. * s.s1_5;
            if title.width > w + s.s5 {
                title.width -= w + s.s2;
                let text_w = font::measure_text(&e.title, ty.copy, FontWeight::SemiBold).width;
                let h = font::line_height(ty.meta) + s.s0_5;
                let badge = Rect::new(
                    title.x + text_w.min(title.width) + s.s2,
                    title.center().y - h * 0.5,
                    w,
                    h,
                );
                let corners = crate::CornerRadii::all(t.radii.pill);
                c.fill_rounded_rect(badge, corners, p.surface_sunken);
                c.stroke_rounded_rect(badge, corners, t.border_width(), p.border);
                label(c, badge, "New", ty.meta, p.text, true);
            }
        }
        let weight = if e.unread || self.active(row) {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        line_label(c, title, &e.title, ty.copy, weight, ink, false);
    }
}

impl Widget for ThreadSidebar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = c
            .max_width
            .min(ctx.theme.type_scale.copy * 32.)
            .max(c.min_width);
        let h = Self::height(width, ctx);
        c.constrain(Size::new(
            width,
            RowList::height(self.rows.len().max(1), h, Self::gap(ctx)) + 2. * ctx.theme.spacing.s1,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        self.list.bounds = r.inset(Insets::all(t.spacing.s1));
        self.list.gap = Self::gap(ctx);
        let h = Self::height(r.width, ctx);
        let count = self.rows.len();
        if self.reveal {
            self.list.reveal(self.cursor, count, h);
            self.reveal = false;
        }
        self.list.clamp(count, h);
        let mut root = LayoutNode::new(self.id, "ThreadSidebar", WidgetRole::Control, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_semantics(
                Semantics::new(AccessRole::Tree)
                    .named("Project threads")
                    .disabled(self.disabled),
            )
            .with_contrast(t.palette.text, t.palette.surface, false);
        for i in self.list.range(count, h) {
            let row = self.rows[i];
            let name = self.describe(row);
            let mut sem = Semantics::new(AccessRole::TreeItem)
                .named(&name)
                .disabled(self.disabled)
                .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press]);
            if row.entry.is_none() {
                sem = sem.expanded(self.groups[row.group].open).with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Press,
                    AccessActionKind::Collapse,
                    AccessActionKind::Expand,
                ]);
            } else {
                sem = sem.selected(self.active(row));
            }
            root.children.push(
                LayoutNode::new(row.id, name, WidgetRole::Control, self.list.row(i, h))
                    .with_semantics(sem)
                    .with_contrast(t.palette.text, self.fill(i, t), false),
            );
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let h = Self::height(self.bounds.width, ctx);
        if !self.disabled {
            focus_ring(c, self.bounds, t.radii.lg, ctx, self.id)
        }
        panel(c, self.bounds, t);
        c.push_clip(self.list.bounds);
        if self.rows.is_empty() {
            label(
                c,
                self.list.bounds,
                "No threads",
                t.type_scale.copy,
                t.palette.muted,
                true,
            );
        }
        for i in self.list.range(self.rows.len(), h) {
            self.draw_row(c, i, self.list.row(i, h), ctx);
        }
        c.pop_clip();
        self.list.thumb(c, self.rows.len(), h, t);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let h = Self::height(self.bounds.width, ctx);
        let count = self.rows.len();
        let old = self.hover;
        match event {
            Event::PointerMove(pos) => self.hover = self.list.hit(*pos, count, h),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.list.hit(*pos, count, h);
                self.pressed = self.hover;
                if let Some(i) = self.hover {
                    self.cursor = i;
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.list.hit(*pos, count, h);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        self.cursor = i;
                        self.activate();
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.list.bounds.contains_half_open(*pos) => {
                if self.list.scroll_by(*delta_y, count, h) {
                    self.pressed = None;
                    self.hover = self.list.hit(*pos, count, h);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::FocusLost => {
                self.hover = None;
                self.pressed = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && self.navigate(key) => {
                self.list.reveal(self.cursor, self.rows.len(), h);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: old != self.hover,
            ..EventResponse::IGNORED
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let Some(i) = self.rows.iter().position(|r| r.id == target) else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        let row = self.rows[i];
        match action {
            AccessAction::Focus => self.cursor = i,
            AccessAction::Press => {
                self.cursor = i;
                self.activate();
            }
            AccessAction::Expand | AccessAction::Collapse if row.entry.is_none() => {
                self.cursor = i;
                self.set_open(row.group, *action == AccessAction::Expand);
            }
            _ => return EventResponse::IGNORED,
        }
        self.reveal = true;
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
