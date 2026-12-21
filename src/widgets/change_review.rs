//! File-level code review with accessible, wrapping, unified diffs.
//! Supply one contiguous excerpt per file. Place the widget in a scrollable view
//! when the expanded content may exceed the available height.
use super::{
    IconName,
    agent::kit::{chevron, panel},
    draw_icon, label, line_label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    text::{TextLayout, WrapMode},
};
use std::{cell::RefCell, collections::HashMap, ops::Range, sync::Arc};

/// Line nodes exposed one per line, past this count neighbouring lines share a node.
const LINE_NODES: usize = 500;
/// Measured widths kept at once: a scrolling host may measure with and without its bar.
const PLANS: usize = 2;

/// Everything the wrapped geometry depends on, as float bits.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PlanKey {
    revision: u64,
    fonts: u64,
    metrics: [u32; 15],
}

/// Source text without a diff marker or trailing newline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewLine {
    /// Unchanged line, advancing both old and new line numbers.
    Context(String),
    /// Insertion, advancing only the new line number.
    Added(String),
    /// Deletion, advancing only the old line number.
    Removed(String),
}

impl ReviewLine {
    fn parts<'a>(&'a self, t: &Theme) -> (&'static str, &'a str, Color) {
        match self {
            Self::Context(s) => ("", s, t.palette.muted),
            Self::Added(s) => ("+", s, t.palette.success),
            Self::Removed(s) => ("−", s, t.palette.danger),
        }
    }
}

/// A file identified by its full repository-relative path.
#[derive(Clone, Debug)]
pub struct ReviewFile {
    path: String,
    lines: Vec<ReviewLine>,
    start: (usize, usize),
    counts: (usize, usize),
    expanded: bool,
    reviewed: bool,
}

impl ReviewFile {
    /// Creates a collapsed, unreviewed change starting at line one.
    #[must_use]
    pub fn new(path: impl Into<String>, lines: Vec<ReviewLine>) -> Self {
        let counts = (
            lines
                .iter()
                .filter(|l| matches!(l, ReviewLine::Added(_)))
                .count(),
            lines
                .iter()
                .filter(|l| matches!(l, ReviewLine::Removed(_)))
                .count(),
        );
        Self {
            path: path.into(),
            lines,
            start: (1, 1),
            counts,
            expanded: false,
            reviewed: false,
        }
    }
    /// Sets the old and new starting line numbers for a partial diff.
    #[must_use]
    pub fn with_start(mut self, old: usize, new: usize) -> Self {
        self.start = (old, new);
        self
    }
    /// Sets the initial disclosure state.
    #[must_use]
    pub fn with_expanded(mut self, open: bool) -> Self {
        self.expanded = open;
        self
    }
    /// Restores the review mark from the host.
    #[must_use]
    pub fn with_reviewed(mut self, reviewed: bool) -> Self {
        self.reviewed = reviewed;
        self
    }
    /// Full path used as identity across updates.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
    /// Insertions and deletions, excluding context.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        self.counts
    }
    /// Whether this excerpt is currently visible.
    #[must_use]
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }
    /// Whether this version has been checked off.
    #[must_use]
    pub fn is_reviewed(&self) -> bool {
        self.reviewed
    }
}

/// A user-initiated review change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeReviewEvent {
    /// The disclosure button was toggled.
    Expanded {
        /// File identity.
        path: String,
        /// New disclosure state.
        expanded: bool,
    },
    /// The checkbox changed. Marking reviewed folds the file, clearing it reopens the file.
    Reviewed {
        /// File identity.
        path: String,
        /// New review state.
        reviewed: bool,
    },
}

struct Line {
    rect: Rect,
    number: String,
    gutter: f32,
    text: TextLayout,
}

struct Row {
    disclosure: Rect,
    check: Rect,
    lines: Vec<Line>,
}

#[derive(Default)]
struct Plan {
    header: Rect,
    rows: Vec<Row>,
    height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    index: usize,
    check: bool,
}

