//! Expandable file and folder tree with the WAI-ARIA tree keyboard model.
use super::kit::{RowList, chevron, focus_ring, ink_on, panel, row_focus};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    widgets::{IconName, draw_icon, label, type_ahead::TypeAhead},
};
use std::collections::{HashSet, VecDeque};

/// Whether a path through `name` leads to that entry alone. A name that hides its reading order
/// is still listed: rows spell the disguise out, and a missing file would be the worse lie.
fn names_one_entry(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(|c: char| matches!(c, '/' | '\\') || c.is_control())
}

/// Keeps the entries whose names are single path components, and only the first of each name,
/// so that a path built from names always leads back to the entry it was built from.
pub(crate) fn unique_components<T>(items: Vec<T>, name: impl Fn(&T) -> &str) -> Vec<T> {
    let keep: Vec<bool> = {
        let mut seen = HashSet::new();
        items
            .iter()
            .map(|item| names_one_entry(name(item)) && seen.insert(name(item)))
            .collect()
    };
    items
        .into_iter()
        .zip(keep)
        .filter_map(|(item, keep)| keep.then_some(item))
        .collect()
}

/// How a file differs from its baseline. Each change has a distinct letter and shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    /// Newly created (`A`, plus sign).
    Added,
    /// Edited in place (`M`, dot).
    Modified,
    /// Removed (`D`, strike-through name).
    Deleted,
}
impl FileChange {
    /// Human-readable word used in accessible names.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
        }
    }
    /// One-letter badge.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
        }
    }
    fn ink(self, t: &Theme) -> Color {
        match self {
            Self::Added => t.palette.success,
            Self::Modified => t.palette.warning,
            Self::Deleted => t.palette.danger,
        }
    }
}

/// One file or folder.
#[derive(Debug, Clone)]
pub struct FileNode {
    name: String,
    folder: bool,
    change: Option<FileChange>,
    children: Vec<FileNode>,
    expanded: bool,
    loaded: bool,
    failure: Option<String>,
}
impl FileNode {
    /// A leaf file.
    #[must_use]
    pub fn file(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            folder: false,
            change: None,
            children: Vec::new(),
            expanded: false,
            loaded: true,
            failure: None,
        }
    }
    /// A folder with known children. Children whose names are not single path components,
    /// or repeat an earlier name, are left out.
    #[must_use]
    pub fn folder(name: impl Into<String>, children: Vec<FileNode>) -> Self {
        Self {
            name: name.into(),
            folder: true,
            change: None,
            children: unique_components(children, FileNode::name),
            expanded: false,
            loaded: true,
            failure: None,
        }
    }
    /// A folder whose children load on first expansion.
    #[must_use]
    pub fn lazy_folder(name: impl Into<String>) -> Self {
        Self {
            loaded: false,
            ..Self::folder(name, Vec::new())
        }
    }
    /// Marks the node as changed.
    #[must_use]
    pub fn with_change(mut self, change: FileChange) -> Self {
        self.change = Some(change);
        self
    }
    /// Initially expands a folder.
    #[must_use]
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded && self.folder;
        self
    }
    /// Entry name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

#[derive(Debug, Clone)]
struct Flat {
    path: Vec<usize>,
    depth: usize,
}

