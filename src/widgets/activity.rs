//! Status indicators, folded activity history and agent cards.
use super::{
    Control,
    data_viz::{DisplayWidget, Frame, advance, arc, display_widget, ring, split_right, width},
    label,
};
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, Insets, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId,
    WidgetRole, overlay::scrolled_height,
};
use std::{collections::HashMap, ops::Range};

/// Lifecycle of an agent or individual operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityState {
    /// No active operation.
    Idle,
    /// Waiting to start.
    Queued,
    /// Currently running.
    Working,
    /// Paused for a decision.
    NeedsInput,
    /// Completed successfully.
    Done,
    /// Finished with an error.
    Failed,
}
impl ActivityState {
    /// Concise human-readable status.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Queued => "Queued",
            Self::Working => "Working",
            Self::NeedsInput => "Needs input",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }
    pub(super) fn ink(self, t: &Theme) -> Color {
        let p = t.palette;
        match self {
            Self::Idle | Self::Queued => p.muted,
            Self::Working => p.accent_ink,
            Self::NeedsInput => p.warning,
            Self::Done => p.success,
            Self::Failed => p.danger,
        }
    }
    fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Working | Self::NeedsInput)
    }
}

pub(super) fn draw_status(
    c: &mut Canvas<'_>,
    center: Point,
    state: ActivityState,
    halo: bool,
    t: &Theme,
) {
    let ink = state.ink(t);
    let radius = t.spacing.s1_5;
    let weight = t.focus_width;
    let point = |x: f32, y: f32| Point::new(center.x + radius * x, center.y + radius * y);
    let circle = |c: &mut Canvas<'_>, r: f32, w: f32| {
        c.stroke_rounded_rect(
            Rect::new(center.x - r, center.y - r, r * 2., r * 2.),
            CornerRadii::all(r),
            w,
            ink,
        )
    };
    match state {
        ActivityState::Idle => circle(c, radius, weight),
        ActivityState::Queued => {
            circle(c, radius, weight * 0.65);
            circle(c, radius * 0.5, weight * 0.65);
        }
        ActivityState::Working => {
            if halo {
                c.fill_circle(center, t.spacing.s2, t.palette.accent_soft);
            }
            c.fill_circle(center, radius * 0.75, ink);
        }
        ActivityState::NeedsInput => {
            circle(c, radius, weight);
            c.fill_circle(center, weight, ink);
        }
        ActivityState::Done => {
            let joint = point(-0.28, 0.63);
            c.draw_line(point(-0.9, 0.), joint, weight, ink);
            c.draw_line(joint, point(0.92, -0.67), weight, ink);
        }
        ActivityState::Failed => {
            c.draw_line(point(-0.7, -0.7), point(0.7, 0.7), weight, ink);
            c.draw_line(point(-0.7, 0.7), point(0.7, -0.7), weight, ink);
        }
    }
}

/// A shape-coded agent status glyph.
#[derive(Debug)]
pub struct StatusDot {
    frame: Frame,
    state: ActivityState,
    halo: bool,
}
impl StatusDot {
    /// Creates the glyph with a soft halo for running work.
    #[must_use]
    pub fn new(state: ActivityState) -> Self {
        Self {
            frame: Frame::new(),
            state,
            halo: true,
        }
    }
    /// Enables or removes the running-state halo.
    #[must_use]
    pub fn with_halo(mut self, enabled: bool) -> Self {
        self.halo = enabled;
        self
    }
    /// Changes the current status.
    pub fn set_state(&mut self, state: ActivityState) {
        self.state = state;
    }
}
impl DisplayWidget for StatusDot {
    fn semantics(&self) -> Option<crate::Semantics> {
        Some(Semantics::new(AccessRole::Image).named(format!("Status: {}", self.state.label())))
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        let d = ctx.theme.spacing.s4;
        Size::new(d, d)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(self.state.ink(t))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        draw_status(c, r.center(), self.state, self.halo, ctx.theme);
    }
}
display_widget!(StatusDot);

