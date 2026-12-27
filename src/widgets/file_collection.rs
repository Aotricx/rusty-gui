//! Virtualized grid and list views for a host-managed file browser.
//! The host supplies already sorted items. Use [FileCollection::take_opened]
//! to navigate folders or open a file without giving the widget filesystem access.
use super::{
    ContentFit,
    agent::{
        file_tree::{draw_explorer_icon, short_name},
        kit::RowList,
    },
    card::child_ctx,
    label, line_label,
    textbox::TextField,
    type_ahead::TypeAhead,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Color, Constraints,
    CornerRadii, DragTarget, Event, EventResponse, FontWeight, GroupRow, GroupSelection, Insets,
    Key, LayoutNode, LivePoliteness, Modifiers, MouseButton, Point, Rect, Semantics, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, clipboard::SystemClipboard, font, scene::ImageData,
};
use std::{collections::HashMap, ops::Range, sync::Arc};

/// Presentation style of a [FileCollection].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FileLayout {
    /// A wrapping grid of file icons or images.
    #[default]
    Grid,
    /// Rows with a sticky header and aligned metadata.
    List,
}

/// One file or folder. Text is supplied in the host's local format.
#[derive(Clone, Debug)]
pub struct FileItem {
    /// Full file or folder name, including extension.
    pub name: String,
    /// Whether the item represents a folder.
    pub folder: bool,
    /// Human-readable size or child count.
    pub detail: String,
    /// Modification date or relative time.
    pub modified: String,
    /// Optional decoded preview. Empty images fall back to the file icon.
    pub thumbnail: Option<Arc<ImageData>>,
}

/// Geometry shared by the sticky header and each list row.
struct Columns {
    name: Rect,
    modified: Option<Rect>,
    size: Rect,
}
impl Columns {
    fn new(row: Rect, t: &Theme) -> Self {
        let s = t.spacing;
        let inner = row.inset(Insets::symmetric(s.s2, 0.));
        let size_w = (s.s8 * 3.).min(inner.width * 0.29);
        let size = Rect::new(inner.right() - size_w, row.y, size_w, row.height);
        let modified = (inner.width >= s.s8 * 13.).then(|| {
            let w = (inner.width * 0.28).min(s.s8 * 6.);
            Rect::new(size.x - s.s3 - w, row.y, w, row.height)
        });
        let end = modified.unwrap_or(size).x - s.s3;
        Self {
            name: Rect::new(inner.x, row.y, (end - inner.x).max(0.), row.height),
            modified,
            size,
        }
    }
}

/// A hit in a file collection, suitable for anchoring a menu or starting a drag.
/// Keep the key across refreshes and ask for fresh bounds after a scroll.
#[derive(Debug, Clone, PartialEq)]
pub struct FileTarget {
    /// Index in the current order.
    pub index: usize,
    /// Opaque application identity, absent for indexed collections.
    pub key: Option<String>,
    /// The portion inside the viewport, in window coordinates.
    pub bounds: Rect,
    /// Whether this target is a folder.
    pub folder: bool,
}

