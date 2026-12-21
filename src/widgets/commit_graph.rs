//! Git history list with lane rails, merge and bot nodes, type and tag chips,
//! author, time, short id and line counts. Selection supports single, range
//! and toggle picks; rows are virtualised, so history of any length is cheap.

use super::{
    card::{focus, ink},
    code_surface::{ScrollPane, mono},
    copy_size,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayoutNode, Modifiers, MouseButton, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font,
    graph::{Commit, GraphRow, Half, LaneBuilder, Segment},
    input::CursorIcon,
    layout_engine::ScrollAxes,
    theme_presets::data_color,
    untrusted::display_text,
    widget::keyboard_action,
};
use std::{cell::Cell, collections::BTreeSet, ops::Range};

/// Lanes beyond this share the last rail column.
const MAX_LANES: usize = 8;
/// Number of distinct rail colours before they repeat.
const RAIL_COLORS: usize = 5;
const CURVE_STEPS: usize = 8;

/// Commit history with a lane graph.
///
/// Pointer: click selects, Shift+click extends from the anchor, Primary+click
/// toggles, double-click activates, the footer row requests more history.
/// Keyboard (focused): Up/Down move, Shift extends, Home/End/PageUp/PageDown
/// jump, Enter activates, Primary+A selects all, Escape keeps only the active
/// row. Typing a filter hides the rails because rows are no longer adjacent.
pub struct CommitGraph {
    id: WidgetId,
    bounds: Rect,
    commits: Vec<Commit>,
    rows: Vec<GraphRow>,
    builder: LaneBuilder,
    max_lanes: usize,
    filter: String,
    /// Commit indices shown, in order.
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    /// Visible position where range selection starts.
    anchor: Option<usize>,
    /// Visible position of the keyboard cursor; `visible.len()` is the footer.
    active: Option<usize>,
    hovered: Option<usize>,
    has_more: bool,
    pane: ScrollPane,
    row_h: f32,
    changed: bool,
    /// Id of the activated commit; positions shift when history is replaced.
    activated: Option<String>,
    load_more: bool,
    painted: Cell<usize>,
}

