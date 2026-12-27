//! Virtualized grid and list views for a host-managed file browser.
//! The host supplies already sorted items. Use [FileCollection::take_opened]
//! to navigate folders or open a file without giving the widget filesystem access.
use super::{
    ContentFit,
    agent::{
        file_tree::{draw_explorer_icon, short_name},
        kit::RowList,
    },
    label, line_label,
    type_ahead::TypeAhead,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Color, Constraints,
    CornerRadii, Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point,
    Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font, scene::ImageData,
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

/// Single-selection file browser surface. The default is an icon grid.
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
    selected: Option<usize>,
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
    /// Replaces the visible directory, resetting selection, scroll and pending events.
    pub fn set_items(&mut self, items: Vec<FileItem>) {
        self.keys.clear();
        self.context = None;
        self.secondary = None;
        self.items = items;
        self.selected = None;
        self.hover = None;
        self.pressed = None;
        self.opened = None;
        self.pulled = None;
        self.typed.clear();
        self.list.scroll = 0.;
    }
    /// Refresh with unique, stable keys. Rename and reorder preserve selection
    /// and accessibility identity. The indexed APIs still use the new order.
    pub fn set_keyed<K: Into<String>>(&mut self, items: impl IntoIterator<Item = (K, FileItem)>) {
        let follow = self.reveal || self.selected.is_some_and(|i| self.visible().contains(&i));
        let selected = self.selected_key().map(str::to_owned);
        let scroll = self.list.scroll;
        let mut old: HashMap<_, _> = self.keys.drain(..).collect();
        let (keys, files): (Vec<_>, Vec<_>) = items
            .into_iter()
            .map(|(key, item)| {
                let key = key.into();
                let id = old.remove(&key).unwrap_or_else(WidgetId::next);
                ((key, id), item)
            })
            .unzip();
        self.set_items(files);
        self.keys = keys;
        self.list.scroll = scroll;
        self.selected = selected.and_then(|key| self.keys.iter().position(|(k, _)| *k == key));
        self.reveal = follow && self.selected.is_some();
    }
    /// Current selection in a keyed collection.
    #[must_use]
    pub fn selected_key(&self) -> Option<&str> {
        self.keys.get(self.selected?).map(|(key, _)| key.as_str())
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
        if reveal {
            self.select(Some(i));
        } else {
            self.selected = Some(i);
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
        let name = self.selected.and_then(|i| self.items.get(i));
        let selected = name.and_then(|old| items.iter().position(|new| new.name == old.name));
        self.set_items(items);
        self.selected = selected;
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
        self.hover = None;
        self.pressed = None;
    }
    /// Selects and reveals an item. Out-of-range indices clear selection.
    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.items.len());
        self.reveal = true;
        self.reveal_selection();
    }
    /// Selected index in the current directory.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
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
        } else if self.selected == Some(i) {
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
        let selected = self.selected == Some(i);
        let muted = if fill.contrast_ratio(p.muted) >= 4.5 {
            p.muted
        } else {
            p.text
        };
        let text = if self.disabled { muted } else { p.text };
        if fill != p.surface {
            c.fill_rounded_rect(r, radii, fill);
        }
        if selected && !self.disabled {
            c.stroke_rounded_rect(r, radii, t.border_width(), p.accent_ink);
        }
        if !self.disabled && ctx.is_focus_visible(self.id) && i == self.selected.unwrap_or(0) {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        match self.layout {
            FileLayout::Grid => {
                let d = s.s8 * 2.;
                let icon = Rect::new(r.center().x - d * 0.5, r.y + s.s2, d, d);
                let preview = if item.thumbnail.is_some() && !item.folder {
                    Rect::new(r.x + s.s3, icon.y, (r.width - s.s3 * 2.).max(0.), d)
                } else {
                    icon
                };
                self.icon(c, item, preview, t);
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
                let icon = Rect::new(cols.name.x, r.center().y - d * 0.5, d, d);
                self.icon(c, item, icon, t);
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
    }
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
        self.typed.is_active()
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
        let mut root = LayoutNode::new(self.id, "FileCollection", WidgetRole::Control, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_interactive(enabled)
            .with_semantics(
                Semantics::new(AccessRole::ListBox)
                    .named(title)
                    .disabled(!enabled),
            );
        for i in self.visible() {
            let f = &self.items[i];
            let kind = if f.folder { "Folder" } else { "File" };
            let sem = Semantics::new(AccessRole::ListBoxOption)
                .named(&f.name)
                .described(format!("{kind}, {}, {}", f.detail, f.modified))
                .selected(self.selected == Some(i))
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
        }
        c.pop_clip();
        self.bar(t).thumb(c, self.rows(), self.height, t);
        c.pop_clip();
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled || self.items.is_empty() {
            return EventResponse::IGNORED;
        }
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
                ..
            } => {
                self.hover = self.hit(*pos);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        if one_tap(ctx) {
                            self.opened = Some(i);
                        }
                        self.select(Some(i));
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
                if ctx.is_focused(self.id) && !modifiers.primary() && !modifiers.alt =>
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
                self.select(Some(next));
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
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let Some(i) = self.visible().find(|&i| self.item_id(i) == target) else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        match action {
            AccessAction::ShowMenu => return self.request_menu(i, true),
            AccessAction::Press => self.opened = Some(i),
            AccessAction::Focus => {}
            _ => return EventResponse::IGNORED,
        }
        self.select(Some(i));
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