/// File browser surface with optional multiple selection. The default is an icon grid.
/// Click to select, double-click to open. One tap opens on
/// touch. Arrow keys navigate, Home and End jump, Enter or Space opens, and typing
/// the beginning of a name goes to it.
pub struct FileCollection {
    id: WidgetId,
    items: Vec<FileItem>,
    keys: Vec<(String, WidgetId)>,
    context: Option<FileTarget>,
    secondary: Option<Point>,
    layout: FileLayout,
    bounds: Rect,
    list: RowList,
    cols: usize,
    height: f32,
    // The cursor can move independently of the chosen set.
    selected: Option<usize>,
    multiple: Option<Box<GroupSelection<WidgetId>>>,
    choosing: bool,
    changed: bool,
    rename: Option<Box<TextField<false, SystemClipboard>>>,
    renamed: Option<(String, String)>,
    hover: Option<usize>,
    pressed: Option<usize>,
    opened: Option<usize>,
    typed: TypeAhead,
    /// Where the scroll bar is held, from the top of its thumb.
    pulled: Option<f32>,
    reveal: bool,
    disabled: bool,
    tab_entry: bool,
}
impl FileCollection {
    /// Starts at the top with no selection.
    #[must_use]
    pub fn new(items: Vec<FileItem>) -> Self {
        Self {
            id: WidgetId::next(),
            items,
            keys: vec![],
            context: None,
            secondary: None,
            layout: FileLayout::Grid,
            bounds: Rect::ZERO,
            list: RowList::default(),
            cols: 1,
            height: 0.,
            selected: None,
            multiple: None,
            choosing: false,
            changed: false,
            rename: None,
            renamed: None,
            hover: None,
            pressed: None,
            opened: None,
            typed: TypeAhead::default(),
            pulled: None,
            reveal: false,
            disabled: false,
            tab_entry: false,
        }
    }
    /// Enables ranges and separate choices with Shift and Cmd/Ctrl. On a
    /// phone, hold an item to start choosing, then tap to toggle.
    #[must_use]
    pub fn with_multiple(mut self, enabled: bool) -> Self {
        if enabled && self.multiple.is_none() {
            self.multiple = Some(Box::default());
            self.sync_choices();
            if let Some(i) = self.selected {
                let id = self.item_id(i);
                if let Some(group) = &mut self.multiple {
                    group.select(&id, Modifiers::default());
                }
            }
        } else if !enabled {
            self.changed |= self.count() > 1;
            self.selected = self.selected();
            self.multiple = None;
            self.choosing = false;
        }
        self
    }
    // The same stable identity is used for selection and assistive actions.
    fn sync_choices(&mut self) {
        if let Some(group) = &mut self.multiple {
            let keys = &self.keys;
            let removed = group.sync((0..self.items.len()).map(|i| {
                GroupRow::leaf(
                    keys.get(i)
                        .map_or_else(|| self.id.derived(i as u32), |(_, id)| *id),
                )
            }));
            self.changed |= removed != 0;
            if removed != 0 && group.explicit_keys().is_empty() {
                self.choosing = false;
            }
        }
    }
    /// Chosen keys in display order, including offscreen items. Indexed
    /// collections have no application keys.
    #[must_use]
    pub fn selected_keys(&self) -> Vec<&str> {
        if let Some(group) = &self.multiple {
            self.keys
                .iter()
                .filter(|(_, id)| group.is_explicit(id))
                .map(|(key, _)| key.as_str())
                .collect()
        } else {
            self.selected_key().into_iter().collect()
        }
    }
    /// Returns true once per change to the chosen set. Reordering alone is silent.
    pub fn take_selection_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Removes all choices and leaves selection mode.
    pub fn clear_selection(&mut self) {
        self.changed |= self.count() != 0;
        if let Some(group) = &mut self.multiple {
            group.clear();
        }
        self.selected = None;
        self.rename = None;
        self.choosing = false;
    }
    /// Whether selection marks are shown.
    #[must_use]
    pub fn is_choosing(&self) -> bool {
        self.choosing || self.count() > 1
    }
    /// Starts tap-to-toggle mode without a long press when multiple selection
    /// is enabled. Leaving it keeps at most one chosen item.
    pub fn set_choosing(&mut self, choosing: bool) {
        if choosing && self.multiple.is_some() {
            self.submit_rename();
            self.choosing = true;
        } else if !choosing && self.is_choosing() {
            self.select(self.selected());
        }
    }
    fn count(&self) -> usize {
        self.multiple
            .as_ref()
            .map_or(usize::from(self.selected.is_some()), |g| {
                g.explicit_keys().len()
            })
    }
    fn chosen(&self, i: usize) -> bool {
        self.multiple.as_ref().map_or_else(
            || self.selected == Some(i),
            |g| g.is_explicit(&self.item_id(i)),
        )
    }
    fn choose(&mut self, i: usize, modifiers: Modifiers) {
        let id = self.item_id(i);
        if let Some(group) = &mut self.multiple {
            let keys = group.explicit_keys();
            let old = (modifiers.shift && !modifiers.primary()).then(|| keys.clone());
            let len = keys.len();
            let replaced = !keys.contains(&id);
            group.select(&id, modifiers);
            self.changed |= old.map_or_else(
                || len != group.explicit_keys().len() || (!modifiers.shift && replaced),
                |before| before != *group.explicit_keys(),
            );
            self.choosing &= !group.explicit_keys().is_empty();
        } else {
            self.changed |= self.selected != Some(i);
        }
        self.selected = Some(i);
        self.reveal = true;
        self.reveal_selection();
    }
    fn toggle(&mut self, i: usize) {
        self.choose(
            i,
            Modifiers {
                ctrl: true,
                meta: true,
                ..Default::default()
            },
        );
    }
    fn move_cursor(&mut self, i: usize) {
        let id = self.item_id(i);
        if let Some(group) = &mut self.multiple {
            group.set_focus(&id);
        }
        self.selected = Some(i);
        self.reveal = true;
        self.reveal_selection();
    }
    fn select_all(&mut self) {
        let cursor = self.selected.unwrap_or(0);
        let first = self.item_id(0);
        let last = self.item_id(self.items.len() - 1);
        self.changed |= self.count() != self.items.len();
        if let Some(group) = &mut self.multiple {
            group.select(&first, Modifiers::default());
            group.select(
                &last,
                Modifiers {
                    shift: true,
                    ..Default::default()
                },
            );
        }
        self.move_cursor(cursor);
    }
    /// Replaces the visible directory, resetting selection, scroll and pending events.
    pub fn set_items(&mut self, items: Vec<FileItem>) {
        self.clear_selection();
        self.keys.clear();
        self.items = items;
        self.renamed = None;
        self.sync_choices();
        self.list.scroll = 0.;
        self.reset_input();
    }
    fn reset_input(&mut self) {
        self.context = None;
        self.secondary = None;
        self.hover = None;
        self.pressed = None;
        self.opened = None;
        self.pulled = None;
        self.typed.clear();
    }
    /// Refresh with unique, stable keys. Rename and reorder preserve selection
    /// and accessibility identity. The indexed APIs still use the new order.
    pub fn set_keyed<K: Into<String>>(&mut self, items: impl IntoIterator<Item = (K, FileItem)>) {
        let follow = self.reveal || self.selected.is_some_and(|i| self.visible().contains(&i));
        let selected = self
            .selected
            .and_then(|i| self.keys.get(i))
            .map(|(_, id)| *id);
        let mut old: HashMap<_, _> = self.keys.drain(..).collect();
        let (keys, files): (Vec<_>, Vec<FileItem>) = items
            .into_iter()
            .map(|(key, item)| {
                let key = key.into();
                let id = old.remove(&key).unwrap_or_else(WidgetId::next);
                ((key, id), item)
            })
            .unzip();
        self.reset_input();
        self.keys = keys;
        let cursor = selected.and_then(|id| self.keys.iter().position(|(_, k)| *k == id));
        if self.rename.is_some()
            && self
                .selected
                .zip(cursor)
                .is_none_or(|(old, new)| self.items[old].name != files[new].name)
        {
            self.rename = None;
        }
        if self.multiple.is_none() && self.selected.is_some() && cursor.is_none() {
            self.changed = true;
        }
        self.items = files;
        self.sync_choices();
        self.selected = cursor.or_else(|| {
            self.multiple
                .as_ref()
                .and_then(|g| self.keys.iter().position(|(_, id)| g.is_explicit(id)))
        });
        self.reveal = follow && self.selected.is_some();
    }
    /// Current selection in a keyed collection.
    #[must_use]
    pub fn selected_key(&self) -> Option<&str> {
        self.keys.get(self.selected()?).map(|(key, _)| key.as_str())
    }
    fn item_id(&self, i: usize) -> WidgetId {
        self.keys
            .get(i)
            .map_or_else(|| self.id.derived(i as u32), |(_, id)| *id)
    }
    fn target(&self, i: usize) -> Option<FileTarget> {
        let bounds = self.rect(i).intersection(&self.list.bounds)?;
        if bounds.is_empty() {
            return None;
        }
        Some(FileTarget {
            index: i,
            key: self.keys.get(i).map(|(key, _)| key.clone()),
            bounds,
            folder: self.items.get(i)?.folder,
        })
    }
    /// Hit-test the last layout. Gaps, headers and clipped portions miss.
    #[must_use]
    pub fn item_at(&self, pos: Point) -> Option<FileTarget> {
        self.target(self.hit(pos)?)
    }
    /// Edits a keyed item in place. The initial selection excludes the final
    /// extension for files and includes the whole name for folders and dotfiles.
    /// Returns false for an unknown key or a disabled collection.
    pub fn start_rename(&mut self, key: &str) -> bool {
        let Some(i) = self.keys.iter().position(|(k, _)| k == key) else {
            return false;
        };
        self.rename_at(i)
    }
    fn rename_at(&mut self, i: usize) -> bool {
        if self.disabled || self.keys.get(i).is_none() {
            return false;
        }
        if self.rename.is_some() && self.selected == Some(i) {
            return true;
        }
        self.select(Some(i));
        self.typed.clear();
        self.pressed = None;
        let item = &self.items[i];
        let name = edit_name(&item.name);
        let end = name
            .rfind('.')
            .filter(|&n| !item.folder && n > 0 && n + 1 < name.len())
            .unwrap_or(name.len());
        let mut field = TextField::using(SystemClipboard::new())
            .with_label("Rename")
            .with_value(name);
        if field.select_bytes(0, end).is_err() {
            field.select_all();
        }
        self.rename = Some(Box::new(field));
        true
    }
    /// Consumes a proposed (key, new name). Validate it and refresh with
    /// [Self::set_keyed] after the rename succeeds. No files are modified here.
    pub fn take_rename(&mut self) -> Option<(String, String)> {
        self.renamed.take()
    }
    fn submit_rename(&mut self) {
        let (Some(field), Some(i)) = (self.rename.take(), self.selected) else {
            return;
        };
        let name = field.value();
        if !name.trim().is_empty() && name != edit_name(&self.items[i].name) {
            self.renamed = Some((self.keys[i].0.clone(), name.to_owned()));
        }
    }
    fn edit_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let field = self.rename.as_mut()?;
        let mut child = child_ctx(ctx, self.id, field.id());
        // A command can start editing before the first click in this view.
        let entering = ctx.focused.is_none()
            && matches!(
                event,
                Event::KeyDown { .. } | Event::TextInput(_) | Event::Ime(_)
            );
        if entering {
            child.focused = Some(field.id());
        }
        let outside = match event {
            Event::PointerDown { pos, .. }
            | Event::MultiClick { pos, .. }
            | Event::ContextMenu { pos }
            | Event::LongPress { pos } => !field.bounds().contains_half_open(*pos),
            _ => false,
        };
        if outside
            || matches!(
                event,
                Event::FocusLost | Event::KeyDown { key: Key::Tab, .. }
            )
        {
            field.handle_event(&Event::FocusLost, &child);
            self.submit_rename();
            let mut reply = self.file_event(event, ctx);
            reply.needs_repaint = true;
            return Some(reply);
        }
        if matches!(event, Event::Scroll { .. }) {
            return None;
        }
        if matches!(
            event,
            Event::KeyDown {
                key: Key::Escape,
                ..
            }
        ) && field.composition().is_none()
        {
            self.rename = None;
            return Some(EventResponse::HANDLED_REPAINT);
        }
        let mut reply = field.handle_event(event, &child);
        reply.request_focus |= entering && reply.handled;
        if field.was_submitted() {
            self.submit_rename();
            return Some(EventResponse::HANDLED_REPAINT);
        }
        Some(reply)
    }
    fn edit_bounds(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        let r = self.rect(i);
        let h = ctx.control_height();
        let s = ctx.theme.spacing;
        match self.layout {
            FileLayout::Grid => Rect::new(
                r.x + s.s1,
                r.bottom() - h - s.s1,
                (r.width - s.s2).max(0.),
                h,
            ),
            FileLayout::List => {
                let cols = Columns::new(r, ctx.theme);
                let x = cols.name.x + ctx.theme.control_heights.xs + s.s2;
                Rect::new(
                    x,
                    r.center().y - h * 0.5,
                    (cols.size.right() - x).max(0.),
                    h,
                )
            }
        }
    }
    /// Returns the chosen keys in display order when the drag starts on a
    /// chosen item, otherwise just the hit key. Gaps and the editor are inert.
    #[must_use]
    pub fn keys_at(&self, pos: Point) -> Vec<String> {
        if self.disabled
            || self
                .rename
                .as_ref()
                .is_some_and(|field| field.bounds().contains_half_open(pos))
        {
            return vec![];
        }
        let Some(i) = self.hit(pos) else {
            return vec![];
        };
        if self.chosen(i) {
            self.selected_keys().into_iter().map(String::from).collect()
        } else {
            self.keys
                .get(i)
                .map(|(key, _)| vec![key.clone()])
                .unwrap_or_default()
        }
    }
    /// Visible, unselected keyed folders clipped to the collection viewport.
    #[must_use]
    pub fn drag_targets(&self) -> Vec<DragTarget<String>> {
        if self.disabled {
            return vec![];
        }
        self.visible()
            .filter(|&i| self.items[i].folder && !self.chosen(i))
            .filter_map(|i| {
                let target = self.target(i)?;
                Some(DragTarget::new(target.key?, &self.items[i].name, target.bounds).folder())
            })
            .collect()
    }
    /// Visible part of the requested item, if present on screen.
    #[must_use]
    pub fn bounds_for(&self, key: &str) -> Option<Rect> {
        let i = self
            .visible()
            .find(|&i| self.keys.get(i).is_some_and(|(k, _)| k == key))?;
        self.rect(i)
            .intersection(&self.list.bounds)
            .filter(|r| !r.is_empty())
    }
    /// Consume a secondary click, long press or keyboard menu request.
    pub fn take_context(&mut self) -> Option<FileTarget> {
        self.context.take()
    }
    fn request_menu(&mut self, i: usize, reveal: bool) -> EventResponse {
        self.pressed = None;
        let scroll = self.list.scroll;
        if self.chosen(i) {
            self.move_cursor(i);
        } else {
            self.select(Some(i));
        }
        if !reveal {
            self.list.scroll = scroll;
        }
        self.context = self.target(i);
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    /// Shows what became of the same directory, such as after a file was added. The place that is
    /// looked at stays, and so does the selection while a file of its name is there.
    pub fn update_items(&mut self, items: Vec<FileItem>) {
        let scroll = self.list.scroll;
        let name = self.selected().and_then(|i| self.items.get(i));
        let selected = name.and_then(|old| items.iter().position(|new| new.name == old.name));
        let changed =
            self.changed || (self.selected().is_some() && selected.is_none()) || self.count() > 1;
        self.set_items(items);
        self.select(selected);
        self.changed = changed;
        self.list.scroll = scroll;
    }
    /// Switches display mode, keeping the selected item visible on relayout.
    pub fn set_layout(&mut self, layout: FileLayout) {
        if self.layout != layout {
            self.layout = layout;
            self.list.scroll = 0.;
            self.hover = None;
            self.pressed = None;
            self.reveal = true;
        }
    }
    /// Enables Tab entry for a standalone window. A parent usually owns traversal.
    #[must_use]
    pub fn with_tab_entry(mut self, enabled: bool) -> Self {
        self.tab_entry = enabled;
        self
    }
    /// Cancels pending presses and prevents user interaction while disabled.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.rename = None;
        }
        self.hover = None;
        self.pressed = None;
    }
    /// Selects and reveals an item. Out-of-range indices clear selection.
    pub fn select(&mut self, index: Option<usize>) {
        self.submit_rename();
        self.choosing = false;
        if let Some(i) = index.filter(|&i| i < self.items.len()) {
            self.choose(i, Modifiers::default());
        } else {
            self.clear_selection();
        }
    }
    /// Selected cursor index, or the first chosen item if the cursor is unselected.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        if self.count() == 0 {
            return None;
        }
        self.selected
            .filter(|&i| self.chosen(i))
            .or_else(|| (0..self.items.len()).find(|&i| self.chosen(i)))
    }
    /// Takes the latest activation request once.
    pub fn take_opened(&mut self) -> Option<usize> {
        self.opened.take()
    }
    fn metrics(&self, r: Rect, ctx: &UiContext<'_>) -> (Rect, usize, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let header = if self.layout == FileLayout::List {
            t.control_heights.md
        } else {
            0.
        };
        let body = Rect::new(r.x, r.y + header, r.width, (r.height - header).max(0.));
        let viewport = body.inset(Insets::symmetric(s.s2, t.focus_offset + t.focus_width));
        let mut cols = 1;
        let height = match self.layout {
            FileLayout::Grid => {
                let cell = s.s8 * 3. + s.s4;
                cols = (((viewport.width + s.touch_gap) / (cell + s.touch_gap)).floor() as usize)
                    .max(1);
                s.s2 + s.s8 * 2.
                    + s.s1_5
                    + font::line_height(t.type_scale.copy)
                    + s.s0_5
                    + font::line_height(t.type_scale.meta)
                    + s.s1
            }
            FileLayout::List => {
                if Columns::new(viewport, t).modified.is_none() {
                    t.control_heights.touch
                } else {
                    ctx.control_height().max(t.control_heights.lg)
                }
            }
        };
        (viewport, cols, height)
    }

    pub(super) fn content_height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let r = Rect::new(0., 0., width, 0.);
        let (viewport, cols, height) = self.metrics(r, ctx);
        let rows = self.items.len().div_ceil(cols);
        let inset = ctx.theme.focus_offset + ctx.theme.focus_width;
        viewport.y + RowList::height(rows, height, ctx.theme.spacing.touch_gap) + inset
    }

    fn rows(&self) -> usize {
        self.items.len().div_ceil(self.cols)
    }
    fn reveal_selection(&mut self) {
        if self.height > 0. && !self.list.bounds.is_empty() {
            if let Some(i) = self.selected {
                self.list.reveal(i / self.cols, self.rows(), self.height);
            }
            self.reveal = false;
        }
    }
    fn visible(&self) -> Range<usize> {
        let rows = self.list.range(self.rows(), self.height);
        rows.start * self.cols..(rows.end * self.cols).min(self.items.len())
    }
    fn rect(&self, index: usize) -> Rect {
        let row = self.list.row(index / self.cols, self.height);
        let step = (row.width + self.list.gap) / self.cols as f32;
        Rect::new(
            row.x + step * (index % self.cols) as f32,
            row.y,
            (step - self.list.gap).max(0.),
            row.height,
        )
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        let row = self.list.hit(pos, self.rows(), self.height)?;
        let col = ((pos.x - self.list.bounds.x) * self.cols as f32
            / (self.list.bounds.width + self.list.gap)) as usize;
        let i = row * self.cols + col;
        (i < self.items.len() && self.rect(i).contains_half_open(pos)).then_some(i)
    }
    fn fill(&self, i: usize, t: &Theme) -> Color {
        let p = &t.palette;
        if self.hover == Some(i) && self.pressed == Some(i) {
            p.press
        } else if self.chosen(i) {
            p.selected
        } else if self.hover == Some(i) {
            p.hover
        } else {
            p.surface
        }
    }
    fn icon(&self, c: &mut Canvas<'_>, item: &FileItem, frame: Rect, t: &Theme) {
        if let Some(data) = item
            .thumbnail
            .as_ref()
            .filter(|data| !data.is_empty() && !item.folder)
        {
            let natural = Size::new(data.width() as f32, data.height() as f32);
            let rect = ContentFit::Contain.bounds(natural, frame);
            let radius = CornerRadii::all(if self.layout == FileLayout::Grid {
                t.radii.sm
            } else {
                t.radii.xs
            });
            c.draw_elevation_shadow(rect, radius, 1, t.mode);
            c.draw_shared_image(data, rect, rect, radius, 1.);
            c.stroke_rounded_rect(rect, radius, t.border_width(), t.palette.border_subtle);
        } else {
            draw_explorer_icon(c, frame, &item.name, item.folder, t);
        }
    }
    /// The list with its scroll bar, which has the margin beside the items to itself.
    fn bar(&self, t: &Theme) -> RowList {
        let mut bar = self.list;
        bar.bounds.width += t.spacing.s2;
        bar
    }
    /// Moves the thumb of the scroll bar to a height, held at a place on it.
    fn pull(&mut self, y: f32, held: f32, t: &Theme) {
        let rows = self.rows();
        if let Some(thumb) = self.bar(t).thumb_rect(rows, self.height, t) {
            let travel = (self.list.bounds.height - thumb.height).max(1.);
            let part = (y - held - self.list.bounds.y) / travel;
            self.list.scroll = part * self.list.max_scroll(rows, self.height);
            self.list.clamp(rows, self.height);
        }
    }
    fn draw_header(&self, c: &mut Canvas<'_>, t: &Theme) {
        let p = &t.palette;
        let r = Rect::new(
            self.list.bounds.x,
            self.bounds.y,
            self.list.bounds.width,
            t.control_heights.md,
        );
        let cols = Columns::new(r, t);
        label(c, cols.name, "Name", t.type_scale.label, p.muted, false);
        label(c, cols.size, "Size", t.type_scale.label, p.muted, false);
        if let Some(rect) = cols.modified {
            label(c, rect, "Modified", t.type_scale.label, p.muted, false);
        }
        c.fill_rect(
            Rect::new(
                self.bounds.x,
                r.bottom() - t.border_width(),
                self.bounds.width,
                t.border_width(),
            ),
            p.border_subtle,
        );
    }
    fn draw_item(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let item = &self.items[i];
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.rect(i);
        let radii = CornerRadii::all(t.radii.md);
        let fill = self.fill(i, t);
        let selected = self.chosen(i);
        let editing = self.rename.is_some() && self.selected == Some(i);
        let muted = if fill.contrast_ratio(p.muted) >= 4.5 {
            p.muted
        } else {
            p.text
        };
        let text = if self.disabled { muted } else { p.text };
        if fill != p.surface {
            c.fill_rounded_rect(r, radii, fill);
        }
        if selected && !self.disabled && !editing {
            c.stroke_rounded_rect(r, radii, t.border_width(), p.accent_ink);
        }
        if !editing
            && !self.disabled
            && ctx.is_focus_visible(self.id)
            && i == self.selected.unwrap_or(0)
        {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        let checks = self.is_choosing();
        match self.layout {
            FileLayout::Grid => {
                let d = if editing {
                    (self.edit_bounds(i, ctx).y - r.y - s.s3)
                        .min(s.s8 * 2.)
                        .max(0.)
                } else {
                    s.s8 * 2.
                };
                let icon = Rect::new(r.center().x - d * 0.5, r.y + s.s2, d, d);
                let preview = if item.thumbnail.is_some() && !item.folder {
                    Rect::new(r.x + s.s3, icon.y, (r.width - s.s3 * 2.).max(0.), d)
                } else {
                    icon
                };
                self.icon(c, item, preview, t);
                if editing {
                    return;
                }
                let title = Rect::new(
                    r.x + s.s1,
                    icon.bottom() + s.s1_5,
                    r.width - s.s2,
                    font::line_height(t.type_scale.copy),
                );
                name_label(c, title, &item.name, t.type_scale.copy, text, true);
                if !item.detail.is_empty() {
                    let detail = Rect::new(
                        title.x,
                        title.bottom() + s.s0_5,
                        title.width,
                        font::line_height(t.type_scale.meta),
                    );
                    line_label(
                        c,
                        detail,
                        &item.detail,
                        t.type_scale.meta,
                        FontWeight::Regular,
                        muted,
                        true,
                    );
                }
            }
            FileLayout::List => {
                let cols = Columns::new(r, t);
                let d = t.control_heights.xs;
                let x = cols.name.x + if checks { s.s5 + s.s2 } else { 0. };
                let icon = Rect::new(x, r.center().y - d * 0.5, d, d);
                self.icon(c, item, icon, t);
                if editing {
                    return;
                }
                let x = icon.right() + s.s2;
                let mut title = Rect::new(x, r.y, cols.name.right() - x, r.height);
                let mut detail = cols.size;
                if let Some(modified) = cols.modified {
                    line_label(
                        c,
                        modified,
                        &item.modified,
                        t.type_scale.label,
                        FontWeight::Regular,
                        muted,
                        false,
                    );
                } else {
                    let meta_width = title.width;
                    title.width = detail.right() - title.x;
                    if !item.modified.is_empty() || !item.detail.is_empty() {
                        let meta_h = font::line_height(t.type_scale.meta);
                        title.height = font::line_height(t.type_scale.copy);
                        title.y = r.center().y - (title.height + meta_h + s.s0_5) * 0.5;
                        // The filename gets the full first line. Date and size share the second.
                        let meta = Rect::new(title.x, title.bottom() + s.s0_5, meta_width, meta_h);
                        detail.y = meta.y;
                        detail.height = meta.height;
                        line_label(
                            c,
                            meta,
                            &item.modified,
                            t.type_scale.meta,
                            FontWeight::Regular,
                            muted,
                            false,
                        );
                    }
                }
                name_label(c, title, &item.name, t.type_scale.copy, text, false);
                line_label(
                    c,
                    detail,
                    &item.detail,
                    t.type_scale.label,
                    FontWeight::Regular,
                    muted,
                    false,
                );
            }
        }
        // Paint the mark last so wide image previews cannot cover it.
        if checks {
            let y = if self.layout == FileLayout::Grid {
                r.y + s.s2
            } else {
                r.center().y - s.s5 * 0.5
            };
            let mark = Rect::new(r.x + s.s2, y, s.s5, s.s5);
            let circle = CornerRadii::all(t.radii.pill);
            c.fill_rounded_rect(mark, circle, p.surface);
            c.stroke_rounded_rect(
                mark,
                circle,
                t.input_border_width(),
                if selected { p.accent_ink } else { p.muted },
            );
            if selected {
                super::draw_icon(
                    c,
                    mark.inset(Insets::all(s.s0_5)),
                    super::IconName::Check,
                    t.input_border_width(),
                    p.accent_ink,
                );
            }
        }
    }
}
// Use the same visible form for comparison on blur. A field cannot hold line breaks.
fn edit_name(name: &str) -> String {
    crate::untrusted::display_text(name).replace(['\r', '\n', '\t'], " ")
}