/// A keyboard- and pointer-navigable tree of files.
#[derive(Debug)]
pub struct FileTree {
    id: WidgetId,
    name: String,
    roots: Vec<FileNode>,
    flat: Vec<Flat>,
    selected: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    list: RowList,
    bounds: Rect,
    activated: Option<String>,
    load: VecDeque<String>,
    opened: Option<String>,
    explorer: bool,
    reveal_on_layout: bool,
    disclosure_pressed: bool,
    typed: TypeAhead,
}
impl FileTree {
    /// Creates a tree from top-level nodes. Nodes whose names are not single path
    /// components, or repeat an earlier name, are left out.
    #[must_use]
    pub fn new(roots: Vec<FileNode>) -> Self {
        let mut tree = Self {
            id: WidgetId::next(),
            name: "Files".into(),
            roots: unique_components(roots, FileNode::name),
            flat: Vec::new(),
            selected: 0,
            hover: None,
            pressed: None,
            list: RowList::default(),
            bounds: Rect::ZERO,
            activated: None,
            load: VecDeque::new(),
            opened: None,
            explorer: false,
            reveal_on_layout: false,
            disclosure_pressed: false,
            typed: TypeAhead::default(),
        };
        tree.rebuild();
        tree
    }
    /// Sets the accessible name of the tree.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// Shows nesting guides and file-type symbols. In explorer mode, opening
    /// a folder and toggling its disclosure triangle are separate actions.
    #[must_use]
    pub fn with_explorer_style(mut self, enabled: bool) -> Self {
        self.explorer = enabled;
        self
    }
    /// Selects a slash-joined path without emitting an event. Opens its ancestors
    /// and scrolls the target into view on the next layout. An unknown path
    /// leaves the tree unchanged.
    pub fn select_path(&mut self, path: &str) -> bool {
        let Some(indices) = self.find_path(path) else {
            return false;
        };
        let mut changed = false;
        for depth in 1..indices.len() {
            if let Some(node) = self.node_mut(&indices[..depth]) {
                changed |= !node.expanded;
                node.expanded = true;
            }
        }
        if changed {
            self.rebuild()
        }
        let Some(row) = self.flat.iter().position(|r| r.path == indices) else {
            return false;
        };
        self.selected = row;
        self.reveal_on_layout = true;
        self.pressed = None;
        self.hover = None;
        true
    }
    /// Takes the most recent file or folder opened by click, keyboard or
    /// accessibility press. Disclosure-only actions never emit an open event.
    pub fn take_opened(&mut self) -> Option<String> {
        self.opened.take()
    }
    fn node(&self, path: &[usize]) -> Option<&FileNode> {
        let (first, rest) = path.split_first()?;
        let mut node = self.roots.get(*first)?;
        for i in rest {
            node = node.children.get(*i)?;
        }
        Some(node)
    }
    fn node_mut(&mut self, path: &[usize]) -> Option<&mut FileNode> {
        let (first, rest) = path.split_first()?;
        let mut node = self.roots.get_mut(*first)?;
        for i in rest {
            node = node.children.get_mut(*i)?;
        }
        Some(node)
    }
    fn rebuild(&mut self) {
        let keep = self.flat.get(self.selected).map(|f| f.path.clone());
        let mut flat = Vec::new();
        fn walk(nodes: &[FileNode], prefix: &mut Vec<usize>, out: &mut Vec<Flat>) {
            for (i, n) in nodes.iter().enumerate() {
                prefix.push(i);
                out.push(Flat {
                    path: prefix.clone(),
                    depth: prefix.len() - 1,
                });
                if n.folder && n.expanded {
                    walk(&n.children, prefix, out);
                }
                prefix.pop();
            }
        }
        walk(&self.roots, &mut Vec::new(), &mut flat);
        self.flat = flat;
        self.selected = keep
            .and_then(|p| {
                self.flat.iter().position(|f| f.path == p).or_else(|| {
                    if !self.explorer {
                        return None;
                    }
                    // A folded ancestor becomes the selection when it hides the active row.
                    self.flat.iter().rposition(|f| p.starts_with(&f.path))
                })
            })
            .unwrap_or(0)
            .min(self.flat.len().saturating_sub(1));
    }
    fn path_string(&self, path: &[usize]) -> String {
        let mut names = Vec::new();
        let Some((first, rest)) = path.split_first() else {
            return String::new();
        };
        let Some(mut node) = self.roots.get(*first) else {
            return String::new();
        };
        names.push(node.name.as_str());
        for i in rest {
            let Some(next) = node.children.get(*i) else {
                break;
            };
            node = next;
            names.push(node.name.as_str());
        }
        names.join("/")
    }
    /// Number of currently visible rows.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.flat.len()
    }
    /// Slash-joined path of every visible row, top to bottom.
    #[must_use]
    pub fn visible_paths(&self) -> Vec<String> {
        self.flat
            .iter()
            .map(|f| self.path_string(&f.path))
            .collect()
    }
    /// Path of the selected row.
    #[must_use]
    pub fn selected_path(&self) -> Option<String> {
        self.flat
            .get(self.selected)
            .map(|f| self.path_string(&f.path))
    }
    /// Index of the selected visible row.
    #[must_use]
    pub fn selected_index(&self) -> usize {
        self.selected
    }
    /// Whether the folder at `path` is expanded.
    #[must_use]
    pub fn is_expanded(&self, path: &str) -> bool {
        self.flat
            .iter()
            .position(|f| self.path_string(&f.path) == path)
            .and_then(|i| self.node(&self.flat[i].path))
            .is_some_and(|n| n.folder && n.expanded)
    }
    /// Hit rectangle of a visible row after layout.
    #[must_use]
    pub fn row_bounds(&self, index: usize, ctx: &UiContext<'_>) -> Rect {
        self.list.row(index, ctx.control_height())
    }
    /// Takes the path of a file the user opened.
    pub fn take_activated(&mut self) -> Option<String> {
        self.activated.take()
    }
    /// Takes the path of a lazy folder that needs its children via [`Self::set_children`].
    pub fn take_load_requested(&mut self) -> Option<String> {
        self.load.pop_front()
    }
    /// Marks the folder at `path` as failed to load. Its row shows a warning and says why,
    /// until [`Self::set_children`] fills it or it is requested again.
    pub fn fail_load(&mut self, path: &str, reason: &str) {
        self.set_failure(path, Some(reason.to_owned()));
    }
    pub(crate) fn set_failure(&mut self, path: &str, failure: Option<String>) {
        if let Some(indices) = self.find_path(path) {
            if let Some(node) = self.node_mut(&indices) {
                node.failure = failure;
            }
        }
    }
    fn queue_load(&mut self, path: String) {
        self.set_failure(&path, None);
        if !self.load.contains(&path) {
            self.load.push_back(path);
        }
    }
    /// Supplies children for a lazy folder and shows them.
    pub fn set_children(&mut self, path: &str, children: Vec<FileNode>) {
        let Some(folder) = self.find_path(path) else {
            return;
        };
        // A refresh can put another file at the same child index. Remember names
        // before replacing the branch, and never finish a click on a different row.
        let selected = self
            .flat
            .get(self.selected)
            .filter(|f| f.path.starts_with(&folder) && f.path.len() > folder.len())
            .map(|f| self.path_string(&f.path));
        if let Some(node) = self.node_mut(&folder) {
            node.children = unique_components(children, FileNode::name);
            node.loaded = true;
            node.failure = None;
        }
        self.pressed = None;
        self.hover = None;
        self.rebuild();
        if let Some(selected) = selected {
            if !self.select_path(&selected) {
                self.select_path(path);
            }
        }
    }
    fn find_path(&self, path: &str) -> Option<Vec<usize>> {
        let mut parts = path.split('/');
        let first = parts.next()?;
        let mut idx = vec![self.roots.iter().position(|n| n.name == first)?];
        let mut node = self.roots.get(idx[0])?;
        for part in parts {
            let i = node.children.iter().position(|n| n.name == part)?;
            idx.push(i);
            node = &node.children[i];
        }
        Some(idx)
    }
    pub(crate) fn expand_selected(&mut self) {
        self.set_expanded(self.selected, true);
    }
    fn set_expanded(&mut self, row: usize, open: bool) -> bool {
        let Some(path) = self.flat.get(row).map(|f| f.path.clone()) else {
            return false;
        };
        let name = self.path_string(&path);
        let Some(node) = self.node_mut(&path) else {
            return false;
        };
        if !node.folder || node.expanded == open {
            return false;
        }
        node.expanded = open;
        let lazy = open && !node.loaded;
        self.rebuild();
        if lazy {
            self.queue_load(name);
        }
        true
    }
    fn expanded_at(&self, row: usize) -> Option<bool> {
        let n = self.node(&self.flat.get(row)?.path)?;
        n.folder.then_some(n.expanded)
    }
    fn activate(&mut self, row: usize) {
        self.selected = row;
        self.opened = self.selected_path();
        match self.expanded_at(row) {
            Some(_) if self.explorer => {
                if self
                    .flat
                    .get(row)
                    .and_then(|f| self.node(&f.path))
                    .is_some_and(|n| !n.loaded)
                {
                    if let Some(path) = self.opened.clone() {
                        self.queue_load(path);
                    }
                }
            }
            Some(open) => {
                self.set_expanded(row, !open);
            }
            None => self.activated = self.opened.clone(),
        }
    }
    fn parent_row(&self, row: usize) -> Option<usize> {
        let f = self.flat.get(row)?;
        let parent = &f.path[..f.path.len().checked_sub(1)?];
        if parent.is_empty() {
            return None;
        }
        self.flat.iter().position(|g| g.path == parent)
    }
    fn expand_siblings(&mut self) {
        let Some(f) = self.flat.get(self.selected).cloned() else {
            return;
        };
        let Some((_, parent)) = f.path.split_last() else {
            return;
        };
        let prefix = self.path_string(parent);
        let siblings = if parent.is_empty() {
            &mut self.roots
        } else {
            let Some(node) = self.node_mut(parent) else {
                return;
            };
            &mut node.children
        };
        let mut loads = Vec::new();
        let mut changed = false;
        for node in siblings.iter_mut().filter(|n| n.folder && !n.expanded) {
            node.expanded = true;
            changed = true;
            if !node.loaded {
                loads.push(if prefix.is_empty() {
                    node.name.clone()
                } else {
                    format!("{prefix}/{}", node.name)
                });
            }
        }
        // One rebuild for the whole batch; it keeps the selected path.
        if changed {
            self.rebuild();
        }
        for path in loads {
            self.queue_load(path);
        }
    }
    fn metrics(&self, ctx: &UiContext<'_>) -> (f32, f32) {
        (ctx.control_height(), ctx.theme.spacing.s1)
    }
    fn body(&self, r: Rect, ctx: &UiContext<'_>) -> Rect {
        let (_, inset) = self.metrics(ctx);
        r.inset(Insets::all(inset))
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        let (h, _) = self.metrics(ctx);
        self.list.reveal(self.selected, self.flat.len(), h);
    }
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        let i = self.list.hit(p, self.flat.len(), ctx.control_height())?;
        if self.explorer && ctx.compact && self.expanded_at(i).is_some() {
            let zone = self.chevron_zone(self.row_bounds(i, ctx), self.flat[i].depth, ctx);
            if p.x < zone.x
                || (zone.right()..zone.right() + ctx.theme.spacing.touch_gap).contains(&p.x)
            {
                return None;
            }
        }
        Some(i)
    }
    fn indent(&self, depth: usize, t: &Theme) -> f32 {
        depth as f32 * t.spacing.s4
    }
    fn chevron_zone(&self, row: Rect, depth: usize, ctx: &UiContext<'_>) -> Rect {
        let t = ctx.theme;
        if self.explorer {
            let side = if ctx.compact {
                t.control_heights.touch
            } else {
                t.control_heights.xs
            };
            // Leave enough room for a changed-file badge and a readable name.
            let cap = (row.width - side - t.type_scale.copy * 8.).max(0.);
            let indent = self.indent(depth, t).min(cap);
            return Rect::new(row.x + t.spacing.s1 + indent, row.y, side, row.height);
        }
        Rect::new(
            // Preserve room for the icon, a readable name and the trailing status.
            row.x
                + t.spacing.s2
                + self
                    .indent(depth, t)
                    .min((row.width - t.spacing.s8 * 5.).max(0.)),
            row.y,
            t.spacing.s6,
            row.height,
        )
    }
    fn is_disclosure(&self, i: usize, pos: Point, ctx: &UiContext<'_>) -> bool {
        self.expanded_at(i).is_some()
            && self
                .chevron_zone(self.row_bounds(i, ctx), self.flat[i].depth, ctx)
                .contains_half_open(pos)
    }
    fn row_name(&self, i: usize) -> String {
        let Some(node) = self.flat.get(i).and_then(|f| self.node(&f.path)) else {
            return String::new();
        };
        let name = match node.change {
            Some(c) => format!("{}, {}", node.name, c.label()),
            None => node.name.clone(),
        };
        match &node.failure {
            Some(reason) => format!("{name}, failed to load: {reason}"),
            None => name,
        }
    }
    fn row_fill(&self, i: usize, t: &Theme) -> Color {
        let p = &t.palette;
        if self.pressed == Some(i) && self.hover == Some(i) {
            p.press
        } else if self.selected == i {
            p.selected
        } else if self.hover == Some(i) {
            p.hover
        } else {
            p.surface
        }
    }
    fn draw_row(&self, c: &mut Canvas<'_>, i: usize, radii: CornerRadii, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let Some(flat) = self.flat.get(i) else {
            return;
        };
        let Some(node) = self.node(&flat.path) else {
            return;
        };
        let row = self.list.row(i, ctx.control_height());
        let fill = self.row_fill(i, t);
        let focused = self.selected == i && ctx.is_focus_visible(self.id);
        let zone = self.chevron_zone(row, flat.depth, ctx);
        if self.explorer {
            let half_gap = self.list.gap * 0.5;
            for level in 0..flat.depth {
                let guide = self.chevron_zone(row, level, ctx).center().x;
                if guide + s.s3 > zone.center().x {
                    break;
                }
                c.fill_rect(
                    Rect::new(
                        guide,
                        row.y - half_gap,
                        t.border_width(),
                        row.height + self.list.gap,
                    ),
                    p.border_subtle,
                );
            }
        }
        if fill != p.surface {
            c.fill_rounded_rect(row, radii, fill);
        }
        if focused {
            row_focus(c, row, radii, t);
        }
        if self.explorer && self.selected == i {
            let mark = Rect::new(row.x + s.s1, row.center().y - s.s2, t.focus_width, s.s4);
            c.fill_rounded_rect(mark, CornerRadii::all(t.radii.pill), p.accent_ink);
        }
        if node.folder {
            chevron(c, zone.center(), node.expanded, p.muted, t);
        }
        let icon_d = if self.explorer {
            t.control_heights.xs
        } else {
            s.s4
        };
        // Leaves have no disclosure hit target. Reclaim the extra touch inset on
        // narrow sidebars without moving a file to the left of its parent's icon.
        let icon_x = if self.explorer && ctx.compact {
            if !node.folder && row.width < t.type_scale.copy * 18. {
                zone.right() + s.touch_gap - self.indent(flat.depth, t).min(t.control_heights.xs)
            } else {
                zone.right() + s.touch_gap
            }
        } else {
            zone.right()
        };
        let bounds = Rect::new(icon_x, row.center().y - icon_d * 0.5, icon_d, icon_d);
        if self.explorer {
            draw_explorer_icon(c, bounds, &node.name, node.folder, t);
        } else {
            draw_icon(
                c,
                bounds,
                if node.folder {
                    IconName::Folder
                } else {
                    IconName::File
                },
                t.focus_width * 0.75,
                if node.folder { p.text } else { p.muted },
            );
        }
        let badge_w = s.s4 + s.s1;
        let right = row.right() - s.s2;
        let text_x = icon_x + icon_d + s.s2;
        let text_w = (right
            - text_x
            - if node.change.is_some() || node.failure.is_some() {
                // The shape cue sits one s2 before the badge, with radius s1.
                badge_w + s.s2 + s.s1 + s.s2
            } else {
                0.
            })
        .max(0.);
        let deleted = node.change == Some(FileChange::Deleted);
        let ink = if deleted { p.muted } else { p.text };
        let size = t.type_scale.copy;
        let compact = if self.explorer && !node.folder {
            short_name(&node.name, text_w, size)
        } else {
            None
        };
        label(
            c,
            Rect::new(text_x, row.y, text_w, row.height),
            compact.as_deref().unwrap_or(&node.name),
            size,
            ink,
            false,
        );
        if deleted {
            let w = font::measure_text(&node.name, size, FontWeight::Medium)
                .width
                .min(text_w);
            c.draw_line(
                Point::new(text_x, row.center().y),
                Point::new(text_x + w, row.center().y),
                t.focus_width * 0.5,
                ink,
            );
        }
        if node.failure.is_some() {
            draw_icon(
                c,
                Rect::new(right - s.s4, row.center().y - s.s2, s.s4, s.s4),
                IconName::Warning,
                t.focus_width * 0.75,
                p.danger,
            );
        } else if let Some(change) = node.change {
            let b = Rect::new(
                right - badge_w,
                row.center().y - badge_w * 0.5,
                badge_w,
                badge_w,
            );
            let ink = change.ink(t);
            let br = CornerRadii::all(t.radii.sm);
            c.fill_rounded_rect(b, br, p.surface.mix(ink, 0.12));
            c.stroke_rounded_rect(b, br, t.focus_width * 0.5, ink);
            label(
                c,
                b,
                change.letter(),
                t.type_scale.label,
                ink_or(ink, t),
                true,
            );
            // Shape cue beside the letter keeps the state legible without color.
            let m = Point::new(b.x - s.s2, b.center().y);
            match change {
                FileChange::Added => {
                    c.draw_line(
                        Point::new(m.x - s.s1, m.y),
                        Point::new(m.x + s.s1, m.y),
                        t.focus_width * 0.75,
                        ink,
                    );
                    c.draw_line(
                        Point::new(m.x, m.y - s.s1),
                        Point::new(m.x, m.y + s.s1),
                        t.focus_width * 0.75,
                        ink,
                    );
                }
                FileChange::Modified => c.fill_circle(m, s.s1, ink),
                FileChange::Deleted => {
                    c.draw_line(
                        Point::new(m.x - s.s1, m.y),
                        Point::new(m.x + s.s1, m.y),
                        t.focus_width * 0.75,
                        ink,
                    );
                }
            }
        }
    }
}
// Keep a short file extension visible when the base name needs truncation.
// The ordinary label helper handles dotfiles and exceptionally narrow slots.
pub(in crate::widgets) fn short_name(name: &str, width: f32, size: f32) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    let fits = |s: &str| font::measure_text(s, size, FontWeight::Medium).width <= width;
    if stem.is_empty() || ext.is_empty() || fits(name) {
        return None;
    }
    let mut short = String::new();
    let mut start = 0;
    // Keep the tail of the stem too, so adjacent versions remain distinguishable.
    let split = crate::text::prev_grapheme(stem, crate::text::prev_grapheme(stem, stem.len()));
    let suffix = &name[split..];
    let mut end = split;
    while start < end {
        let boundary = crate::text::clamp_to_grapheme_boundary(stem, start + (end - start) / 2);
        let next = crate::text::next_grapheme(stem, boundary);
        short.clear();
        short.push_str(&stem[..next]);
        short.push('…');
        short.push_str(suffix);
        if fits(&short) {
            start = next;
        } else {
            end = boundary;
        }
    }
    (start > 0).then(|| format!("{}…{}", stem[..start].trim_end(), suffix))
}
fn ink_or(ink: Color, t: &Theme) -> Color {
    let bg = t.palette.surface.mix(ink, 0.12);
    if ink.contrast_ratio(bg) >= 4.5 {
        ink
    } else {
        ink_on(bg, t)
    }
}

