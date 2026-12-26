//! A read-only, host-fed file browser with a folder tree, history and quick previews.
mod model;
use super::{
    Button, ButtonVariant, FileCollection, FileContent, FileItem, FileLayout, FileNode,
    FilePreview, FileTree, IconButton, IconName, SearchField, SegmentOption, SegmentedControl,
    label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, BackPhase, Canvas, Constraints, CornerRadii, Event,
    EventResponse, Key, LayoutNode, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    untrusted::{is_path_component, safe_file_name},
};
pub use model::{BrowserEntry, BrowserRequest};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Folders,
    Back,
    Forward,
    Up,
    Sort,
    Mode,
    Search,
    Crumb(usize),
    Tree,
    Files,
    Preview,
    Open,
    Close,
}
use Part::*;

struct Crumb {
    path: String,
    button: Button,
}

/// Combines [FileTree], [FileCollection] and [FilePreview]. The root name is the
/// first component of every path. Feed in-memory entries or drain [Self::take_request]
/// and respond asynchronously. This component never accesses the host filesystem.
pub struct FileBrowser {
    id: WidgetId,
    root: BrowserEntry,
    path: String,
    previous: Vec<String>,
    future: Vec<String>,
    crumbs: Vec<Crumb>,
    tree: FileTree,
    collection: FileCollection,
    names: Vec<String>,
    preview: Option<(String, FilePreview)>,
    requests: VecDeque<BrowserRequest>,
    loading: HashSet<String>,
    failure: Option<(String, String)>,
    /// A failed load of a folder other than the current one, until the next navigation.
    notice: Option<(String, String)>,
    search: SearchField,
    sort: IconButton,
    mode: SegmentedControl,
    back: IconButton,
    forward: IconButton,
    up: IconButton,
    folders: IconButton,
    open: Button,
    close: Button,
    panel: bool,
    reverse: bool,
    focus: Part,
    bounds: Rect,
    parts: Vec<(Part, Rect)>,
    status: Rect,
}