/// A status glyph paired with its text equivalent.
#[derive(Debug)]
pub struct StatusPill {
    frame: Frame,
    state: ActivityState,
}
impl StatusPill {
    /// Creates a neutral pill around the status.
    #[must_use]
    pub fn new(state: ActivityState) -> Self {
        Self {
            frame: Frame::new(),
            state,
        }
    }
    /// Updates the label and glyph.
    pub fn set_state(&mut self, state: ActivityState) {
        self.state = state;
    }
}
impl DisplayWidget for StatusPill {
    fn semantics(&self) -> Option<crate::Semantics> {
        Some(
            Semantics::new(AccessRole::Status)
                .named(self.state.label())
                .live(crate::LivePoliteness::Polite),
        )
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        Size::new(
            width(self.state.label(), t.type_scale.label) + t.spacing.s6 + t.spacing.s4,
            t.control_heights.xs,
        )
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(self.state.ink(t))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = t.palette;
        let size = self.size(ctx);
        let w = size.width.min(r.width);
        let h = size.height.min(r.height);
        let pill = Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h);
        c.fill_rounded_rect(pill, CornerRadii::all(t.radii.pill), p.surface_sunken);
        draw_status(
            c,
            Point::new(pill.x + s.s3 + s.s0_5, pill.center().y),
            self.state,
            false,
            t,
        );
        label(
            c,
            Rect::new(pill.x + s.s6 + s.s1, pill.y, (w - s.s6 - s.s4).max(0.), h),
            self.state.label(),
            t.type_scale.label,
            p.text,
            false,
        );
    }
}
display_widget!(StatusPill);

/// A percentage ring or rotating quarter arc for indeterminate work.
#[derive(Debug)]
pub struct ProgressRing {
    frame: Frame,
    percent: Option<u8>,
    phase: f32,
    label: String,
}
impl ProgressRing {
    /// Accepts 0–100, or no percentage for an unknown total.
    #[must_use]
    pub fn new(percent: Option<u8>) -> Self {
        Self {
            frame: Frame::new(),
            percent: percent.map(|n| n.min(100)),
            phase: 0.,
            label: String::new(),
        }
    }
    /// Sets the accessible name describing the work in progress (`"Exporting"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Updates progress, clamping at completion.
    pub fn set_progress(&mut self, percent: Option<u8>) {
        self.percent = percent.map(|n| n.min(100));
    }
}
impl DisplayWidget for ProgressRing {
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        let d = ctx.theme.control_heights.md;
        Size::new(d, d)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(t.palette.accent_ink)
    }
    fn semantics(&self) -> Option<crate::Semantics> {
        let base =
            crate::Semantics::new(crate::AccessRole::ProgressBar).named(if self.label.is_empty() {
                "Task progress"
            } else {
                &self.label
            });
        Some(match self.percent {
            Some(n) => base.with_value(crate::AccessValue::Number {
                now: f64::from(n),
                min: 0.,
                max: 100.,
                step: 0.,
                text: Some(format!("{n}%")),
            }),
            None => base.with_text_value("In progress"),
        })
    }
    fn tick(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.percent.is_none() {
            advance(&mut self.phase, e, ctx.theme)
        } else {
            EventResponse::IGNORED
        }
    }
    fn animating(&self) -> bool {
        self.frame.lively && self.percent.is_none()
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let ink = t.palette.accent_ink;
        let w = t.spacing.s1;
        if let Some(n) = self.percent {
            ring(c, r, w, f32::from(n) / 100., ink, t);
        } else {
            let phase = if t.motion.reduced { 0. } else { self.phase };
            arc(c, r, w, phase, 0.25, ink);
        }
    }
}
display_widget!(ProgressRing);

/// One action, before folding consecutive completed steps into display rows.
#[derive(Debug, Clone)]
pub struct ActivityStep {
    /// Stable application identifier.
    pub id: u64,
    /// Action such as "Read".
    pub verb: String,
    /// Subject of this step.
    pub object: String,
    /// Current lifecycle state.
    pub state: ActivityState,
    /// Formatted elapsed time.
    pub elapsed: String,
    /// Optional additional information.
    pub detail: Option<String>,
    /// Plural summary noun shared by consecutive successful steps, e.g. "files".
    pub fold_key: Option<String>,
}
impl ActivityStep {
    /// Creates an individual step.
    #[must_use]
    pub fn new(
        id: u64,
        verb: impl Into<String>,
        object: impl Into<String>,
        state: ActivityState,
    ) -> Self {
        Self {
            id,
            verb: verb.into(),
            object: object.into(),
            state,
            elapsed: String::new(),
            detail: None,
            fold_key: None,
        }
    }
    /// Adds an expandable detail line.
    #[must_use]
    pub fn with_detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }
    /// Assigns a grouping key and plural noun.
    #[must_use]
    pub fn with_fold_key(mut self, key: impl Into<String>) -> Self {
        self.fold_key = Some(key.into());
        self
    }
}