/// A review checklist for agent edits. Up/Down moves between files. Left/Right
/// folds or unfolds. Enter toggles the diff and Space toggles the reviewed mark.
/// Read [Self::take_event] after each interaction to persist changes in the host.
pub struct ChangeReview {
    id: WidgetId,
    files: Vec<ReviewFile>,
    bounds: Rect,
    /// Geometry of the last layout, relative to the top left of `bounds`.
    plan: Arc<Plan>,
    plans: RefCell<Vec<(PlanKey, Arc<Plan>)>>,
    revision: u64,
    active: usize,
    hover: Option<Target>,
    pressed: Option<Target>,
    event: Option<ChangeReviewEvent>,
    disabled: bool,
    tab_entry: bool,
}

impl ChangeReview {
    /// Builds a review of files with distinct paths.
    #[must_use]
    pub fn new(files: Vec<ReviewFile>) -> Self {
        Self {
            id: WidgetId::next(),
            files,
            bounds: Rect::ZERO,
            plan: Arc::default(),
            plans: RefCell::default(),
            revision: 0,
            active: 0,
            hover: None,
            pressed: None,
            event: None,
            disabled: false,
            tab_entry: false,
        }
    }
    /// Captures Tab for keyboard entry when used as the sole control in a
    /// window. Leave this off when the parent manages Tab traversal.
    #[must_use]
    pub fn with_tab_entry(mut self, enabled: bool) -> Self {
        self.tab_entry = enabled;
        self
    }
    /// Reconciles edits by unique path. Preserves unchanged files and reopens
    /// previously reviewed files if the excerpt changes. Relayout after updates.
    pub fn set_files(&mut self, mut files: Vec<ReviewFile>) {
        let old: HashMap<_, _> = self.files.iter().map(|f| (f.path.as_str(), f)).collect();
        let selected = self.files.get(self.active).map(ReviewFile::path);
        self.active = 0;
        for (index, f) in files.iter_mut().enumerate() {
            if Some(f.path()) == selected {
                self.active = index;
            }
            if let Some(prev) = old.get(f.path()) {
                if prev.lines == f.lines && prev.start == f.start {
                    f.reviewed = prev.reviewed;
                    f.expanded = prev.expanded;
                } else {
                    f.reviewed = false;
                    f.expanded = prev.reviewed || prev.expanded;
                }
            }
        }
        self.files = files;
        self.plan = Arc::default();
        self.revision += 1;
        self.hover = None;
        self.pressed = None;
        self.event = None;
    }
    /// Changes in display order, including current UI state.
    #[must_use]
    pub fn files(&self) -> &[ReviewFile] {
        &self.files
    }
    /// How many files have been checked off.
    #[must_use]
    pub fn reviewed_count(&self) -> usize {
        self.files.iter().filter(|f| f.reviewed).count()
    }
    /// Takes the latest interaction, if any.
    pub fn take_event(&mut self) -> Option<ChangeReviewEvent> {
        self.event.take()
    }
    /// Disables or enables interaction, cancelling a pending press.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.pressed = None;
        self.hover = None;
    }
    fn summary(&self) -> String {
        format!("{} / {} reviewed", self.reviewed_count(), self.files.len())
    }
    /// Wrapped geometry for `width`, wrapping again only when something it depends on changed.
    fn plan(&self, width: f32, ctx: &UiContext<'_>) -> Arc<Plan> {
        let t = ctx.theme;
        let s = t.spacing;
        let probe = |text, size, weight| font::measure_text(text, size, weight).width;
        let key = PlanKey {
            revision: self.revision,
            fonts: font::generation(),
            metrics: [
                width,
                s.s1,
                s.s2,
                s.s3,
                s.s4,
                s.s5,
                s.s8,
                s.touch_gap,
                t.control_heights.md,
                ctx.control_height(),
                t.type_scale.label,
                t.type_scale.meta,
                t.type_scale.copy,
                probe("Reviewed", t.type_scale.label, FontWeight::Medium),
                probe("Mi 8", t.type_scale.copy, FontWeight::Regular),
            ]
            .map(f32::to_bits),
        };
        let mut plans = self.plans.borrow_mut();
        if let Some((_, plan)) = plans.iter().find(|(k, _)| *k == key) {
            return plan.clone();
        }
        let plan = Arc::new(self.wrap(width, ctx));
        if plans.len() == PLANS {
            plans.remove(0);
        }
        plans.push((key, plan.clone()));
        plan
    }
    fn wrap(&self, width: f32, ctx: &UiContext<'_>) -> Plan {
        let t = ctx.theme;
        let s = t.spacing;
        let w = (width - s.s2 * 2.).max(0.);
        let x = s.s2;
        let header = Rect::new(x, s.s2, w, t.control_heights.md);
        let mut y = header.bottom() + s.s2;
        let mut rows = Vec::with_capacity(self.files.len());
        let h = ctx.control_height();
        let mark = font::measure_text("Reviewed", t.type_scale.label, FontWeight::Medium).width;
        let wide = s.s4 + mark + s.s2 * 3.;
        let check_w = if w > wide + s.s8 * 8. { wide } else { h };
        for file in &self.files {
            let check = Rect::new(x + w - check_w, y, check_w, h);
            let disclosure = Rect::new(x, y, (w - check_w - s.touch_gap).max(0.), h);
            y += h + s.touch_gap;
            let mut lines = Vec::new();
            if file.expanded {
                let (mut old, mut new) = file.start;
                let end = old.max(new).saturating_add(file.lines.len());
                let num = font::measure_text(
                    &"8".repeat(end.to_string().len()),
                    t.type_scale.meta,
                    FontWeight::Medium,
                );
                let gutter = (num.width + s.s3).max(s.s8).min(w * 0.25);
                let code_w = (w - gutter - s.s5 - s.s2).max(1.);
                for source in &file.lines {
                    let (_, text, _) = source.parts(t);
                    let number = if matches!(source, ReviewLine::Removed(_)) {
                        old
                    } else {
                        new
                    }
                    .to_string();
                    if !matches!(source, ReviewLine::Added(_)) {
                        old = old.saturating_add(1);
                    }
                    if !matches!(source, ReviewLine::Removed(_)) {
                        new = new.saturating_add(1);
                    }
                    // Word wrapping can leave indentation on a row by itself when
                    // the first identifier is wider than the available space.
                    let wrapped =
                        TextLayout::wrapped(text, t.type_scale.copy, FontWeight::Regular, code_w);
                    let text = if wrapped.lines.len() > 1 && wrapped.line_text(0).trim().is_empty()
                    {
                        TextLayout::layout(
                            text,
                            t.type_scale.copy,
                            FontWeight::Regular,
                            WrapMode::Glyph,
                            Some(code_w),
                        )
                    } else {
                        wrapped
                    };
                    let rect = Rect::new(x, y, w, text.size.height + s.s1 * 2.);
                    y = rect.bottom();
                    lines.push(Line {
                        rect,
                        number,
                        gutter,
                        text,
                    });
                }
                if !lines.is_empty() {
                    y += s.touch_gap;
                }
            }
            rows.push(Row {
                disclosure,
                check,
                lines,
            });
        }
        Plan {
            header,
            rows,
            height: y,
        }
    }
    /// Moves a planned rectangle to where the widget was laid out.
    fn at(&self, r: Rect) -> Rect {
        Rect::new(r.x + self.bounds.x, r.y + self.bounds.y, r.width, r.height)
    }
    fn hit(&self, pos: Point) -> Option<Target> {
        if !self.bounds.contains_half_open(pos) {
            return None;
        }
        self.plan.rows.iter().enumerate().find_map(|(index, row)| {
            let check = self.at(row.check).contains_half_open(pos);
            (check || self.at(row.disclosure).contains_half_open(pos))
                .then_some(Target { index, check })
        })
    }
    fn activate(&mut self, target: Target) {
        let Some(f) = self.files.get_mut(target.index) else {
            return;
        };
        self.active = target.index;
        self.revision += 1;
        self.event = Some(if target.check {
            f.reviewed = !f.reviewed;
            f.expanded = !f.reviewed;
            ChangeReviewEvent::Reviewed {
                path: f.path.clone(),
                reviewed: f.reviewed,
            }
        } else {
            f.expanded = !f.expanded;
            ChangeReviewEvent::Expanded {
                path: f.path.clone(),
                expanded: f.expanded,
            }
        });
    }
    fn fill(&self, target: Target, t: &Theme) -> Color {
        if self.hover != Some(target) {
            t.palette.surface
        } else if self.pressed == Some(target) {
            t.palette.press
        } else {
            t.palette.hover
        }
    }
    fn paint_row(&self, c: &mut Canvas<'_>, i: usize, row: &Row, ctx: &UiContext<'_>) {
        let f = &self.files[i];
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.at(row.disclosure);
        let check = self.at(row.check);
        let corners = CornerRadii::all(t.radii.sm);
        let bg = self.fill(
            Target {
                index: i,
                check: false,
            },
            t,
        );
        let fg = if self.disabled || f.reviewed {
            ink(p.muted, bg, t)
        } else {
            p.text
        };
        c.fill_rounded_rect(r, corners, bg);
        c.fill_rounded_rect(
            check,
            corners,
            self.fill(
                Target {
                    index: i,
                    check: true,
                },
                t,
            ),
        );
        if !self.disabled && ctx.is_focus_visible(self.id) && self.active == i {
            c.draw_focus_ring(r, corners, t.focus_width, t.focus_offset, p.focus);
        }
        chevron(c, Point::new(r.x + s.s3, r.center().y), f.expanded, fg, t);
        let mut end = r.right() - s.s2;
        for (count, prefix, tint) in [(f.counts.1, "−", p.danger), (f.counts.0, "+", p.success)] {
            if count == 0 {
                continue;
            }
            let caption = format!("{prefix}{count}");
            let width = font::measure_text(&caption, t.type_scale.label, FontWeight::Medium).width;
            if end - width < r.x + s.s8 * 2. {
                break;
            }
            end -= width;
            label(
                c,
                Rect::new(end, r.y, width, r.height),
                &caption,
                t.type_scale.label,
                ink(tint, bg, t),
                true,
            );
            end -= s.s2;
        }
        let x = r.x + s.s6;
        let path =
            if font::measure_text(&f.path, t.type_scale.copy, FontWeight::Medium).width > end - x {
                f.path.rsplit('/').next().unwrap_or(&f.path)
            } else {
                &f.path
            };
        label(
            c,
            Rect::new(x, r.y, end - x, r.height),
            path,
            t.type_scale.copy,
            fg,
            false,
        );
        let full = check.width > check.height;
        let box_x = if full {
            check.x + s.s2
        } else {
            check.center().x - s.s4 * 0.5
        };
        let square = Rect::new(box_x, check.center().y - s.s4 * 0.5, s.s4, s.s4);
        let radius = CornerRadii::all(t.radii.xs);
        if f.reviewed {
            c.fill_rounded_rect(square, radius, p.text);
            draw_icon(
                c,
                square.inset(Insets::all(s.s0_5)),
                IconName::Check,
                t.focus_width,
                p.surface,
            );
        } else {
            c.stroke_rounded_rect(square, radius, t.input_border_width(), p.field_edge);
        }
        if full {
            label(
                c,
                Rect::new(
                    square.right() + s.s2,
                    check.y,
                    check.width - s.s4 - s.s2 * 3.,
                    check.height,
                ),
                "Reviewed",
                t.type_scale.label,
                ink(
                    p.muted,
                    self.fill(
                        Target {
                            index: i,
                            check: true,
                        },
                        t,
                    ),
                    t,
                ),
                false,
            );
        }
        let clip = c.current_clip();
        let (top, bottom) = (clip.y - self.bounds.y, clip.bottom() - self.bounds.y);
        let shown = visible_lines(&row.lines, |line| line.rect, top, bottom);
        for (source, line) in f.lines[shown.clone()].iter().zip(&row.lines[shown]) {
            let (sign, _, color) = source.parts(t);
            let rect = self.at(line.rect);
            let bg = line_bg(t, sign, color);
            c.fill_rect(rect, bg);
            let line_h = font::line_height(t.type_scale.copy);
            let y = rect.y + s.s1;
            label(
                c,
                Rect::new(rect.x, y, line.gutter, line_h),
                &line.number,
                t.type_scale.meta,
                ink(p.muted, bg, t),
                true,
            );
            label(
                c,
                Rect::new(rect.x + line.gutter, y, s.s5, line_h),
                sign,
                t.type_scale.copy,
                ink(color, bg, t),
                true,
            );
            // A single huge line wraps into many rows, draw only the ones in view.
            let rows = line.text.lines.len();
            let first = ((clip.y - y) / line_h).floor().max(0.) as usize;
            let last = ((clip.bottom() - y) / line_h).ceil().max(0.) as usize;
            for j in first.min(rows)..last.min(rows) {
                c.draw_text(
                    line.text.line_text(j),
                    Point::new(rect.x + line.gutter + s.s5, y + line_h * j as f32),
                    t.type_scale.copy,
                    FontWeight::Regular,
                    p.text,
                );
            }
        }
    }
}