impl FileBrowser {
    /// Creates a named root with already loaded immediate children.
    pub fn new(name: impl Into<String>, entries: Vec<BrowserEntry>) -> Self {
        Self::build(BrowserEntry::folder(name, entries))
    }
    /// Opens an unloaded root and queues an initial [BrowserRequest::Folder].
    pub fn lazy(name: impl Into<String>) -> Self {
        Self::build(BrowserEntry::lazy_folder(name))
    }
    fn build(mut root: BrowserEntry) -> Self {
        if !is_path_component(&root.item.name) {
            root.item.name = safe_file_name(&root.item.name);
        }
        let path = root.item.name.clone();
        let tree = FileTree::new(vec![root.node().with_expanded(true)])
            .with_explorer_style(true)
            .with_name("Folder tree");
        let icon =
            |name, caption: &str| IconButton::new(name, caption).with_variant(ButtonVariant::Ghost);
        let mut view = Self {
            id: WidgetId::next(),
            tree,
            root,
            path,
            previous: vec![],
            future: vec![],
            crumbs: vec![],
            names: vec![],
            collection: FileCollection::new(vec![]),
            preview: None,
            requests: VecDeque::new(),
            loading: HashSet::new(),
            failure: None,
            notice: None,
            search: SearchField::new()
                .with_label("Filter current folder")
                .with_placeholder("Find"),
            sort: icon(IconName::ArrowDown, "Sort descending"),
            mode: SegmentedControl::new(vec![
                SegmentOption::new("grid", "Grid view"),
                SegmentOption::new("list", "List view"),
            ]),
            back: icon(IconName::ChevronLeft, "Back"),
            forward: icon(IconName::ChevronRight, "Forward"),
            up: icon(IconName::ChevronUp, "Up one folder"),
            folders: icon(IconName::Folder, "Folders"),
            open: Button::new("Open"),
            close: Button::new("Close preview"),
            panel: false,
            reverse: false,
            focus: Files,
            bounds: Rect::ZERO,
            parts: vec![],
            status: Rect::ZERO,
        };
        view.refresh_path();
        view
    }
    /// Current directory, including the root.
    pub fn current_path(&self) -> &str {
        &self.path
    }
    /// The file currently open, including its parent path.
    pub fn previewing(&self) -> Option<&str> {
        self.preview.as_ref().map(|v| v.0.as_str())
    }
    /// Number of entries left after filtering.
    pub fn visible_count(&self) -> usize {
        self.names.len()
    }
    /// Retrieves a lazy folder load or preview request.
    pub fn take_request(&mut self) -> Option<BrowserRequest> {
        self.requests.pop_front()
    }
    /// The current preview, including any pending link and task events.
    pub fn preview_mut(&mut self) -> Option<&mut FilePreview> {
        self.preview.as_mut().map(|v| &mut v.1)
    }
    /// Supplies the children of a previously unloaded folder. A late response
    /// fills that tree branch without navigating away from the current path.
    pub fn supply_folder(&mut self, path: &str, entries: Vec<BrowserEntry>) {
        self.loading.remove(path);
        self.clear_notice(path);
        if self.root.fill(path, entries) {
            let filled = self.root.lookup(path).and_then(BrowserEntry::children);
            let nodes = (filled.unwrap_or_default().iter())
                .map(BrowserEntry::node)
                .collect();
            self.tree.set_children(path, nodes);
            if self.path == path
                || path
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| parent == self.path)
            {
                self.refresh(true);
            }
        }
    }
    /// Finishes a failed folder request. Reopening the directory retries it.
    pub fn fail_folder(&mut self, path: &str, reason: &str) {
        if self.loading.remove(path) {
            self.tree.fail_load(path, reason);
            let failed = Some((path.into(), reason.into()));
            if self.path == path {
                self.failure = failed;
            } else {
                self.notice = failed;
            }
        }
    }
    /// Replaces a still-visible matching preview with the reason it could not be read.
    /// Opening the file again retries it.
    pub fn fail_preview(&mut self, path: &str, reason: &str) {
        self.supply_preview(path, FileContent::Text(reason.into()));
    }
    /// Updates only a still-visible matching preview.
    pub fn supply_preview(&mut self, path: &str, content: FileContent) {
        if self.previewing() == Some(path) {
            if let Some(file) = self.root.lookup(path) {
                self.preview = Some((
                    path.into(),
                    FilePreview::new(&file.item.name, &file.item.detail, content),
                ));
            }
        }
    }
    fn request(&mut self, path: String) {
        if self
            .failure
            .as_ref()
            .is_some_and(|(failed, _)| *failed == path)
        {
            self.failure = None;
        }
        self.clear_notice(&path);
        self.tree.set_failure(&path, None);
        if self.loading.insert(path.clone()) {
            self.requests.push_back(BrowserRequest::Folder(path));
        }
    }
    fn clear_notice(&mut self, path: &str) {
        if self
            .notice
            .as_ref()
            .is_some_and(|(failed, _)| failed == path)
        {
            self.notice = None;
        }
    }
    /// Lists the folder. `same` when a person may be reading in it, so that nothing moves.
    fn refresh(&mut self, same: bool) {
        let selected = self.collection.selected().and_then(|i| self.names.get(i));
        let query = self.search.value().to_lowercase();
        let mut items: Vec<_> = self
            .root
            .lookup(&self.path)
            .and_then(BrowserEntry::children)
            .unwrap_or_default()
            .iter()
            .filter(|e| query.is_empty() || e.item.name.to_lowercase().contains(&query))
            .map(|e| e.item.clone())
            .collect();
        if self.reverse {
            let n = items.partition_point(|item| item.folder);
            items[..n].reverse();
            items[n..].reverse();
        }
        let index = selected.and_then(|s| items.iter().position(|item| &item.name == s));
        self.names = items.iter().map(|item| item.name.clone()).collect();
        if same {
            self.collection.update_items(items);
        } else {
            self.collection.set_items(items);
            self.collection.select(index);
        }
    }
    fn refresh_path(&mut self) {
        self.search.set_value("");
        self.collection.select(None);
        self.refresh(false);
        let mut path = String::new();
        self.crumbs = self
            .path
            .split('/')
            .map(|name| {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(name);
                Crumb {
                    path: path.clone(),
                    button: Button::new(name).with_variant(ButtonVariant::Ghost),
                }
            })
            .collect();
        self.tree.select_path(&self.path);
        self.tree.expand_selected();
        self.tree.take_load_requested();
        if self
            .root
            .lookup(&self.path)
            .is_some_and(|e| e.children().is_none())
        {
            self.request(self.path.clone());
        }
    }
    fn visit(&mut self, path: String) {
        self.preview = None;
        self.panel = false;
        self.focus = Files;
        self.notice = None;
        let from = std::mem::replace(&mut self.path, path);
        self.refresh_path();
        // Whoever comes out of a folder stands where it is.
        let inside = from.strip_prefix(&self.path);
        if let Some(inside) = inside.and_then(|rest| rest.strip_prefix('/')) {
            let left = inside.split('/').next();
            let index = self.names.iter().position(|n| Some(n.as_str()) == left);
            self.collection.select(index);
        }
    }
    /// Navigates to a known directory or opens a file in an inline preview.
    /// Returns false for unknown paths.
    pub fn open(&mut self, path: &str) -> bool {
        let Some(entry) = self.root.lookup(path) else {
            return false;
        };
        let folder = entry.item.folder;
        let parent = if folder {
            path
        } else {
            path.rsplit_once('/').map_or("", |p| p.0)
        };
        if parent != self.path {
            self.previous.push(self.path.clone());
            self.future.clear();
            self.visit(parent.to_owned());
        } else {
            self.panel = false;
            self.preview = None;
            self.focus = Files;
            if folder {
                self.refresh_path();
            }
        }
        if !folder {
            let Some(entry) = self.root.lookup(path) else {
                return false;
            };
            let content = entry.preview().cloned().unwrap_or_else(|| {
                self.requests
                    .push_back(BrowserRequest::Preview(path.into()));
                FileContent::Text("Loading preview…".into())
            });
            let name = entry.item.name.clone();
            self.preview = Some((
                path.into(),
                FilePreview::new(&name, &entry.item.detail, content),
            ));
            if !self.names.contains(&name) {
                self.search.set_value("");
                self.refresh(false);
            }
            self.collection
                .select(self.names.iter().position(|n| n == &name));
            self.tree.select_path(path);
            self.focus = Preview;
        }
        true
    }
    /// Dismisses a preview and reveals the selected file.
    pub fn close_preview(&mut self) {
        if self.preview.take().is_some() {
            self.focus = Files;
            self.collection.select(self.collection.selected());
        }
    }
    /// Dismisses a preview first, otherwise goes to the preceding folder.
    pub fn back(&mut self) -> bool {
        if self.preview.is_some() {
            self.close_preview();
            return true;
        }
        let Some(path) = self.previous.pop() else {
            return false;
        };
        self.future.push(self.path.clone());
        self.visit(path);
        true
    }
    /// Whether the gesture that goes back has something to leave here: the folders, a preview or
    /// the folder that is shown.
    fn leaves(&self) -> bool {
        self.panel || self.preview.is_some() || !self.previous.is_empty()
    }
    /// Returns to the next directory in browsing history.
    pub fn forward(&mut self) -> bool {
        let Some(path) = self.future.pop() else {
            return false;
        };
        self.previous.push(self.path.clone());
        self.visit(path);
        true
    }
    fn parent(&mut self) -> bool {
        let Some((parent, _)) = self.path.rsplit_once('/') else {
            return false;
        };
        let path = parent.to_owned();
        self.open(&path)
    }
    fn widget(&mut self, part: Part) -> Option<&mut dyn Widget> {
        Some(match part {
            Back => &mut self.back,
            Forward => &mut self.forward,
            Up => &mut self.up,
            Folders => &mut self.folders,
            Sort => &mut self.sort,
            Mode => &mut self.mode,
            Search => &mut self.search,
            Crumb(i) => &mut self.crumbs.get_mut(i)?.button,
            Tree => &mut self.tree,
            Files => &mut self.collection,
            Preview => &mut self.preview.as_mut()?.1,
            Open => &mut self.open,
            Close => &mut self.close,
        })
    }
    fn view(&self, part: Part) -> Option<&dyn Widget> {
        Some(match part {
            Back => &self.back,
            Forward => &self.forward,
            Up => &self.up,
            Folders => &self.folders,
            Sort => &self.sort,
            Mode => &self.mode,
            Search => &self.search,
            Crumb(i) => &self.crumbs.get(i)?.button,
            Tree => &self.tree,
            Files => &self.collection,
            Preview => &self.preview.as_ref()?.1,
            Open => &self.open,
            Close => &self.close,
        })
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focused = if ctx.is_focused(self.id) {
            self.view(self.focus).map(Widget::id)
        } else {
            None
        };
        UiContext { focused, ..*ctx }
    }
    fn toolbar(&self, b: Rect, ctx: &UiContext<'_>, parts: &mut Vec<(Part, Rect)>) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let h = ctx.control_height();
        let gap = s.touch_gap;
        let mut y = b.y;
        let mut x = b.x;
        let wide = b.width >= t.control_heights.touch * 14.;
        let limits = Constraints::loose(Size::new(b.width, f32::INFINITY));
        let mode = self.mode.measure(limits, ctx);
        let controls = if wide {
            &[Back, Forward, Up, Sort][..]
        } else {
            &[Folders, Back, Forward, Up, Sort][..]
        };
        for &p in controls {
            parts.push((p, Rect::new(x, y, h, h)));
            x += h + gap;
        }
        if b.right() - x < mode.width + gap + h * 4. {
            y += h + gap;
            x = b.x;
        }
        let mut m = mode.width;
        if b.right() - x < m + gap + h * 3.35 {
            m = b.width;
        }
        parts.push((Mode, Rect::new(x, y, m, mode.height)));
        x += m + gap;
        if x >= b.right() {
            // A line of its own has room for more letters.
            y += mode.height + gap;
            x = b.x;
        } else {
            x = x.max(b.right() - s.s8 * 8.);
        }
        parts.push((Search, Rect::new(x, y, b.right() - x, h)));
        y += h.max(mode.height) + gap;
        let mut space = b.width;
        let mut shown = vec![];
        for (i, crumb) in self.crumbs.iter().enumerate().rev() {
            let w = crumb.button.measure(limits, ctx).width.max(h);
            if w > space && !shown.is_empty() {
                break;
            }
            shown.push((i, w.min(space)));
            space -= w + s.s4 + gap;
        }
        x = b.x;
        for (i, w) in shown.into_iter().rev() {
            parts.push((Crumb(i), Rect::new(x, y, w, h)));
            x += w + s.s4 + gap;
        }
        y += h + s.s3;
        y
    }

    fn plan(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let h = ctx.control_height();
        let gap = s.touch_gap;
        let b = r.inflate(-s.s3);
        let wide = b.width >= t.control_heights.touch * 14.;
        let limits = Constraints::loose(Size::new(b.width, f32::INFINITY));
        self.parts.clear();
        self.back
            .set_disabled(self.previous.is_empty() && self.preview.is_none());
        self.forward.set_disabled(self.future.is_empty());
        self.up.set_disabled(self.crumbs.len() < 2);
        self.open.set_disabled(self.collection.selected().is_none());
        self.folders.set_pressed(self.panel);
        let mut parts = std::mem::take(&mut self.parts);
        let y = self.toolbar(b, ctx, &mut parts);
        self.parts = parts;
        let footer = b.bottom() - h;
        let area = Rect::new(b.x, y, b.width, (footer - s.s3 - y).max(0.));
        let mut body = area;
        if wide {
            let sidebar =
                (b.width * 0.26).clamp(t.control_heights.touch * 5., t.control_heights.touch * 7.);
            self.parts
                .push((Tree, Rect::new(area.x, y, sidebar, area.height)));
            body.x += sidebar + s.s4;
            body.width -= sidebar + s.s4;
        }
        let tree_only = !wide && self.panel;
        let pane = if tree_only {
            Tree
        } else if self.preview.is_some() {
            Preview
        } else {
            Files
        };
        self.parts.push((pane, body));
        let mut end = b.right();
        if !tree_only {
            let (p, button) = if self.preview.is_some() {
                (Close, &self.close)
            } else {
                (Open, &self.open)
            };
            let w = button.measure(limits, ctx).width;
            end -= w;
            self.parts.push((p, Rect::new(end, footer, w, h)));
        }
        self.status = Rect::new(b.x + s.s2, footer, (end - b.x - gap - s.s2).max(0.), h);
        if !self.parts.iter().any(|(p, _)| *p == self.focus) {
            self.focus = pane;
        }
    }
    fn sync(&mut self) {
        if self.folders.was_clicked() {
            self.panel = !self.panel;
            self.focus = if self.panel {
                Tree
            } else if self.preview.is_some() {
                Preview
            } else {
                Files
            };
        }
        if self.mode.take_changed() {
            self.collection
                .set_layout(if self.mode.selected() == Some("grid") {
                    FileLayout::Grid
                } else {
                    FileLayout::List
                });
            self.close_preview();
            self.panel = false;
        }
        if self.sort.was_clicked() {
            self.reverse = !self.reverse;
            self.sort = if self.reverse {
                IconButton::new(IconName::ArrowUp, "Sort ascending")
            } else {
                IconButton::new(IconName::ArrowDown, "Sort descending")
            }
            .with_variant(ButtonVariant::Ghost);
            self.refresh(false);
        }
        if self.search.take_changed() {
            self.close_preview();
            self.panel = false;
            self.focus = Search;
            self.refresh(false);
        }
        if self.back.was_clicked() {
            self.back();
        }
        if self.forward.was_clicked() {
            self.forward();
        }
        if self.up.was_clicked() {
            self.parent();
        }
        let crumb = self
            .crumbs
            .iter_mut()
            .find_map(|c| c.button.was_clicked().then(|| c.path.clone()));
        if let Some(path) = crumb {
            self.open(&path);
        }
        if self.close.was_clicked() {
            self.close_preview();
        }
        while let Some(path) = self.tree.take_load_requested() {
            self.request(path);
        }
        if let Some(path) = self.tree.take_opened() {
            self.open(&path);
        }
        let mut item = self.collection.take_opened();
        if self.open.was_clicked() {
            item = self.collection.selected();
        }
        if let Some(name) = item.and_then(|i| self.names.get(i)) {
            self.open(&format!("{}/{name}", self.path));
        }
    }
    fn footer(&self) -> String {
        if let Some((failed, reason)) = &self.failure {
            if *failed == self.path {
                return reason.clone();
            }
        }
        if self.loading.contains(&self.path) {
            return "Loading…".into();
        }
        if let Some((failed, reason)) = &self.notice {
            return format!("{failed}: {reason}");
        }
        if self.panel && self.parts.iter().any(|(part, _)| *part == Folders) {
            return "Folders".into();
        }
        if let Some(index) = self.collection.selected() {
            if let Some(name) = self.names.get(index) {
                return name.clone();
            }
        }
        model::count(self.names.len())
    }
    /// Places internal keyboard focus at the first or last enabled stop after layout.
    pub fn focus_edge(&mut self, reverse: bool) {
        let mut available = self
            .parts
            .iter()
            .map(|(p, _)| *p)
            .filter(|p| self.tab_stop(*p));
        if let Some(part) = if reverse {
            available.next_back()
        } else {
            available.next()
        } {
            self.focus = part;
        }
    }
    fn tab_stop(&self, p: Part) -> bool {
        match p {
            Back => !self.back.is_disabled(),
            Forward => !self.forward.is_disabled(),
            Up => !self.up.is_disabled(),
            Open => !self.open.is_disabled(),
            _ => true,
        }
    }
}

