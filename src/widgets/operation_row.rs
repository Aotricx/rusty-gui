//! Progress and recovery commands for host-managed work.
use super::{agent::kit::flow, message_controls::Controls};
use crate::{
    AccessAction, AccessRole, LivePoliteness, Semantics, WidgetRole, font, prelude::*,
    untrusted::display_text,
};
use std::collections::{HashSet, VecDeque};

/// The state announced when an operation changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OperationState {
    /// Waiting to start.
    #[default]
    Queued,
    /// Work is underway.
    Working,
    /// Waiting to resume.
    Paused,
    /// All work finished successfully.
    Complete,
    /// Some work finished and some needs attention.
    Partial,
    /// Work failed.
    Failed,
}
impl OperationState {
    fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Working => "Working",
            Self::Paused => "Paused",
            Self::Complete => "Complete",
            Self::Partial => "Partially complete",
            Self::Failed => "Failed",
        }
    }
    fn tone(self) -> ProgressTone {
        match self {
            Self::Queued | Self::Working => ProgressTone::Accent,
            Self::Paused | Self::Partial => ProgressTone::Warning,
            Self::Complete => ProgressTone::Success,
            Self::Failed => ProgressTone::Danger,
        }
    }
}

#[derive(Default)]
struct Plan {
    label: Rect,
    state: Rect,
    count: Rect,
    detail: Rect,
    bar: Rect,
    actions: Vec<Rect>,
    height: f32,
}