#[derive(Debug)]
struct Row {
    id: WidgetId,
    steps: Range<usize>,
}

fn group(steps: &[ActivityStep]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        if step.state == ActivityState::Done
            && step.fold_key.as_ref().is_some_and(|key| !key.is_empty())
        {
            if let Some(row) = rows.last_mut() {
                let prev = &steps[row.steps.start];
                if prev.state == ActivityState::Done && prev.fold_key == step.fold_key {
                    row.steps.end = i + 1;
                    continue;
                }
            }
        }
        rows.push(Row {
            id: WidgetId::next(),
            steps: i..i + 1,
        });
    }
    rows
}

/// A keyboard-navigable log with one expandable detail group and a pinned footer.
/// Down after the last row selects Stop while work is active.
#[derive(Debug)]
pub struct ActivityRail {
    control: Control,
    steps: Vec<ActivityStep>,
    rows: Vec<Row>,
    selected: usize,
    expanded: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    scroll: f32,
    elapsed: String,
    tokens: u64,
    cost: String,
    active: bool,
    forced_active: Option<bool>,
    stop_id: WidgetId,
    stop: Option<Rect>,
    requested: bool,
}
impl ActivityRail {
    /// Groups adjacent successful steps and infers whether work is active.
    #[must_use]
    pub fn new(steps: Vec<ActivityStep>) -> Self {
        let active = steps.iter().any(|s| s.state.active());
        Self {
            control: Control::new(),
            rows: group(&steps),
            steps,
            selected: 0,
            expanded: None,
            hover: None,
            pressed: None,
            scroll: 0.,
            elapsed: "00:00".into(),
            tokens: 0,
            cost: "$0.00".into(),
            active,
            forced_active: None,
            stop_id: WidgetId::next(),
            stop: None,
            requested: false,
        }
    }
    /// Sets the elapsed clock, token count and formatted cost.
    #[must_use]
    pub fn with_footer(
        mut self,
        elapsed: impl Into<String>,
        tokens: u64,
        cost: impl Into<String>,
    ) -> Self {
        self.elapsed = elapsed.into();
        self.tokens = tokens;
        self.cost = cost.into();
        self
    }
    /// Overrides inferred running state, controlling availability of Stop.
    #[must_use]
    pub fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self.forced_active = Some(active);
        self
    }
    /// Replaces the steps, keeping scroll, and keeping selection, expansion and
    /// row identity on the rows that still hold the same step ids.
    pub fn set_steps(&mut self, steps: Vec<ActivityStep>) {
        let mut rows = group(&steps);
        let ids: HashMap<u64, WidgetId> = self
            .rows
            .iter()
            .map(|row| (self.steps[row.steps.start].id, row.id))
            .collect();
        let mut homes = HashMap::new();
        for (index, row) in rows.iter_mut().enumerate() {
            if let Some(&id) = ids.get(&steps[row.steps.start].id) {
                row.id = id;
            }
            for step in &steps[row.steps.clone()] {
                homes.insert(step.id, index);
            }
        }
        let follow = |i: usize| -> Option<usize> {
            let row = self.rows.get(i)?;
            self.steps[row.steps.clone()]
                .iter()
                .find_map(|step| homes.get(&step.id).copied())
        };
        let active = self
            .forced_active
            .unwrap_or_else(|| steps.iter().any(|s| s.state.active()));
        let last = rows.len().saturating_sub(1);
        let on_stop = !self.rows.is_empty() && self.selected == self.rows.len();
        let selected = if on_stop && active {
            rows.len()
        } else {
            follow(self.selected).unwrap_or(self.selected.min(last))
        };
        let expanded = self.expanded.and_then(follow).filter(|&i| {
            let range = &rows[i].steps;
            range.len() > 1 || steps[range.start].detail.is_some()
        });
        let hover = self.hover.and_then(follow);
        let pressed = self.pressed.and_then(follow);
        self.selected = selected;
        self.expanded = expanded;
        self.hover = hover;
        self.pressed = pressed;
        self.active = active;
        self.rows = rows;
        self.steps = steps;
    }
    /// Number of display rows after folding.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
    /// Summary text for a folded or single row.
    #[must_use]
    pub fn row_label(&self, i: usize) -> Option<String> {
        let range = &self.rows.get(i)?.steps;
        let first = &self.steps[range.start];
        Some(if range.len() > 1 {
            format!(
                "{} {} {}",
                first.verb,
                range.len(),
                first.fold_key.as_deref().unwrap_or_default()
            )
        } else {
            format!("{} {}", first.verb, first.object)
        })
    }
    /// Current row, or none when Stop is selected or the list is empty.
    #[must_use]
    pub fn selected_row(&self) -> Option<usize> {
        (self.selected < self.rows.len()).then_some(self.selected)
    }
    /// Whether a row currently shows details.
    #[must_use]
    pub fn is_expanded(&self, index: usize) -> bool {
        self.expanded == Some(index)
    }
    /// Position of the active footer action after layout.
    #[must_use]
    pub fn stop_bounds(&self) -> Option<Rect> {
        self.stop
    }
    /// Consumes a pending Stop activation. The host owns cancellation.
    pub fn take_stop_requested(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }
    fn pitch(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height() + super::option_gap(ctx)
    }
    fn extra(&self, t: &Theme) -> f32 {
        self.expanded.map_or(0., |i| {
            self.rows[i].steps.len() as f32 * t.control_heights.xs
        })
    }
    /// What a phone draws over the lower end. The footer and the last row stay above it.
    fn covered(&self, ctx: &UiContext<'_>) -> f32 {
        let all = self.content_height(ctx) + Self::pitch(ctx);
        scrolled_height(all, self.control.bounds) - all
    }
    fn body(&self, ctx: &UiContext<'_>) -> Rect {
        let r = self.control.bounds;
        let height = r.height - Self::pitch(ctx) - self.covered(ctx);
        Rect::new(r.x, r.y, r.width, height)
    }
    fn footer(&self, ctx: &UiContext<'_>) -> Rect {
        let r = self.control.bounds;
        Rect::new(
            r.x,
            r.bottom() - ctx.control_height() - self.covered(ctx),
            r.width,
            ctx.control_height(),
        )
    }
    fn content_height(&self, ctx: &UiContext<'_>) -> f32 {
        Self::pitch(ctx) * self.rows.len() as f32 + self.extra(ctx.theme)
    }
    fn clamp_scroll(&mut self, ctx: &UiContext<'_>) {
        self.scroll = self.scroll.clamp(
            0.,
            (self.content_height(ctx) - self.body(ctx).height).max(0.),
        );
    }
    fn row(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        let r = self.body(ctx);
        let before = if self.expanded.is_some_and(|j| j < i) {
            self.extra(ctx.theme)
        } else {
            0.
        };
        Rect::new(
            r.x,
            r.y + i as f32 * Self::pitch(ctx) + before - self.scroll,
            r.width,
            ctx.control_height(),
        )
    }
    fn visible(&self, ctx: &UiContext<'_>) -> Range<usize> {
        let pitch = Self::pitch(ctx);
        let mut top = self.scroll;
        if let Some(i) = self.expanded {
            let start = i as f32 * pitch;
            if top > start {
                top = (top - self.extra(ctx.theme)).max(start);
            }
        }
        let first = (top / pitch).floor() as usize;
        first
            ..self
                .rows
                .len()
                .min(first + (self.body(ctx).height / pitch).ceil() as usize + 1)
    }
    fn hit(&self, pos: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if self.stop.is_some_and(|r| r.contains(pos)) {
            return Some(self.rows.len());
        }
        if !self.body(ctx).contains(pos) {
            return None;
        }
        self.visible(ctx).find(|&i| self.row(i, ctx).contains(pos))
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        if let Some(i) = self.selected_row() {
            let row = self.row(i, ctx);
            let body = self.body(ctx);
            let extra = if self.is_expanded(i) {
                self.extra(ctx.theme)
            } else {
                0.
            };
            self.scroll += (row.bottom() + extra - body.bottom())
                .max(0.)
                .min(row.y - body.y);
        }
        self.clamp_scroll(ctx);
    }
    fn activate(&mut self, ctx: &UiContext<'_>) {
        if let Some(i) = self.selected_row() {
            let range = &self.rows[i].steps;
            if range.len() > 1 || self.steps[range.start].detail.is_some() {
                self.expanded = (!self.is_expanded(i)).then_some(i);
            }
            self.reveal(ctx);
        } else if self.active {
            self.requested = true;
        }
    }
    fn fill(&self, i: usize, ctx: &UiContext<'_>) -> Color {
        let p = ctx.theme.palette;
        if self.pressed == Some(i) && self.hover == Some(i) {
            p.press
        } else if self.selected == i && ctx.is_focus_visible(self.id()) {
            p.selected
        } else if self.hover == Some(i) {
            p.hover
        } else {
            p.surface
        }
    }
    fn draw_row(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = t.palette;
        let size = t.type_scale.label;
        let row = self.row(i, ctx);
        let range = &self.rows[i].steps;
        let first = &self.steps[range.start];
        let corners = CornerRadii::all(t.radii.md);
        let selected = self.selected == i && ctx.is_focus_visible(self.id());
        if selected || self.hover == Some(i) {
            c.fill_rounded_rect(row, corners, self.fill(i, ctx));
        }
        let center = Point::new(row.x + s.s4, row.center().y);
        draw_status(c, center, first.state, false, t);
        let inner = row.inset(Insets::symmetric(s.s8, 0.));
        let time = if range.len() == 1 {
            first.elapsed.as_str()
        } else {
            ""
        };
        let (title, clock) = split_right(inner, width(time, size), s.s2);
        label(
            c,
            title,
            &self.row_label(i).unwrap_or_default(),
            t.type_scale.copy,
            p.text,
            false,
        );
        label(c, clock, time, size, p.muted, false);
        if selected {
            c.mark_focus(row);
            c.fill_rounded_rect(
                Rect::new(row.x, row.y + s.s2, t.focus_width, row.height - s.s4),
                corners,
                p.focus,
            );
        }
        if range.len() > 1 || first.detail.is_some() {
            let x = row.right() - s.s4;
            let y = row.center().y;
            let a = s.s1;
            c.draw_line(
                Point::new(x - a, y),
                Point::new(x + a, y),
                t.focus_width,
                p.muted,
            );
            if !self.is_expanded(i) {
                c.draw_line(
                    Point::new(x, y - a),
                    Point::new(x, y + a),
                    t.focus_width,
                    p.muted,
                );
            }
        }
        if self.is_expanded(i) {
            let h = t.control_heights.xs;
            let body = self.body(ctx);
            let skip = ((body.y - row.bottom()) / h).floor().max(0.) as usize;
            for (line, index) in range.clone().enumerate().skip(skip) {
                let y = row.bottom() + line as f32 * h;
                if y >= body.bottom() {
                    break;
                }
                let step = &self.steps[index];
                let detail = step.detail.as_deref().unwrap_or_default();
                let text = if range.len() > 1 {
                    format!("{}  {}", step.object, detail)
                } else {
                    detail.to_owned()
                };
                label(
                    c,
                    Rect::new(inner.x, y, inner.width, h),
                    &text,
                    size,
                    p.muted,
                    false,
                );
            }
        }
    }
}
impl Widget for ActivityRail {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 10.,
            self.content_height(ctx) + Self::pitch(ctx),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.clamp_scroll(ctx);
        let t = ctx.theme;
        let p = t.palette;
        let mut node = LayoutNode::new(self.id(), "ActivityRail", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::List).named("Activity"))
            .with_contrast(p.text, p.surface, false);
        let body = self.body(ctx);
        for i in self.visible(ctx) {
            let bounds = self.row(i, ctx);
            if bounds.y >= body.y && bounds.bottom() <= body.bottom() {
                node.children.push(
                    LayoutNode::new(
                        self.rows[i].id,
                        self.row_label(i).unwrap_or_default(),
                        WidgetRole::Control,
                        bounds,
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::ListItem)
                            .named(self.row_label(i).unwrap_or_else(|| "Activity".to_owned())),
                    )
                    .with_contrast(p.text, self.fill(i, ctx), false),
                );
            }
        }
        self.stop = self
            .active
            .then(|| split_right(self.footer(ctx), t.spacing.s8 * 2., t.spacing.s2).1);
        if let Some(stop) = self.stop {
            node.children.push(
                LayoutNode::new(self.stop_id, "Stop", WidgetRole::Control, stop).with_contrast(
                    p.text,
                    self.fill(self.rows.len(), ctx),
                    false,
                ),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.control.focus(c, ctx);
        let t = ctx.theme;
        let p = t.palette;
        let s = t.spacing;
        let body = self.body(ctx);
        c.push_clip(body);
        for i in self.visible(ctx) {
            let row = self.row(i, ctx);
            if i + 1 < self.rows.len() {
                let x = row.x + s.s4;
                c.draw_line(
                    Point::new(x, row.center().y + s.s2),
                    Point::new(x, self.row(i + 1, ctx).center().y - s.s2),
                    t.focus_width * 0.5,
                    p.border_strong,
                );
            }
            self.draw_row(c, i, ctx);
        }
        c.pop_clip();
        let mut footer = self.footer(ctx);
        if let Some(stop) = self.stop {
            let last = self.rows.len();
            let corners = CornerRadii::all(t.radii.md);
            c.fill_rounded_rect(stop, corners, self.fill(last, ctx));
            let selected = last == self.selected && ctx.is_focus_visible(self.id());
            if selected {
                c.mark_focus(stop);
            }
            c.stroke_rounded_rect(
                stop,
                corners,
                if selected {
                    t.focus_width
                } else {
                    t.border_width()
                },
                if selected {
                    p.focus
                } else {
                    p.control_border(self.hover == Some(last))
                },
            );
            label(c, stop, "Stop", t.type_scale.copy, p.text, true);
            footer.width = (stop.x - footer.x - s.s2).max(0.);
        }
        let text = format!("{}   {} tokens   {}", self.elapsed, self.tokens, self.cost);
        label(c, footer, &text, t.type_scale.label, p.muted, false);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let old = self.hover;
        match e {
            Event::PointerMove(pos) => self.hover = self.hit(*pos, ctx),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                self.pressed = self.hover;
                if let Some(i) = self.hover {
                    self.selected = i;
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id()),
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
                    if self.hover == Some(i) && self.selected == i {
                        self.activate(ctx);
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.body(ctx).contains(*pos) => {
                let previous = self.scroll;
                self.scroll += delta_y;
                self.clamp_scroll(ctx);
                if self.scroll == previous {
                    return EventResponse::IGNORED;
                }
                self.pressed = None;
                self.hover = self.hit(*pos, ctx);
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let last = self.rows.len().saturating_sub(1);
                match key {
                    Key::ArrowUp => self.selected = self.selected.saturating_sub(1),
                    Key::ArrowDown => {
                        self.selected = (self.selected + 1).min(if self.active {
                            self.rows.len()
                        } else {
                            last
                        })
                    }
                    Key::PageDown | Key::PageUp => {
                        let direction = if *key == Key::PageDown { 1. } else { -1. };
                        self.scroll += direction * self.body(ctx).height;
                        self.clamp_scroll(ctx);
                        self.pressed = None;
                        self.hover = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Home => self.selected = 0,
                    Key::End => self.selected = last,
                    Key::Enter | Key::Character(' ') => self.activate(ctx),
                    Key::Escape if self.expanded.is_some() => self.expanded = None,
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
            ..EventResponse::IGNORED
        }
    }
}

/// An openable agent summary with status, activity, clock and progress.
#[derive(Debug)]
pub struct AgentCard {
    control: Control,
    title: String,
    pill: StatusPill,
    progress: ProgressRing,
    activity: String,
    elapsed: String,
    open: bool,
}
impl AgentCard {
    /// Creates a card. Running work without a percentage uses an indeterminate ring.
    #[must_use]
    pub fn new(title: impl Into<String>, state: ActivityState) -> Self {
        let title = title.into();
        Self {
            control: Control::new(),
            progress: ProgressRing::new(None).with_label(format!("{title} progress")),
            title,
            pill: StatusPill::new(state),
            activity: String::new(),
            elapsed: String::new(),
            open: false,
        }
    }
    control_accessors!();
    /// Sets the completion percentage.
    #[must_use]
    pub fn with_progress(mut self, percent: u8) -> Self {
        self.progress.set_progress(Some(percent));
        self
    }
    /// Sets the last activity line.
    #[must_use]
    pub fn with_activity(mut self, text: impl Into<String>) -> Self {
        self.activity = text.into();
        self
    }
    /// Supplies a formatted elapsed clock.
    #[must_use]
    pub fn with_elapsed(mut self, text: impl Into<String>) -> Self {
        self.elapsed = text.into();
        self
    }
    /// Changes the lifecycle state shown by the status pill.
    pub fn set_state(&mut self, state: ActivityState) {
        self.pill.set_state(state);
    }
    /// Updates the completion percentage, or `None` for indeterminate work.
    pub fn set_progress(&mut self, percent: Option<u8>) {
        self.progress.set_progress(percent);
    }
    /// Replaces the last activity line.
    pub fn set_activity(&mut self, text: impl Into<String>) {
        self.activity = text.into();
    }
    /// Replaces the formatted elapsed clock.
    pub fn set_elapsed(&mut self, text: impl Into<String>) {
        self.elapsed = text.into();
    }
    /// Current lifecycle state.
    #[must_use]
    pub fn state(&self) -> ActivityState {
        self.pill.state
    }
    /// Consumes an activation request.
    pub fn take_open_requested(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }
    fn fill(&self, t: &Theme) -> Color {
        let p = t.palette;
        if self.is_disabled() {
            p.surface_sunken
        } else if self.is_pressed() {
            p.press
        } else if self.is_hovered() {
            p.hover
        } else {
            p.surface
        }
    }
    fn slots(&self, ctx: &UiContext<'_>) -> (Rect, Rect, Rect, Rect) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.control.bounds.inset(Insets::all(s.s4));
        let h = t.control_heights.md.min(r.height * 0.5);
        let top = Rect::new(r.x, r.y, r.width, h);
        let bottom = Rect::new(r.x, r.bottom() - h, r.width, h);
        let (title, pill) = split_right(top, self.pill.size(ctx).width, s.s2);
        let ring_d = t.control_heights.xs.min(h);
        let (body, ring_col) = split_right(bottom, ring_d, s.s3);
        let ring = Rect::new(
            ring_col.x,
            ring_col.center().y - ring_d * 0.5,
            ring_d,
            ring_d,
        );
        (title, pill, body, ring)
    }
    fn spinning(&self) -> bool {
        self.pill.state == ActivityState::Working
            && self.progress.percent.is_none()
            && !self.is_disabled()
    }
}
impl Widget for AgentCard {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn wants_tick(&self) -> bool {
        self.spinning() && self.progress.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        c.constrain(Size::new(
            t.spacing.s8 * 10.,
            t.spacing.s8 + t.control_heights.md * 2. + t.spacing.s3,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let t = ctx.theme;
        let (_, pill, _, ring) = self.slots(ctx);
        LayoutNode::new(self.id(), "AgentCard", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(self.title.clone())
                    .with_text_value(self.pill.state.label())
                    .described(self.activity.clone()),
            )
            .with_interactive(!self.is_disabled())
            .with_padding(Insets::all(t.spacing.s4))
            .with_content_bounds(r.inset(Insets::all(t.spacing.s4)))
            .with_contrast(
                if self.is_disabled() {
                    t.palette.muted
                } else {
                    t.palette.text
                },
                self.fill(t),
                false,
            )
            .with_children(vec![
                self.pill.layout(pill, ctx),
                self.progress.layout(ring, ctx),
            ])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        let r = self.control.bounds;
        let corners = CornerRadii::all(t.radii.md);
        self.control.focus(c, ctx);
        let working = self.pill.state == ActivityState::Working && !self.is_disabled();
        c.fill_rounded_rect(r, corners, self.fill(t));
        c.stroke_rounded_rect(
            r,
            corners,
            if self.is_pressed() {
                t.focus_width
            } else {
                t.border_width()
            },
            if working {
                p.accent_ink
            } else if self.is_disabled() {
                p.border_subtle
            } else {
                p.control_border(self.is_hovered())
            },
        );
        let (title, _, body, ring_box) = self.slots(ctx);
        c.push_clip(r);
        label(
            c,
            title,
            &self.title,
            t.type_scale.copy_lg,
            if self.is_disabled() { p.muted } else { p.text },
            false,
        );
        self.pill.paint(c, ctx);
        let (activity, clock) =
            split_right(body, width(&self.elapsed, t.type_scale.label), t.spacing.s2);
        label(
            c,
            activity,
            &self.activity,
            t.type_scale.copy,
            p.muted,
            false,
        );
        label(c, clock, &self.elapsed, t.type_scale.label, p.muted, false);
        if self.spinning() || self.progress.percent.is_some() {
            self.progress.paint(c, ctx);
        } else {
            let state = self.pill.state;
            ring(
                c,
                ring_box,
                t.spacing.s1,
                if state == ActivityState::Done { 1. } else { 0. },
                state.ink(t),
                t,
            );
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, activated) = self.control.handle(e, ctx);
        self.open |= activated;
        if self.spinning() {
            response.merge(self.progress.handle_event(e, ctx))
        } else {
            response
        }
    }
}