/// A file name. One that is too long loses its middle, because its end tells what kind of file it
/// is and which of several.
fn name_label(c: &mut Canvas<'_>, r: Rect, name: &str, size: f32, ink: Color, center: bool) {
    let name = &*crate::untrusted::display_text(name);
    let short = short_name(name, r.width, size);
    label(c, r, short.as_deref().unwrap_or(name), size, ink, center);
}
/// A finger opens with one tap, as everywhere on a phone. A mouse selects first.
fn one_tap(ctx: &UiContext<'_>) -> bool {
    ctx.compact || crate::input::pointer_info().kind.is_direct()
}

impl Widget for FileCollection {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.typed.is_active() || self.rename.as_ref().is_some_and(|f| f.wants_tick())
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let field = self.rename.as_ref()?;
        field
            .ime_cursor_rect(&child_ctx(ctx, self.id, field.id()))?
            .intersection(&self.list.bounds)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let unit = ctx.theme.spacing.s8;
        c.constrain(Size::new(unit * 20., unit * 12.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        let (viewport, cols, height) = self.metrics(r, ctx);
        let old = (self.list.bounds.size(), self.height, self.cols);
        self.bounds = r;
        self.list.bounds = viewport;
        self.list.gap = s.touch_gap;
        self.cols = cols;
        self.height = height;
        if self.reveal || old != (viewport.size(), self.height, self.cols) {
            self.reveal_selection();
        }
        self.list.clamp(self.rows(), self.height);
        let enabled = !self.items.is_empty() && !self.disabled;
        let title = if self.items.is_empty() {
            "No items"
        } else {
            "Files"
        };
        let mut semantics = Semantics::new(AccessRole::ListBox)
            .named(title)
            .disabled(!enabled);
        if self.multiple.is_some() {
            semantics = semantics
                .with_text_value(format!("{} selected", self.count()))
                .live(LivePoliteness::Polite);
        }
        let mut root = LayoutNode::new(self.id, "FileCollection", WidgetRole::Control, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_interactive(enabled)
            .with_semantics(semantics);
        for i in self.visible() {
            if self.selected == Some(i) && self.rename.is_some() {
                let bounds = self.edit_bounds(i, ctx);
                if let Some(field) = &mut self.rename {
                    root.children
                        .push(field.layout(bounds, &child_ctx(ctx, self.id, field.id())));
                    continue;
                }
            }
            let f = &self.items[i];
            let kind = if f.folder { "Folder" } else { "File" };
            let sem = Semantics::new(AccessRole::ListBoxOption)
                .named(&f.name)
                .described(format!("{kind}, {}, {}", f.detail, f.modified))
                .selected(self.chosen(i))
                .with_place(i + 1, self.items.len())
                .disabled(self.disabled)
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Press,
                    AccessActionKind::ShowMenu,
                ]);
            root.children.push(
                LayoutNode::new(self.item_id(i), &f.name, WidgetRole::Control, self.rect(i))
                    .with_semantics(sem)
                    .with_interactive(enabled)
                    .with_contrast(t.palette.text, self.fill(i, t), false),
            );
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        c.push_clip(self.bounds);
        if self.layout == FileLayout::List {
            self.draw_header(c, t);
        }
        let body = self.list.bounds.inflate(t.focus_offset + t.focus_width);
        c.push_clip(body);
        if self.items.is_empty() {
            let d = s.s8;
            let center = body.center();
            super::draw_icon(
                c,
                Rect::new(center.x - d * 0.5, center.y - d, d, d),
                super::IconName::Folder,
                t.focus_width,
                t.palette.muted,
            );
            label(
                c,
                Rect::new(body.x, center.y + s.s1, body.width, t.control_heights.sm),
                "No items",
                t.type_scale.copy,
                t.palette.muted,
                true,
            );
        }
        for i in self.visible() {
            self.draw_item(c, i, ctx);
            if self.selected == Some(i) {
                if let Some(field) = &self.rename {
                    field.paint(c, &child_ctx(ctx, self.id, field.id()));
                }
            }
        }
        c.pop_clip();
        self.bar(t).thumb(c, self.rows(), self.height, t);
        c.pop_clip();
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled || self.items.is_empty() {
            return EventResponse::IGNORED;
        }
        if let Some(reply) = self.edit_event(event, ctx) {
            return reply;
        }
        if let Event::KeyDown { key, modifiers, .. } = *event {
            if ctx.is_focused(self.id) && !modifiers.alt {
                if key == Key::function(2)
                    && modifiers == Modifiers::default()
                    && self.rename_at(self.selected.unwrap_or(0))
                {
                    return EventResponse {
                        request_tick: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                if self.multiple.is_some() {
                    match key {
                        Key::Character('a' | 'A') if modifiers.primary() => self.select_all(),
                        Key::Character(' ') if modifiers.primary() => {
                            self.toggle(self.selected.unwrap_or(0))
                        }
                        Key::Escape if self.is_choosing() => self.set_choosing(false),
                        _ => return self.file_event(event, ctx),
                    }
                    self.typed.clear();
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        self.file_event(event, ctx)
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
        if let Some(field) = &mut self.rename {
            if target == field.id() {
                return field.handle_accessibility_action(
                    target,
                    action,
                    &child_ctx(ctx, self.id, field.id()),
                );
            }
        }
        let Some(i) = self.visible().find(|&i| self.item_id(i) == target) else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        self.submit_rename();
        match action {
            AccessAction::ShowMenu => return self.request_menu(i, true),
            AccessAction::Press if self.is_choosing() => self.toggle(i),
            AccessAction::Press => {
                self.select(Some(i));
                self.opened = Some(i);
            }
            AccessAction::Focus if self.is_choosing() => self.move_cursor(i),
            AccessAction::Focus => self.select(Some(i)),
            _ => return EventResponse::IGNORED,
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
impl FileCollection {
    fn file_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        // Desktop hosts send both events for a right click. Report it once,
        // even when the host drains the request after the button goes down.
        match event {
            Event::PointerDown {
                button: MouseButton::Right,
                pos,
                ..
            } => {
                self.secondary = Some(*pos);
                if let Some(i) = self.hit(*pos) {
                    return self.request_menu(i, false);
                }
            }
            Event::ContextMenu { pos } if self.secondary.take() == Some(*pos) => {
                return EventResponse::IGNORED;
            }
            Event::LongPress { pos } if self.multiple.is_some() && one_tap(ctx) => {
                if let Some(i) = self.hit(*pos) {
                    self.pressed = None;
                    if !self.choosing {
                        self.select(Some(i));
                        self.choosing = true;
                    }
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::LongPress { pos } | Event::ContextMenu { pos } => {
                if let Some(i) = self.hit(*pos) {
                    return self.request_menu(i, false);
                }
            }
            Event::KeyDown { key, modifiers, .. }
                if key.opens_context_menu(*modifiers) && ctx.is_focused(self.id) =>
            {
                if let Some(i) = self.selected {
                    return self.request_menu(i, true);
                }
            }
            Event::PointerUp { .. } | Event::PointerDown { .. } | Event::FocusLost => {
                self.secondary = None
            }
            _ => {}
        }
        let before = (self.hover, self.pressed);
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        if matches!(event, Event::KeyDown { key, .. } if !matches!(key, Key::Character(_))) {
            self.typed.clear();
        }
        if let Some(ch) = (self.typed.letter(event)).filter(|_| ctx.is_focused(self.id)) {
            let going_on = self.typed.is_active();
            let from = self.selected.unwrap_or(self.items.len() - 1);
            let items = &self.items;
            let found = (self.typed).find(ch, from, items.len(), |i| &items[i].name);
            if found.is_some() {
                self.select(found);
            }
            // A letter without a file is left to the shortcuts of the app.
            let handled = going_on || found.is_some();
            return EventResponse {
                handled,
                needs_repaint: handled,
                request_tick: true,
                ..EventResponse::IGNORED
            };
        }
        match event {
            Event::Tick { dt_ms } => return self.typed.tick(*dt_ms),
            Event::PointerMove(pos) => {
                if let Some(held) = self.pulled {
                    self.pull(pos.y, held, ctx.theme);
                    return EventResponse::HANDLED_REPAINT;
                }
                self.hover = self.hit(*pos);
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if pos.x >= self.list.bounds.right()
                && self.bar(ctx.theme).bounds.contains_half_open(*pos) =>
            {
                let bar = self.bar(ctx.theme);
                if let Some(thumb) = bar.thumb_rect(self.rows(), self.height, ctx.theme) {
                    let on = (thumb.y..thumb.bottom()).contains(&pos.y);
                    // A press beside the thumb brings it there.
                    let held = if on {
                        pos.y - thumb.y
                    } else {
                        thumb.height * 0.5
                    };
                    self.pulled = Some(held);
                    self.pull(pos.y, held, ctx.theme);
                    return focus;
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.pulled.is_some() => {
                self.pulled = None;
                return EventResponse::HANDLED_REPAINT;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos);
                self.pressed = self.hover;
                if self.pressed.is_some() {
                    return focus;
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => {
                self.hover = self.hit(*pos);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        if self.choosing {
                            self.toggle(i);
                        } else if self.multiple.is_some()
                            && (modifiers.primary() || modifiers.shift)
                        {
                            self.choose(i, *modifiers);
                        } else {
                            if one_tap(ctx) {
                                self.opened = Some(i);
                            }
                            self.select(Some(i));
                        }
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count: 2,
                ..
            } => {
                self.pressed = None;
                if one_tap(ctx) {
                    // The first tap opened it. This one would open what came in its place.
                    return EventResponse::HANDLED_REPAINT;
                }
                if let Some(i) = self.hit(*pos) {
                    self.select(Some(i));
                    self.opened = Some(i);
                    return focus;
                }
            }
            Event::FocusLost => {
                self.pressed = None;
                self.pulled = None;
                self.typed.clear();
                self.hover = None;
            }
            Event::Scroll { pos, delta_y, .. } if self.bounds.contains_half_open(*pos) => {
                if self.list.scroll_by(*delta_y, self.rows(), self.height) {
                    self.pressed = None;
                    self.hover = self.hit(*pos);
                    if self.rename.is_some()
                        && self.selected.is_some_and(|i| !self.visible().contains(&i))
                    {
                        self.submit_rename();
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if self.tab_entry && !ctx.is_focused(self.id) => {
                if self.selected.is_none() {
                    self.select(Some(if modifiers.shift {
                        self.items.len() - 1
                    } else {
                        0
                    }));
                }
                return focus;
            }
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id)
                    && !modifiers.alt
                    && (!modifiers.primary()
                        || (self.multiple.is_some()
                            && matches!(
                                key,
                                Key::ArrowDown | Key::ArrowUp | Key::ArrowLeft | Key::ArrowRight
                            ))) =>
            {
                let last = self.items.len() - 1;
                let i = self.selected.unwrap_or(0);
                let page = ((self.list.bounds.height / (self.height + self.list.gap)).floor()
                    as usize)
                    .max(1)
                    * self.cols;
                let next = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
                        if self.selected.is_none() =>
                    {
                        0
                    }
                    Key::ArrowLeft => i.saturating_sub(1),
                    Key::ArrowRight => (i + 1).min(last),
                    Key::ArrowUp => {
                        if i < self.cols {
                            i
                        } else {
                            i - self.cols
                        }
                    }
                    Key::ArrowDown => {
                        if i / self.cols == last / self.cols {
                            i
                        } else {
                            (i + self.cols).min(last)
                        }
                    }
                    Key::PageUp => i.saturating_sub(page),
                    Key::PageDown => (i + page).min(last),
                    Key::Enter | Key::Character(' ') => {
                        self.opened = Some(i);
                        i
                    }
                    Key::Escape if self.pressed.is_some() => {
                        self.pressed = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.pressed = None;
                self.hover = None;
                if modifiers.shift
                    && self.multiple.is_some()
                    && !matches!(key, Key::Enter | Key::Character(' '))
                {
                    self.choose(next, *modifiers);
                } else if modifiers.primary() {
                    self.move_cursor(next);
                } else {
                    self.select(Some(next));
                }
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: before != (self.hover, self.pressed),
            // Letting go of a key must not stop the clock that forgets the letters.
            request_tick: self.typed.is_active(),
            ..EventResponse::IGNORED
        }
    }
}