/// A progress row for a transfer, sync or other job. Only state changes are live
/// announcements. Progress and countdown text can change as often as needed.
pub struct OperationRow {
    job: String,
    label: String,
    state: OperationState,
    count: String,
    detail: String,
    bar: Option<ProgressBar>,
    labels: Vec<String>,
    controls: Controls<String>,
    pending: bool,
    requests: VecDeque<(String, String)>,
    plan: Plan,
}
impl OperationRow {
    /// Starts a queued operation with no progress or commands.
    pub fn new(id: impl Into<String>, label: impl AsRef<str>) -> Self {
        let label = display_text(label.as_ref());
        Self {
            job: id.into(),
            label: if label.trim().is_empty() {
                "Operation".into()
            } else {
                label.into_owned()
            },
            state: OperationState::Queued,
            count: String::new(),
            detail: String::new(),
            bar: None,
            labels: vec![],
            controls: Controls::new(),
            pending: false,
            requests: VecDeque::new(),
            plan: Plan::default(),
        }
    }
    /// Updates the announced state without changing counts or acknowledging a pending command.
    pub fn set_state(&mut self, state: OperationState) {
        self.state = state;
        self.bar = self.bar.take().map(|b| b.with_tone(state.tone()));
    }
    /// Sets an optional explanation, retry countdown or error. Empty text removes the line.
    pub fn set_detail(&mut self, detail: impl AsRef<str>) {
        self.detail = display_text(detail.as_ref()).into_owned()
    }
    /// Reports progress. None is an unknown total. Zero is a known empty batch.
    /// Completed counts are bounded by a known total.
    pub fn set_progress(&mut self, done: u64, total: Option<u64>) {
        self.count = match total {
            None => format!("{done} done"),
            Some(n) => format!("{} of {n}", done.min(n)),
        };
        if let Some(n) = total.filter(|&n| n > 0) {
            let value = (done.min(n) as f64 / n as f64) as f32;
            if let Some(bar) = &mut self.bar {
                bar.set_value(value)
            } else {
                self.bar = Some(
                    ProgressBar::new(value, 1.)
                        .with_label(&self.label)
                        .with_tone(self.state.tone()),
                )
            }
        } else {
            self.bar = None
        }
    }
    /// Replaces the available (unique key, visible label) pairs. Does not clear pending state.
    pub fn set_actions(
        &mut self,
        items: impl IntoIterator<Item = (impl Into<String>, impl AsRef<str>)>,
    ) {
        let mut seen = HashSet::new();
        let mut keys = vec![];
        self.labels.clear();
        for (key, label) in items {
            let key = key.into();
            if !label.as_ref().trim().is_empty() && seen.insert(key.clone()) {
                self.labels.push(display_text(label.as_ref()).into_owned());
                keys.push(key);
            }
        }
        self.controls.replace(keys);
    }
    /// Locks commands while a request is outstanding. Pass false when the host acknowledges it.
    pub fn set_pending(&mut self, pending: bool) {
        self.pending = pending;
        self.controls.targets.pressed = None;
        self.controls.targets.hover = None;
    }
    /// Pops the next (operation ID, command key). Activation immediately locks all commands.
    pub fn take_action(&mut self) -> Option<(String, String)> {
        self.requests.pop_front()
    }
    fn request(&mut self, at: Option<usize>) {
        if let Some(key) = at.and_then(|i| self.controls.keys.get(i)) {
            self.requests.push_back((self.job.clone(), key.clone()));
            self.set_pending(true);
        }
    }
    fn plan(&self, r: Rect, c: &UiContext<'_>) -> Plan {
        let t = c.theme;
        let s = t.spacing;
        let mut y = r.y;
        let mut line = |text: &str, size, weight| {
            let height = TextLayout::wrapped(text, size, weight, r.width).size.height;
            let rect = Rect::new(r.x, y, r.width, height);
            y = rect.bottom() + s.s1;
            rect
        };
        let label = line(&self.label, super::copy_size(c), FontWeight::SemiBold);
        let meta = t.type_scale.meta;
        let mut state = line(self.state.label(), meta, FontWeight::Medium);
        let mut count = Rect::ZERO;
        if !self.count.is_empty() {
            let width = |text| {
                font::measure_text(text, meta, FontWeight::Medium)
                    .width
                    .ceil()
            };
            let right = width(&self.count);
            if width(self.state.label()) + s.s2 + right <= r.width {
                state.width -= s.s2 + right;
                count = Rect::new(r.right() - right, state.y, right, state.height);
            } else {
                count = line(&self.count, meta, FontWeight::Medium)
            }
        }
        let mut bar = Rect::ZERO;
        if self.bar.is_some() {
            bar = Rect::new(r.x, y + s.s1, r.width, s.s1);
            y = bar.bottom() + s.s2;
        }
        let mut detail = Rect::ZERO;
        if !self.detail.is_empty() {
            let height = TextLayout::wrapped(
                &self.detail,
                t.type_scale.copy,
                FontWeight::Regular,
                r.width,
            )
            .size
            .height;
            detail = Rect::new(r.x, y, r.width, height);
            y = detail.bottom() + s.s1;
        }
        let mut actions = vec![];
        if !self.labels.is_empty() {
            y += s.s1;
            let widths = self.labels.iter().map(|l| {
                (font::measure_text(l, super::copy_size(c), FontWeight::Medium)
                    .width
                    .ceil()
                    + 2. * s.s3)
                    .max(c.control_height())
            });
            let (rects, size) = flow(
                Point::new(r.x, y),
                r.width,
                c.control_height(),
                s.touch_gap,
                widths,
            );
            actions = rects;
            y += size.height;
        }
        Plan {
            label,
            state,
            count,
            detail,
            bar,
            actions,
            height: y - r.y,
        }
    }
}
impl Widget for OperationRow {
    fn id(&self) -> WidgetId {
        self.controls.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        l.constrain(Size::new(
            l.max_width,
            self.plan(Rect::new(0., 0., l.max_width, 0.), c).height,
        ))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.plan = self.plan(r, c);
        self.controls.place(std::mem::take(&mut self.plan.actions));
        let p = &self.plan;
        let mut node = LayoutNode::new(self.id(), "Operation", WidgetRole::Container, r);
        node.children.push(LayoutNode::new(
            self.id().derived(0),
            &self.label,
            WidgetRole::Text,
            p.label,
        ));
        let status = format!("{}, {}", self.label, self.state.label());
        node.children.push(
            LayoutNode::new(self.id().derived(1), &status, WidgetRole::Text, p.state)
                .with_semantics(
                    Semantics::new(AccessRole::Status)
                        .named(&status)
                        .live(LivePoliteness::Polite),
                ),
        );
        for (i, text, rect) in [(2, &self.count, p.count), (3, &self.detail, p.detail)] {
            if !text.is_empty() {
                node.children.push(LayoutNode::new(
                    self.id().derived(i),
                    text,
                    WidgetRole::Text,
                    rect,
                ));
            }
        }
        if let Some(bar) = &mut self.bar {
            node.children.push(bar.layout(p.bar, c))
        }
        for (i, label) in self.labels.iter().enumerate() {
            let targets = &self.controls.targets;
            node.children.push(
                LayoutNode::new(targets.ids[i], label, WidgetRole::Control, targets.rects[i])
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(label)
                            .disabled(self.pending),
                    )
                    .with_interactive(!self.pending),
            );
        }
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let p = &t.palette;
        let plan = &self.plan;
        let color = match self.state {
            OperationState::Partial | OperationState::Paused => p.warning,
            OperationState::Failed => p.danger,
            OperationState::Complete => p.success,
            _ => p.muted,
        };
        let meta = t.type_scale.meta;
        for (text, r, size, weight, ink) in [
            (
                self.label.as_str(),
                plan.label,
                super::copy_size(c),
                FontWeight::SemiBold,
                p.text,
            ),
            (
                self.state.label(),
                plan.state,
                meta,
                FontWeight::Medium,
                color,
            ),
            (&self.count, plan.count, meta, FontWeight::Medium, p.muted),
            (
                &self.detail,
                plan.detail,
                t.type_scale.copy,
                FontWeight::Regular,
                p.text,
            ),
        ] {
            canvas.draw_text_wrapped(text, r, &WrappedText::new(size, weight, ink));
        }
        if let Some(bar) = &self.bar {
            bar.paint(canvas, c)
        }
        let targets = &self.controls.targets;
        let radius = CornerRadii::all(t.radii.control());
        for (i, label) in self.labels.iter().enumerate() {
            let r = targets.rects[i];
            let hover = targets.hover == Some(i);
            let fill = if targets.pressed == Some(i) {
                p.press
            } else if hover {
                p.hover
            } else {
                p.surface
            };
            canvas.fill_rounded_rect(r, radius, fill);
            canvas.stroke_rounded_rect(r, radius, t.border_width(), p.control_border(hover));
            super::label(
                canvas,
                r.inset(Insets::symmetric(t.spacing.s2, 0.)),
                label,
                super::copy_size(c),
                if self.pending { p.muted } else { p.text },
                true,
            );
            if !self.pending {
                targets.ring(canvas, i, radius, self.id(), c)
            }
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let bar = self
            .bar
            .as_mut()
            .map_or(EventResponse::IGNORED, |b| b.handle_event(e, c));
        if self.pending {
            return bar;
        }
        let (response, at) = self.controls.event(e, c);
        self.request(at);
        response.merge(bar)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if self.pending {
            return EventResponse::IGNORED;
        }
        let (response, at) = self.controls.access(id, a);
        self.request(at);
        response
    }
    fn wants_tick(&self) -> bool {
        self.bar.as_ref().is_some_and(Widget::wants_tick)
    }
}