/// Indices of the top-to-bottom `lines` that cross the band from `top` to `bottom`.
fn visible_lines<T>(lines: &[T], rect: impl Fn(&T) -> Rect, top: f32, bottom: f32) -> Range<usize> {
    let first = lines.partition_point(|line| rect(line).bottom() <= top);
    let end = first + lines[first..].partition_point(|line| rect(line).y < bottom);
    first..end
}

fn line_bg(t: &Theme, sign: &str, color: Color) -> Color {
    if sign.is_empty() {
        t.palette.surface_sunken
    } else {
        t.palette.surface.mix(color, 0.1)
    }
}

fn ink(candidate: Color, bg: Color, t: &Theme) -> Color {
    for ratio in [0., 0.25, 0.5, 0.75] {
        let color = candidate.mix(t.palette.text, ratio);
        if color.contrast_ratio(bg) >= 4.5 {
            return color;
        }
    }
    t.palette.text
}
impl Widget for ChangeReview {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 20.
        };
        let height = self.plan(width, ctx).height;
        c.constrain(Size::new(width, height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.plan = self.plan(r.width, ctx);
        let t = ctx.theme;
        let p = &t.palette;
        let enabled = !self.disabled && !self.files.is_empty();
        let mut root = LayoutNode::new(self.id, "ChangeReview", WidgetRole::Control, r)
            .with_interactive(enabled)
            .with_semantics(
                Semantics::new(AccessRole::Tree)
                    .named("Changes")
                    .described(self.summary())
                    .disabled(!enabled),
            )
            .with_contrast(p.text, p.surface, false);
        let mut line_id = 2 * self.files.len() as u32;
        let total: usize = self.plan.rows.iter().map(|row| row.lines.len()).sum();
        let group = total.div_ceil(LINE_NODES).max(1);
        for (i, (f, row)) in self.files.iter().zip(&self.plan.rows).enumerate() {
            let title = format!(
                "{} · {} additions, {} deletions",
                f.path, f.counts.0, f.counts.1
            );
            let toggle = Semantics::new(AccessRole::TreeItem)
                .named(&title)
                .expanded(f.expanded)
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Press,
                    AccessActionKind::Expand,
                    AccessActionKind::Collapse,
                ]);
            let mark = Semantics::new(AccessRole::Checkbox)
                .named(format!("Reviewed {}", f.path))
                .checked(f.reviewed);
            let controls = [
                (false, self.at(row.disclosure), toggle),
                (true, self.at(row.check), mark),
            ];
            for (check, rect, sem) in controls {
                let id = self.id.derived(2 * i as u32 + u32::from(check));
                let name = if check {
                    format!("Reviewed {}", f.path)
                } else {
                    title.clone()
                };
                root.children.push(
                    LayoutNode::new(id, name, WidgetRole::Control, rect)
                        .with_interactive(enabled)
                        .with_semantics(sem.disabled(!enabled))
                        .with_contrast(p.text, self.fill(Target { index: i, check }, t), false),
                );
            }
            for (sources, lines) in f.lines.chunks(group).zip(row.lines.chunks(group)) {
                let (Some(source), Some(first), Some(last)) =
                    (sources.first(), lines.first(), lines.last())
                else {
                    continue;
                };
                let (sign, _, color) = source.parts(t);
                let name = sources
                    .iter()
                    .zip(lines)
                    .map(|(source, line)| {
                        let (sign, text, _) = source.parts(t);
                        format!("{} {sign} {text}", line.number)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let rect = Rect::new(
                    first.rect.x,
                    first.rect.y,
                    first.rect.width,
                    last.rect.bottom() - first.rect.y,
                );
                root.children.push(
                    LayoutNode::new(
                        self.id.derived(line_id),
                        &name,
                        WidgetRole::Text,
                        self.at(rect),
                    )
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(name))
                    .with_contrast(p.text, line_bg(t, sign, color), false),
                );
                line_id += 1;
            }
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        panel(c, self.bounds, t);
        c.push_clip(self.bounds);
        let h = self.at(self.plan.header);
        let summary = self.summary();
        let width = font::measure_text(&summary, t.type_scale.label, FontWeight::Medium).width;
        let empty = self.files.is_empty();
        let end = if empty {
            h.right()
        } else {
            h.right() - s.s2 - width
        };
        line_label(
            c,
            Rect::new(h.x + s.s2, h.y, end - h.x - s.s2 * 2., h.height),
            if empty { "No changes" } else { "Changes" },
            t.type_scale.copy_lg,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        if !empty {
            label(
                c,
                Rect::new(end, h.y, width, h.height),
                &summary,
                t.type_scale.label,
                p.muted,
                true,
            );
            let width = t.border_width();
            c.fill_rect(
                Rect::new(h.x, h.bottom() + s.s1 - width * 0.5, h.width, width),
                p.border_subtle,
            );
        }
        let clip = c.current_clip();
        let (top, bottom) = (clip.y - self.bounds.y, clip.bottom() - self.bounds.y);
        for (i, row) in self.plan.rows.iter().enumerate() {
            // Focus rings reach just outside their row.
            let start = row.disclosure.y - s.s2;
            let end = row.lines.last().map_or(0., |line| line.rect.bottom());
            let end = end.max(row.disclosure.bottom()) + s.s2;
            if end <= top || start >= bottom {
                continue;
            }
            self.paint_row(c, i, row, ctx);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled || self.files.is_empty() {
            return EventResponse::IGNORED;
        }
        let before = (self.hover, self.pressed);
        match e {
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if self.tab_entry && !ctx.is_focused(self.id) => {
                self.active = if modifiers.shift {
                    self.files.len() - 1
                } else {
                    0
                };
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => self.hover = self.hit(*pos),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos);
                self.pressed = self.hover;
                if let Some(target) = self.pressed {
                    self.active = target.index;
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
                self.hover = self.hit(*pos);
                if let Some(target) = self.pressed.take() {
                    if self.hover == Some(target) {
                        self.activate(target);
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
            }
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id) && !modifiers.primary() && !modifiers.alt =>
            {
                let index = self.active;
                let expanded = self.files[index].expanded;
                match key {
                    Key::ArrowUp => self.active = index.saturating_sub(1),
                    Key::ArrowDown => self.active = (index + 1).min(self.files.len() - 1),
                    Key::Home => self.active = 0,
                    Key::End => self.active = self.files.len() - 1,
                    Key::ArrowLeft if !expanded => {}
                    Key::ArrowRight if expanded => {}
                    Key::ArrowLeft | Key::ArrowRight | Key::Enter => self.activate(Target {
                        index,
                        check: false,
                    }),
                    Key::Character(' ') => self.activate(Target { index, check: true }),
                    Key::Escape if self.pressed.is_some() => {}
                    _ => return EventResponse::IGNORED,
                }
                self.pressed = None;
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: before != (self.hover, self.pressed),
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
        let Some(slot) = (0..self.files.len() * 2).find(|i| self.id.derived(*i as u32) == target)
        else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        let index = slot / 2;
        let check = slot % 2 == 1;
        match action {
            AccessAction::Focus => {
                self.active = index;
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            AccessAction::Expand | AccessAction::Collapse if !check => {
                if self.files[index].expanded == matches!(action, AccessAction::Expand) {
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            AccessAction::Press => {}
            _ => return EventResponse::IGNORED,
        }
        self.activate(Target { index, check });
        EventResponse::HANDLED_REPAINT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lines_in_view_are_visited() {
        let lines: Vec<Rect> = (0..5000)
            .map(|i| Rect::new(0., i as f32 * 20., 100., 20.))
            .collect();
        assert_eq!(visible_lines(&lines, |r| *r, 1000., 1200.), 50..60);
        assert_eq!(visible_lines(&lines, |r| *r, -50., 0.), 0..0);
        assert_eq!(
            visible_lines(&lines, |r| *r, 200_000., 200_100.),
            5000..5000
        );
    }
}