impl Widget for FileBrowser {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        let mut shown = self.parts.iter().filter_map(|(part, _)| self.view(*part));
        shown.any(Widget::wants_tick)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let unit = ctx.theme.control_heights.touch;
        let size = c.constrain(Size::new(unit * 26., unit * 15.));
        if ctx.compact && !c.max_height.is_finite() {
            let pad = ctx.theme.spacing.s3;
            let b = Rect::new(0., 0., size.width, size.height).inflate(-pad);
            let y = self.toolbar(b, ctx, &mut Vec::new());
            let limits = Constraints::loose(Size::new(b.width, f32::INFINITY));
            let body = if self.panel {
                self.tree.measure(limits, ctx).height
            } else if let Some((_, preview)) = &self.preview {
                preview.measure(limits, ctx).height
            } else {
                self.collection.content_height(b.width, ctx)
            };
            let height = (y + body + 2. * pad + ctx.control_height()).ceil();
            return Size::new(size.width, size.height.max(height));
        }
        size
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = b;
        self.plan(b, ctx);
        let child = self.context(ctx);
        let mut nodes = vec![];
        for i in 0..self.parts.len() {
            let (p, r) = self.parts[i];
            if let Some(w) = self.widget(p) {
                nodes.push(w.layout(r, &child));
            }
        }
        nodes.push(LayoutNode::new(
            self.id.derived(1),
            self.footer(),
            WidgetRole::Text,
            self.status,
        ));
        let mut group = Semantics::new(AccessRole::Group).named(&self.path);
        if self.leaves() {
            group = group.with_actions(&[AccessActionKind::Back]);
        }
        LayoutNode::new(self.id, "FileBrowser", WidgetRole::Surface, b)
            .with_semantics(group)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        let s = t.spacing;
        let curve = CornerRadii::all(t.radii.xl);
        c.fill_rounded_rect(self.bounds, curve, p.surface);
        c.stroke_rounded_rect(self.bounds, curve, t.border_width(), p.border);
        let child = self.context(ctx);
        let mut crumb = false;
        for &(part, r) in &self.parts {
            if matches!(part, Crumb(_)) {
                if crumb {
                    super::draw_icon(
                        c,
                        Rect::new(
                            r.x - s.s4 - s.touch_gap * 0.5,
                            r.center().y - s.s2,
                            s.s4,
                            s.s4,
                        ),
                        IconName::ChevronRight,
                        t.input_border_width(),
                        p.muted,
                    );
                }
                crumb = true;
            }
            if let Some(w) = self.view(part) {
                w.paint(c, &child);
            }
        }
        label(
            c,
            self.status,
            &self.footer(),
            t.type_scale.copy,
            p.muted,
            false,
        );
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.search.ime_cursor_rect(&self.context(ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let (AccessAction::Back(phase), true) = (a, id == self.id) {
            if *phase == BackPhase::Done {
                if std::mem::take(&mut self.panel) {
                    self.focus = Files;
                } else {
                    self.back();
                }
            }
            return EventResponse::HANDLED_REPAINT;
        }
        let child = self.context(ctx);
        for i in 0..self.parts.len() {
            let part = self.parts[i].0;
            let Some(w) = self.widget(part) else { continue };
            let r = w.handle_accessibility_action(id, a, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.focus = part;
                }
                self.sync();
                return r;
            }
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = self.context(ctx);
        let mut response = EventResponse::IGNORED;
        if let Event::KeyDown { key, modifiers, .. } = e {
            if ctx.is_focused(self.id) {
                match key {
                    Key::Escape if self.preview.is_some() => {
                        self.close_preview();
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Escape if self.panel => {
                        self.panel = false;
                        self.focus = Files;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::ArrowLeft if modifiers.alt && self.focus != Search => {
                        self.back();
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::ArrowRight if modifiers.alt && self.focus != Search => {
                        self.forward();
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::ArrowUp if modifiers.primary() && self.focus != Search => {
                        self.parent();
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Character('f') if modifiers.primary() => {
                        self.focus = Search;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    _ => {}
                }
            }
        }
        for i in 0..self.parts.len() {
            let part = self.parts[i].0;
            let Some(w) = self.widget(part) else { continue };
            let r = w.handle_event(e, &child);
            if r.request_focus {
                self.focus = part;
            }
            response = response.merge(r);
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !response.handled && ctx.is_focused(self.id) {
                let mut parts = self
                    .parts
                    .iter()
                    .map(|p| p.0)
                    .filter(|p| self.tab_stop(*p))
                    .collect::<Vec<_>>();
                if modifiers.shift {
                    parts.reverse();
                }
                let next = parts
                    .iter()
                    .position(|p| *p == self.focus)
                    .map_or(0, |i| i + 1);
                if let Some(&part) = parts.get(next) {
                    self.focus = part;
                    let child = self.context(ctx);
                    if let Some(w) = self.widget(part) {
                        response = response.merge(w.handle_event(&Event::FocusGained, &child));
                    }
                    response.request_focus = true;
                    response.handled = true;
                    response.needs_repaint = true;
                }
            }
        }
        if matches!(e, Event::FocusGained) {
            self.focus_edge(false);
        }
        self.sync();
        if response.request_focus {
            response.release_focus = false;
        }
        response
    }
}