impl CommitGraph {
    /// A graph of `commits`, newest first.
    #[must_use]
    pub fn new(commits: Vec<Commit>) -> Self {
        let mut g = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            commits: Vec::new(),
            rows: Vec::new(),
            builder: LaneBuilder::new(),
            max_lanes: 1,
            filter: String::new(),
            visible: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            hovered: None,
            has_more: false,
            pane: ScrollPane::new(),
            row_h: 0.,
            changed: false,
            activated: None,
            load_more: false,
            painted: Cell::new(0),
        };
        g.append(commits);
        g
    }

    /// Shows a footer row that asks for more history.
    #[must_use]
    pub fn with_has_more(mut self, has_more: bool) -> Self {
        self.has_more = has_more;
        self
    }

    /// Whether older history can still be loaded.
    pub fn set_has_more(&mut self, has_more: bool) {
        self.has_more = has_more;
    }

    /// Adds older commits after the existing ones.
    pub fn append(&mut self, commits: Vec<Commit>) {
        for c in commits {
            let row = self.builder.push(&c);
            self.max_lanes = self.max_lanes.max(row.width);
            self.rows.push(row);
            self.commits.push(c);
        }
        self.refilter();
    }

    /// Replaces the history and clears the selection.
    pub fn set_commits(&mut self, commits: Vec<Commit>) {
        self.commits.clear();
        self.rows.clear();
        self.builder = LaneBuilder::new();
        self.max_lanes = 1;
        self.selected.clear();
        self.anchor = None;
        self.active = None;
        self.hovered = None;
        self.visible.clear();
        self.changed = true;
        self.pane.set_offset(0., 0.);
        self.append(commits);
    }

    /// Hides commits whose subject, author, id or tags lack `filter`
    /// (case-insensitive). An empty filter shows everything with rails.
    pub fn set_filter(&mut self, filter: &str) {
        if self.filter != filter {
            self.filter = filter.to_owned();
            self.refilter();
        }
    }

    fn refilter(&mut self) {
        // The anchor and cursor are positions in `visible`: note their commits.
        let commit_at = |pos: Option<usize>| pos.and_then(|p| self.visible.get(p)).copied();
        let (anchor, active) = (commit_at(self.anchor), commit_at(self.active));
        let q = self.filter.trim().to_lowercase();
        self.visible = if q.is_empty() {
            (0..self.commits.len()).collect()
        } else {
            (0..self.commits.len())
                .filter(|&i| {
                    let c = &self.commits[i];
                    [c.subject.as_str(), &c.author, &c.id]
                        .into_iter()
                        .chain(c.tags.iter().map(String::as_str))
                        .any(|f| f.to_lowercase().contains(&q))
                })
                .collect()
        };
        let shown = &self.visible;
        let place = |commit: usize| shown.binary_search(&commit).ok();
        self.anchor = anchor.and_then(place);
        self.active = match active {
            Some(commit) => place(commit),
            // The footer row, which appended history may now fill.
            None => self.active.map(|a| a.min(shown.len())),
        };
        self.hovered = None;
    }

    /// Commits loaded so far.
    #[must_use]
    pub fn commits(&self) -> &[Commit] {
        &self.commits
    }

    /// Lane layout of the loaded commits.
    #[must_use]
    pub fn graph_rows(&self) -> &[GraphRow] {
        &self.rows
    }

    /// Number of rows passing the filter.
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// Ids of selected commits, newest first.
    #[must_use]
    pub fn selected_ids(&self) -> Vec<&str> {
        self.selected
            .iter()
            .map(|&i| self.commits[i].id.as_str())
            .collect()
    }

    /// Selects only the commit with `id`, scrolling it into view. Returns
    /// `false` when it is not loaded or filtered out.
    pub fn select(&mut self, id: &str) -> bool {
        let Some(pos) = self.visible.iter().position(|&i| self.commits[i].id == id) else {
            return false;
        };
        self.pick(pos, Modifiers::default());
        self.ensure_visible(pos);
        true
    }

    /// Id of the keyboard cursor row, if it is a commit.
    #[must_use]
    pub fn active_id(&self) -> Option<&str> {
        self.visible
            .get(self.active?)
            .map(|&i| self.commits[i].id.as_str())
    }

    /// True once after the selection changed.
    pub fn take_selection_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Id of a commit activated by double-click or Enter, once.
    pub fn take_activated(&mut self) -> Option<String> {
        self.activated.take()
    }

    /// True once after the user asked for older history.
    pub fn take_load_more(&mut self) -> bool {
        std::mem::take(&mut self.load_more)
    }

    /// Rows painted by the last paint, for virtualisation checks.
    #[must_use]
    pub fn painted_rows(&self) -> usize {
        self.painted.get()
    }

    /// Current scroll offset.
    #[must_use]
    pub fn scroll_offset(&self) -> Point {
        self.pane.offset()
    }

    // ---- geometry -----------------------------------------------------------

    /// Accessibility id of the row at visible position `pos`.
    fn row_node(&self, pos: usize) -> WidgetId {
        self.id
            .derived(self.visible.get(pos).map_or(u32::MAX, |&i| i as u32))
    }

    /// Nodes for the rows in view, so assistive technology can read and pick them.
    fn row_nodes(&self) -> Vec<LayoutNode> {
        let v = self.pane.viewport;
        let oy = self.pane.offset().y;
        self.row_range()
            .map(|pos| {
                let (name, selected) = match self.visible.get(pos) {
                    Some(&i) => {
                        let c = &self.commits[i];
                        let parts = [c.subject.as_str(), &c.author, &c.when, c.short_id()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(", ");
                        (
                            display_text(&parts).into_owned(),
                            self.selected.contains(&i),
                        )
                    }
                    None => ("Load more history".to_owned(), false),
                };
                let top = v.y + pos as f32 * self.row_h - oy;
                let bounds = Rect::new(v.x, top, v.width, self.row_h);
                LayoutNode::new(self.row_node(pos), &name, WidgetRole::Text, bounds).with_semantics(
                    Semantics::new(AccessRole::ListBoxOption)
                        .named(name)
                        .selected(selected)
                        .with_actions(&[AccessActionKind::Press]),
                )
            })
            .collect()
    }

    fn row_count(&self) -> usize {
        self.visible.len() + usize::from(self.has_more)
    }

    fn lane_w(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s3 + ctx.theme.spacing.s0_5
    }

    fn rails_shown(&self) -> bool {
        self.filter.trim().is_empty()
    }

    fn rail_w(&self, ctx: &UiContext<'_>) -> f32 {
        if self.rails_shown() {
            self.max_lanes.min(MAX_LANES) as f32 * self.lane_w(ctx) + ctx.theme.spacing.s2
        } else {
            0.
        }
    }

    fn row_range(&self) -> Range<usize> {
        let v = self.pane.viewport;
        if self.row_h <= 0. {
            return 0..0;
        }
        let top = self.pane.offset().y;
        let first = (top / self.row_h).floor() as usize;
        let last = ((top + v.height) / self.row_h).ceil() as usize;
        first.min(self.row_count())..last.min(self.row_count())
    }

    fn row_at(&self, p: Point) -> Option<usize> {
        let v = self.pane.viewport;
        if !v.contains_half_open(p) || self.row_h <= 0. {
            return None;
        }
        let i = ((p.y - v.y + self.pane.offset().y) / self.row_h) as usize;
        (i < self.row_count()).then_some(i)
    }

    fn ensure_visible(&mut self, pos: usize) {
        let top = pos as f32 * self.row_h;
        let o = self.pane.offset();
        let h = self.pane.viewport.height;
        if top < o.y {
            self.pane.set_offset(o.x, top);
        } else if top + self.row_h > o.y + h {
            self.pane.set_offset(o.x, top + self.row_h - h);
        }
    }

    // ---- selection ----------------------------------------------------------

    fn set_selection(&mut self, new: BTreeSet<usize>) {
        if new != self.selected {
            self.selected = new;
            self.changed = true;
        }
    }

    fn pick(&mut self, pos: usize, m: Modifiers) {
        let Some(&idx) = self.visible.get(pos) else {
            return;
        };
        if m.shift {
            let a = self.anchor.unwrap_or(pos);
            let (lo, hi) = (a.min(pos), a.max(pos));
            let set = self.visible[lo..=hi].iter().copied().collect();
            self.set_selection(set);
        } else if m.primary() {
            let mut set = self.selected.clone();
            if !set.remove(&idx) {
                set.insert(idx);
            }
            self.set_selection(set);
            self.anchor = Some(pos);
        } else {
            self.set_selection(BTreeSet::from([idx]));
            self.anchor = Some(pos);
        }
        self.active = Some(pos);
    }

    fn activate(&mut self, pos: usize) {
        match self.visible.get(pos) {
            Some(&i) => self.activated = Some(self.commits[i].id.clone()),
            None if self.has_more && pos == self.visible.len() => self.load_more = true,
            None => {}
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) -> bool {
        let last = self.row_count().saturating_sub(1);
        let page = ((self.pane.viewport.height / self.row_h.max(1.)) as usize)
            .saturating_sub(1)
            .max(1);
        let from = self.active.unwrap_or(0);
        let to = match key {
            Key::ArrowDown => {
                if self.active.is_some() {
                    from + 1
                } else {
                    0
                }
            }
            Key::ArrowUp => from.saturating_sub(1),
            Key::PageDown => from + page,
            Key::PageUp => from.saturating_sub(page),
            Key::Home => 0,
            Key::End => last,
            Key::Enter => {
                if let Some(a) = self.active {
                    self.activate(a);
                }
                return true;
            }
            Key::Character(c) if m.primary() && c.eq_ignore_ascii_case(&'a') => {
                let all = self.visible.iter().copied().collect();
                self.set_selection(all);
                return true;
            }
            Key::Escape => {
                let keep = self.active.and_then(|a| self.visible.get(a)).copied();
                if self.selected.len() > 1 {
                    self.set_selection(keep.into_iter().collect());
                    return true;
                }
                return false;
            }
            _ => return false,
        };
        if self.row_count() == 0 {
            return true;
        }
        let to = to.min(last);
        if to < self.visible.len() {
            self.pick(
                to,
                Modifiers {
                    shift: m.shift,
                    ..Modifiers::default()
                },
            );
        } else {
            self.active = Some(to);
        }
        self.ensure_visible(to);
        true
    }
}

// ---- painting helpers ---------------------------------------------------------

fn fit(text: &str, size: f32, weight: FontWeight, max: f32) -> String {
    if max <= 0. {
        return String::new();
    }
    if font::measure_text(text, size, weight).width <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if font::measure_text(&s, size, weight).width <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

fn smooth(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

impl CommitGraph {
    fn lane_x(&self, ctx: &UiContext<'_>, lane: usize) -> f32 {
        let pad = ctx.theme.spacing.s2;
        self.pane.viewport.x
            + pad
            + lane.min(MAX_LANES - 1) as f32 * self.lane_w(ctx)
            + self.lane_w(ctx) * 0.5
    }

    fn rail_color(&self, ctx: &UiContext<'_>, index: usize, bg: Color) -> Color {
        let c = data_color(ctx.theme, index % RAIL_COLORS);
        if c.contrast_ratio(bg) >= 3. {
            c
        } else {
            ctx.theme.palette.muted
        }
    }

    fn paint_segment(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        s: Segment,
        top: f32,
        bg: Color,
    ) {
        let mid = top + self.row_h * 0.5;
        let (y0, y1) = match s.half {
            Half::Top => (top, mid),
            Half::Bottom => (mid, top + self.row_h),
            Half::Full => (top, top + self.row_h),
        };
        let (x0, x1) = (self.lane_x(ctx, s.from), self.lane_x(ctx, s.to));
        let color = self.rail_color(ctx, s.color, bg);
        let w = ctx.theme.focus_width.max(1.5);
        if (x0 - x1).abs() < 0.01 {
            c.draw_line(Point::new(x0, y0), Point::new(x1, y1), w, color);
            return;
        }
        let mut prev = Point::new(x0, y0);
        for k in 1..=CURVE_STEPS {
            let t = k as f32 / CURVE_STEPS as f32;
            let next = Point::new(x0 + (x1 - x0) * smooth(t), y0 + (y1 - y0) * t);
            c.draw_line(prev, next, w, color);
            prev = next;
        }
    }

    fn paint_node(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        commit: &Commit,
        row: &GraphRow,
        top: f32,
        bg: Color,
    ) {
        let r = (self.row_h / 14.).clamp(3.5, 5.);
        let center = Point::new(self.lane_x(ctx, row.lane), top + self.row_h * 0.5);
        let color = self.rail_color(ctx, row.color, bg);
        if commit.is_merge() {
            c.fill_circle(center, r + 0.5, color);
            c.fill_circle(center, r - 1.5, bg);
        } else if commit.automated {
            c.fill_circle(center, r * 0.7, color.with_alpha(0.55));
        } else {
            c.fill_circle(center, r, color);
        }
    }

    fn paint_row(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        pos: usize,
        top: f32,
        focused: bool,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let v = self.pane.viewport;
        let area = Rect::new(v.x, top, v.width, self.row_h);
        if pos == self.visible.len() {
            let hot = self.hovered == Some(pos);
            if hot {
                c.fill_rect(area, p.hover);
            }
            let size = t.type_scale.label;
            let label = "Load more commits";
            let m = font::measure_text(label, size, FontWeight::Medium);
            let bg = if hot { p.hover } else { p.surface_sunken };
            c.draw_text(
                label,
                Point::new(
                    v.x + (v.width - m.width) * 0.5,
                    top + (self.row_h - m.height) * 0.5,
                ),
                size,
                FontWeight::Medium,
                ink(p.accent_ink, bg, t),
            );
            if focused && self.active == Some(pos) {
                focus(
                    c,
                    area.inset(crate::Insets::all(t.focus_offset + t.focus_width)),
                    CornerRadii::all(t.radii.sm),
                    t,
                );
            }
            return;
        }
        let idx = self.visible[pos];
        let commit = &self.commits[idx];
        let chosen = self.selected.contains(&idx);
        let bg = if chosen {
            p.selected
        } else if self.hovered == Some(pos) {
            p.hover
        } else {
            p.surface_sunken
        };
        c.fill_rect(area, bg);
        c.fill_rect(
            Rect::new(v.x, top + self.row_h - 1., v.width, 1.),
            p.border_subtle,
        );
        let rails = self.rails_shown();
        if rails {
            let row = &self.rows[idx];
            for &s in &row.segments {
                self.paint_segment(c, ctx, s, top, bg);
            }
            self.paint_node(c, ctx, commit, row, top, bg);
        }
        let pad = t.spacing.s3;
        let x0 = v.x + if rails { self.rail_w(ctx) } else { 0. } + pad;
        let right = v.right() - pad - t.spacing.s2;
        let (s1, s2) = (copy_size(ctx), t.type_scale.label);
        let (h1, h2) = (font::line_height(s1), font::line_height(s2));
        let gap = t.spacing.s0_5;
        let y1 = top + (self.row_h - h1 - h2 - gap) * 0.5;
        let y2 = y1 + h1 + gap;
        c.push_clip(area);
        // Line 1: type chip, subject, tags on the right.
        let cy1 = y1 + h1 * 0.5;
        let mut x = x0;
        let mut subject = commit.subject.as_str();
        if let Some(kind) = commit.kind() {
            let fg = match kind {
                "feat" => p.success,
                "fix" => p.danger,
                "perf" | "refactor" => p.info,
                _ => p.muted,
            };
            draw_chip(c, ctx, kind, fg, Point::new(x, cy1), bg);
            x += chip_width(ctx, kind) + t.spacing.s2;
            subject = commit
                .subject
                .split_once(':')
                .map_or(subject, |(_, rest)| rest.trim_start());
        }
        let mut tag_x = right;
        let min_subject = (right - x) * 0.4;
        for tag in commit.tags.iter().rev() {
            let w = chip_width(ctx, tag);
            if tag_x - w - gap < x + min_subject {
                break;
            }
            tag_x -= w;
            draw_chip(c, ctx, tag, p.accent_ink, Point::new(tag_x, cy1), bg);
            tag_x -= t.spacing.s1;
        }
        let text = fit(subject, s1, FontWeight::Medium, tag_x - x - t.spacing.s2);
        c.draw_text(
            &text,
            Point::new(x, y1),
            s1,
            FontWeight::Medium,
            ink(p.text, bg, t),
        );
        // Line 2: author and time, short id, line counts on the right.
        let mut stats_w = 0.;
        let stats: Vec<(String, Color)> = [
            commit.additions.map(|n| (format!("+{n}"), p.success)),
            commit.deletions.map(|n| (format!("\u{2212}{n}"), p.danger)),
        ]
        .into_iter()
        .flatten()
        .collect();
        for (s, _) in &stats {
            stats_w += font::measure_text(s, s2, FontWeight::Regular).width + t.spacing.s2;
        }
        let mut sx = right - stats_w;
        for (s, col) in &stats {
            c.draw_text(
                s,
                Point::new(sx, y2),
                s2,
                FontWeight::Regular,
                ink(*col, bg, t),
            );
            sx += font::measure_text(s, s2, FontWeight::Regular).width + t.spacing.s2;
        }
        let sha = commit.short_id();
        let sha_w = mono(|| font::measure_text(sha, s2, FontWeight::Regular).width);
        let meta = [commit.author.as_str(), commit.when.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  \u{b7}  ");
        let room = right - stats_w - x0 - sha_w - t.spacing.s3;
        let meta = fit(&meta, s2, FontWeight::Regular, room);
        let mw = font::measure_text(&meta, s2, FontWeight::Regular).width;
        let muted = ink(p.muted, bg, t);
        c.draw_text(&meta, Point::new(x0, y2), s2, FontWeight::Regular, muted);
        let sha_x = x0 + mw + if meta.is_empty() { 0. } else { t.spacing.s3 };
        if sha_x + sha_w <= right - stats_w {
            mono(|| c.draw_text(sha, Point::new(sha_x, y2), s2, FontWeight::Regular, muted));
        }
        c.pop_clip();
        if focused && self.active == Some(pos) {
            focus(
                c,
                area.inset(crate::Insets::all(t.focus_offset + t.focus_width)),
                CornerRadii::all(t.radii.sm),
                t,
            );
        }
    }
}

/// Width of a pill holding `text`.
fn chip_width(ctx: &UiContext<'_>, text: &str) -> f32 {
    let t = ctx.theme;
    font::measure_text(text, t.type_scale.meta, FontWeight::Medium).width + t.spacing.s2 * 1.5
}

/// Draws a pill holding `text` with its left edge at `at.x` and middle at `at.y`.
fn draw_chip(c: &mut Canvas<'_>, ctx: &UiContext<'_>, text: &str, fg: Color, at: Point, bg: Color) {
    let t = ctx.theme;
    let size = t.type_scale.meta;
    let tw = font::measure_text(text, size, FontWeight::Medium);
    let tint = bg.mix(fg, 0.12);
    let rect = Rect::new(
        at.x,
        at.y - (tw.height + t.spacing.s1) * 0.5,
        chip_width(ctx, text),
        tw.height + t.spacing.s1,
    );
    c.fill_rounded_rect(rect, CornerRadii::all(t.radii.sm), tint);
    c.draw_text(
        text,
        Point::new(at.x + t.spacing.s2 * 0.75, at.y - tw.height * 0.5),
        size,
        FontWeight::Medium,
        ink(fg, tint, t),
    );
}

impl Widget for CommitGraph {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            t.control_heights.md * 16.
        };
        let row = self.row_height(ctx);
        let h = if c.max_height.is_finite() {
            c.max_height
        } else {
            row * self.row_count().max(1) as f32
        };
        c.constrain(Size::new(w, h))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.row_h = self.row_height(ctx);
        let viewport = r.inset(crate::Insets::all(ctx.theme.focus_width * 0.5));
        let content = Size::new(viewport.width, self.row_count() as f32 * self.row_h);
        self.pane.configure(viewport, content, ctx);
        let p = &ctx.theme.palette;
        LayoutNode::new(self.id, "CommitGraph", WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::ListBox).named("Commit history"))
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface_sunken, false)
            .with_children(self.row_nodes())
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let row = (0..self.row_count()).find(|&pos| self.row_node(pos) == target);
        let (AccessAction::Press, Some(pos)) = (action, row) else {
            return keyboard_action(self, target, action, ctx);
        };
        if pos < self.visible.len() {
            self.pick(pos, Modifiers::default());
            self.ensure_visible(pos);
        } else {
            self.load_more = true;
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        c.push_clip(self.bounds);
        c.fill_rect(self.bounds, p.surface_sunken);
        let v = self.pane.viewport;
        c.push_clip(v);
        let range = self.row_range();
        self.painted.set(range.len());
        if self.row_count() == 0 {
            let text = if self.commits.is_empty() {
                "No commits"
            } else {
                "No matching commits"
            };
            let size = copy_size(ctx);
            let m = font::measure_text(text, size, FontWeight::Regular);
            c.draw_text(
                text,
                Point::new(v.x + (v.width - m.width) * 0.5, v.y + t.spacing.s6),
                size,
                FontWeight::Regular,
                ink(p.muted, p.surface_sunken, t),
            );
        }
        let oy = self.pane.offset().y;
        let focused = ctx.is_focus_visible(self.id);
        for pos in range {
            self.paint_row(c, ctx, pos, v.y + pos as f32 * self.row_h - oy, focused);
        }
        c.pop_clip();
        self.pane.paint(c, ctx);
        c.stroke_rounded_rect(self.bounds, CornerRadii::all(t.radii.sm), 1., p.border);
        c.pop_clip();
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        if let Some(changed) = self.pane.handle(
            e,
            ScrollAxes {
                horizontal: false,
                vertical: true,
            },
        ) {
            if matches!(e, Event::PointerDown { .. }) {
                return EventResponse {
                    request_focus: true,
                    ..repaint
                };
            }
            return EventResponse {
                handled: true,
                needs_repaint: changed,
                ..EventResponse::IGNORED
            };
        }
        match e {
            Event::PointerMove(p) => {
                let row = self.row_at(*p);
                let moved = row != self.hovered;
                self.hovered = row;
                EventResponse {
                    needs_repaint: moved,
                    cursor: row.map(|_| CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => match self.row_at(*pos) {
                Some(i) if i == self.visible.len() => {
                    self.active = Some(i);
                    self.load_more = true;
                    EventResponse {
                        request_focus: true,
                        ..repaint
                    }
                }
                Some(i) => {
                    self.pick(i, *modifiers);
                    EventResponse {
                        request_focus: true,
                        ..repaint
                    }
                }
                None => EventResponse::IGNORED,
            },
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count: 2,
                ..
            } => match self.row_at(*pos) {
                Some(i) => {
                    self.activate(i);
                    repaint
                }
                None => EventResponse::IGNORED,
            },
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if self.key(*key, *modifiers) {
                    repaint
                } else {
                    EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
}

impl CommitGraph {
    fn row_height(&self, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let text = font::line_height(copy_size(ctx))
            + font::line_height(t.type_scale.label)
            + t.spacing.s0_5;
        (text + t.spacing.s3 * 2.).max(ctx.control_height())
    }
}