impl Widget for FileTree {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.typed.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (h, inset) = self.metrics(ctx);
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 10.,
            RowList::height(self.flat.len(), h, super::chat_kit::gap(ctx)) + inset * 2.,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.list.gap = super::chat_kit::gap(ctx);
        self.list.bounds = self.body(r, ctx);
        let (h, _) = self.metrics(ctx);
        self.list.clamp(self.flat.len(), h);
        if self.reveal_on_layout {
            self.reveal(ctx);
            self.reveal_on_layout = false;
        }
        let p = &ctx.theme.palette;
        let mut node = LayoutNode::new(self.id, "FileTree", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::Tree).named(self.name.clone()))
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface, false);
        for i in self.list.range(self.flat.len(), h) {
            let open = self.expanded_at(i);
            let mut sem = Semantics::new(AccessRole::TreeItem)
                .named(self.row_name(i))
                .with_level(self.flat[i].depth + 1)
                .with_place(i + 1, self.flat.len())
                .selected(self.selected == i);
            if let Some(open) = open {
                sem = sem.expanded(open).with_actions(&[
                    AccessActionKind::Press,
                    AccessActionKind::Focus,
                    AccessActionKind::Expand,
                    AccessActionKind::Collapse,
                ]);
            }
            node.children.push(
                LayoutNode::new(
                    self.id.derived(i as u32),
                    self.row_name(i),
                    WidgetRole::Control,
                    self.list.row(i, h),
                )
                .with_semantics(sem)
                .with_contrast(p.text, self.row_fill(i, ctx.theme), false),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        focus_ring(c, self.bounds, t.radii.lg, ctx, self.id);
        let inner = panel(c, self.bounds, t);
        let h = ctx.control_height();
        c.push_clip(self.list.bounds);
        for i in self.list.range(self.flat.len(), h) {
            self.draw_row(c, i, inner, ctx);
        }
        c.pop_clip();
        self.list.thumb(c, self.flat.len(), h, t);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let old = self.hover;
        let h = ctx.control_height();
        // No file name has a star. It opens the folders beside this one.
        let letter = self.typed.letter(e).filter(|ch| *ch != '*');
        if let Some(ch) = letter.filter(|_| ctx.is_focused(self.id)) {
            let going_on = self.typed.is_active();
            let mut typed = std::mem::take(&mut self.typed);
            let names: Vec<&str> = (self.flat.iter())
                .map(|f| self.node(&f.path).map_or("", FileNode::name))
                .collect();
            let found = typed.find(ch, self.selected, names.len(), |i| names[i]);
            self.typed = typed;
            if let Some(i) = found {
                self.selected = i;
                self.pressed = None;
                self.reveal(ctx);
            }
            let handled = going_on || found.is_some();
            return EventResponse {
                handled,
                needs_repaint: handled,
                request_tick: true,
                ..EventResponse::IGNORED
            };
        }
        if matches!(e, Event::KeyDown { .. } | Event::FocusLost) {
            self.typed.clear();
        }
        match e {
            Event::Tick { dt_ms } => return self.typed.tick(*dt_ms),
            Event::PointerMove(pos) => self.hover = self.hit(*pos, ctx),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                self.pressed = self.hover;
                if let Some(i) = self.hover {
                    self.disclosure_pressed = self.is_disclosure(i, *pos, ctx);
                    if !self.explorer {
                        self.selected = i;
                        if self.disclosure_pressed {
                            let open = self.expanded_at(i).unwrap_or(false);
                            self.set_expanded(i, !open);
                            self.pressed = None;
                        }
                    }
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        if !self.explorer {
                            self.activate(i);
                        } else if self.disclosure_pressed == self.is_disclosure(i, *pos, ctx) {
                            if self.disclosure_pressed {
                                let open = self.expanded_at(i).unwrap_or(false);
                                self.set_expanded(i, !open);
                            } else {
                                self.activate(i);
                            }
                        }
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.list.bounds.contains(*pos) => {
                if self.list.scroll_by(*delta_y, self.flat.len(), h) {
                    self.pressed = None;
                    self.hover = self.hit(*pos, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
                return EventResponse::IGNORED;
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let last = self.flat.len().saturating_sub(1);
                match key {
                    Key::ArrowDown => self.selected = (self.selected + 1).min(last),
                    Key::ArrowUp => self.selected = self.selected.saturating_sub(1),
                    Key::Home => self.selected = 0,
                    Key::End => self.selected = last,
                    Key::PageDown | Key::PageUp => {
                        let page = (((self.list.bounds.height + self.list.gap)
                            / (h + self.list.gap))
                            .floor() as usize)
                            .max(1);
                        self.selected = if *key == Key::PageDown {
                            (self.selected + page).min(last)
                        } else {
                            self.selected.saturating_sub(page)
                        };
                    }
                    Key::ArrowRight => match self.expanded_at(self.selected) {
                        Some(false) => {
                            self.set_expanded(self.selected, true);
                        }
                        Some(true)
                            if self.selected < last
                                && self.flat[self.selected + 1].depth
                                    > self.flat[self.selected].depth =>
                        {
                            self.selected += 1
                        }
                        _ => {}
                    },
                    Key::ArrowLeft => {
                        if self.expanded_at(self.selected) == Some(true) {
                            self.set_expanded(self.selected, false);
                        } else if let Some(parent) = self.parent_row(self.selected) {
                            self.selected = parent;
                        }
                    }
                    Key::Enter | Key::Character(' ') => self.activate(self.selected),
                    Key::Character('*') => self.expand_siblings(),
                    _ => return EventResponse::IGNORED,
                }
                self.pressed = None;
                self.reveal(ctx);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: old != self.hover,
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
        let Some(row) = (0..self.flat.len()).find(|&i| self.id.derived(i as u32) == target) else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        let response = match action {
            AccessAction::Press => {
                self.activate(row);
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::Expand => {
                if !self.explorer {
                    self.selected = row;
                }
                self.set_expanded(row, true);
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::Collapse => {
                if !self.explorer {
                    self.selected = row;
                }
                self.set_expanded(row, false);
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::Focus => {
                self.selected = row;
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            _ => EventResponse::IGNORED,
        };
        self.reveal(ctx);
        response
    }
}

/// Draws a folder or extension-specific file symbol, centered and scaled
/// inside `bounds`. The same 24-unit vector artwork is used at every size.
pub fn draw_explorer_icon(
    c: &mut Canvas<'_>,
    bounds: Rect,
    name: &str,
    folder: bool,
    theme: &Theme,
) {
    use crate::theme_presets::data_color;
    let unit = bounds.width.min(bounds.height) / 24.;
    if unit <= 0. {
        return;
    }
    let p = theme.palette;
    let pt = |x: f32, y: f32| {
        Point::new(
            bounds.center().x + (x - 12.) * unit,
            bounds.center().y + (y - 12.) * unit,
        )
    };
    let box_at = |x, y, w: f32, h: f32| Rect::new(pt(x, y).x, pt(x, y).y, w * unit, h * unit);
    let corners = CornerRadii::all(theme.radii.xs * 0.5 * unit);
    if folder {
        // The tab, paper lip and front panel have separate silhouettes even at 1x.
        let blue = data_color(theme, 0);
        let back = blue.mix(p.text, 0.24);
        c.fill_rounded_rect(box_at(1., 3.75, 10., 6.), corners, back);
        c.fill_rounded_rect(box_at(1., 5.5, 22., 15.), corners, back);
        c.fill_rounded_rect(
            box_at(2.5, 7., 19., 10.),
            corners.inner(unit),
            p.surface.mix(blue, 0.17),
        );
        c.fill_rounded_rect(box_at(1., 8.5, 22., 12.), corners, blue);
        c.draw_line(
            pt(3., 9.15),
            pt(21., 9.15),
            unit * 0.75,
            blue.mix(p.surface, 0.32),
        );
        return;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    let is = |list: &[&str]| list.iter().any(|item| ext.eq_ignore_ascii_case(item));
    enum Symbol {
        Photo,
        Code,
        Audio,
        Movie,
        Sheet,
        Book,
        Archive,
        Document,
    }
    let (glyph, color) = if is(&[
        "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "tiff", "bmp", "svg", "psd",
    ]) {
        (Symbol::Photo, data_color(theme, 6))
    } else if is(&[
        "rs", "js", "ts", "jsm", "tsx", "jsx", "html", "css", "go", "py", "java", "cpp", "c", "h",
        "swift", "kt", "sh", "rb", "json", "toml", "yaml", "yml", "xml",
    ]) {
        (Symbol::Code, data_color(theme, 1))
    } else if is(&["mp3", "m4a", "wav", "flac", "aiff", "ogg"]) {
        (Symbol::Audio, data_color(theme, 4))
    } else if is(&["mp4", "mov", "webm", "avi", "mkv"]) {
        (Symbol::Movie, data_color(theme, 6))
    } else if is(&["csv", "tsv", "xls", "xlsx", "numbers", "sqlite", "db"]) {
        (Symbol::Sheet, data_color(theme, 5))
    } else if is(&["pdf", "epub", "ppt", "pptx", "key"]) {
        (Symbol::Book, data_color(theme, 7))
    } else if is(&["zip", "tar", "gz", "rar", "7z", "dmg"]) {
        (Symbol::Archive, data_color(theme, 3))
    } else {
        (
            Symbol::Document,
            if is(&["md", "txt", "doc", "docx", "rtf", "pages"]) {
                data_color(theme, 0)
            } else {
                p.muted
            },
        )
    };
    let page = box_at(3.5, 1.5, 17., 21.);
    let stock = color.mix(p.surface, 0.91);
    c.fill_rounded_rect(page, corners, stock);
    c.stroke_rounded_rect(page, corners, unit, color);
    // Folded top corner.
    c.fill_rounded_rect(
        box_at(15., 1.5, 5.5, 5.5),
        CornerRadii {
            top_left: 0.,
            top_right: corners.top_right,
            bottom_left: corners.bottom_left,
            bottom_right: 0.,
        },
        color.mix(p.surface, 0.34),
    );
    let stroke = |c: &mut Canvas<'_>, points: &[(f32, f32)]| {
        for pair in points.windows(2) {
            c.draw_line(
                pt(pair[0].0, pair[0].1),
                pt(pair[1].0, pair[1].1),
                unit * 1.6,
                color,
            )
        }
    };
    match glyph {
        Symbol::Photo => {
            c.fill_circle(pt(8.5, 9.), unit * 1.5, color);
            stroke(
                c,
                &[(6.5, 17.), (10., 13.), (12., 15.), (15., 11.), (17.5, 15.)],
            );
        }
        Symbol::Code => {
            stroke(c, &[(9., 10.), (6.5, 13.), (9., 16.)]);
            stroke(c, &[(15., 10.), (17.5, 13.), (15., 16.)]);
            stroke(c, &[(13., 9.), (11., 17.)]);
        }
        Symbol::Audio => {
            for (x, h) in [(7., 1.5), (9.5, 4.), (12., 2.5), (14.5, 5.), (17., 1.)] {
                stroke(c, &[(x, 13. - h), (x, 13. + h)]);
            }
        }
        Symbol::Movie => stroke(c, &[(10., 9.), (16., 13.), (10., 17.), (10., 9.)]),
        Symbol::Sheet => {
            for (x, h) in [(8., 5.), (12., 9.), (16., 7.)] {
                c.fill_rounded_rect(
                    box_at(x - 1.25, 17. - h, 2.5, h),
                    corners.inner(unit),
                    color,
                );
            }
        }
        Symbol::Book => {
            stroke(c, &[(7., 9.), (17., 9.)]);
            stroke(c, &[(7., 12.), (13., 12.)]);
            c.fill_rounded_rect(box_at(6.5, 15., 11., 3.), corners.inner(unit), color);
        }
        Symbol::Archive => {
            for i in 0..5 {
                let x = if i % 2 == 0 { 11. } else { 13. };
                let y = 5. + i as f32 * 2.;
                stroke(c, &[(x - 0.75, y), (x + 0.75, y)]);
            }
            c.stroke_rounded_rect(
                box_at(10., 15., 4., 4.),
                corners.inner(unit),
                unit * 1.25,
                color,
            );
        }
        Symbol::Document => {
            for (y, right) in [(9., 16.), (13., 16.), (17., 12.)] {
                stroke(c, &[(8., y), (right, y)]);
            }
        }
    }
}
