//! Parallel run views backed by caller-supplied snapshots and stable run identities.
use super::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, ActivityState, AgentRun, AgentRunAction, AgentRunStatus, ButtonVariant, Event,
    EventResponse, IconName, Key, Point, Rect, Semantics, UiContext, font,
};
use std::collections::{HashMap, HashSet, VecDeque};

/// Presentation of a set of parallel agent runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentRunsVariant {
    /// Summary count, status, most recent step and elapsed clock.
    #[default]
    LiveStatus,
    /// Each row independently discloses its timeline.
    Expand,
    /// Inspect a run in place and return to the full list.
    Details,
    /// Per-agent lifecycle commands.
    Controls,
    /// Completion meter and numeric breakdown.
    Progress,
    /// Combined output with the original runs available for inspection.
    Merge,
}
use AgentRunAction as Action;
use AgentRunStatus as Status;
use AgentRunsVariant as View;
impl AgentRunsVariant {
    /// All presentations in gallery order.
    pub const ALL: [Self; 6] = [
        Self::LiveStatus,
        Self::Expand,
        Self::Details,
        Self::Controls,
        Self::Progress,
        Self::Merge,
    ];
    /// Human-readable name for a switcher.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LiveStatus => "Live status",
            Self::Expand => "Expand",
            Self::Details => "Details",
            Self::Controls => "Controls",
            Self::Progress => "Progress",
            Self::Merge => "Merge",
        }
    }
}

const HEADER: u64 = 1;
const BACK: u64 = 2;
const SUMMARY: u64 = 3;
const PROGRESS: u64 = 4;
// Each run owns a stable range for its row, detail block and four commands.
// Never interpret a held pointer as a command for a replacement row.
const STRIDE: u64 = 8;
const ACTIONS: [Action; 4] = [Action::Pause, Action::Resume, Action::Stop, Action::Retry];

/// A controlled parallel-run card. Supply snapshots with unique, stable run IDs.
///
/// A control emits an intent through [Self::take_action]. The owner applies or
/// rejects it and publishes the authoritative state through [Self::set_runs].
/// Displaying a card never starts a task or advances a clock.
pub struct AgentRuns {
    shell: Shell,
    runs: Vec<AgentRun>,
    keys: HashMap<String, u64>,
    next: u64,
    open: bool,
    expanded: HashSet<String>,
    detail: Option<String>,
    variant: View,
    summary: String,
    actions: VecDeque<(String, Action)>,
}
impl AgentRuns {
    /// Creates an open live status list.
    #[must_use]
    pub fn new(runs: Vec<AgentRun>) -> Self {
        let mut card = Self {
            shell: Shell::new(),
            runs: Vec::new(),
            keys: HashMap::new(),
            next: STRIDE,
            open: true,
            expanded: HashSet::new(),
            detail: None,
            variant: View::default(),
            summary: String::new(),
            actions: VecDeque::new(),
        };
        card.set_runs(runs);
        card
    }
    /// Selects the initial view.
    #[must_use]
    pub fn with_variant(mut self, variant: View) -> Self {
        self.set_variant(variant);
        self
    }
    /// Switches views, closing any detail page.
    pub fn set_variant(&mut self, variant: View) {
        if variant != self.variant {
            self.variant = variant;
            self.open = variant != View::Merge || self.summary.is_empty();
            self.detail = None;
            self.shell.nav.pressed = None;
            self.shell.nav.focus_on(HEADER);
        }
    }
    /// Currently displayed view.
    #[must_use]
    pub fn variant(&self) -> View {
        self.variant
    }
    /// Updates snapshots while preserving focus and expansion by identity.
    /// For duplicate IDs the first entry wins.
    pub fn set_runs(&mut self, mut runs: Vec<AgentRun>) {
        let mut seen = HashSet::new();
        runs.retain(|r| seen.insert(r.id.clone()));
        self.keys.retain(|id, _| seen.contains(id));
        self.expanded.retain(|id| seen.contains(id));
        if self.detail.as_ref().is_some_and(|id| !seen.contains(id)) {
            self.detail = None;
            self.shell.nav.focus_on(HEADER);
        }
        for run in &runs {
            self.keys.entry(run.id.clone()).or_insert_with(|| {
                let key = self.next;
                self.next += STRIDE;
                key
            });
        }
        self.runs = runs;
    }
    /// Snapshots in presentation order.
    #[must_use]
    pub fn runs(&self) -> &[AgentRun] {
        &self.runs
    }
    /// Supplies combined output. Collapse once on arrival, preserving the user's
    /// choice to inspect the list during subsequent streaming updates.
    pub fn set_summary(&mut self, value: impl Into<String>) {
        let value = value.into();
        if self.variant == View::Merge && self.summary.is_empty() != value.is_empty() {
            self.open = value.is_empty();
        }
        self.summary = value;
    }
    /// Whether a specific run's details are visible.
    #[must_use]
    pub fn is_expanded(&self, id: &str) -> bool {
        self.open
            && match self.variant {
                View::Details => self.detail.as_deref() == Some(id),
                View::Expand => self.expanded.contains(id),
                _ => false,
            }
    }
    /// Removes the oldest user command, if any.
    pub fn take_action(&mut self) -> Option<(String, Action)> {
        self.actions.pop_front()
    }
    fn back(&mut self) {
        let key = self
            .detail
            .take()
            .and_then(|id| self.keys.get(&id).copied());
        self.shell.nav.focus_on(key.unwrap_or(HEADER));
    }
    fn counts(&self) -> (usize, usize) {
        self.runs.iter().fold((0, 0), |(running, done), run| {
            (
                running + usize::from(run.status == Status::Running),
                done + usize::from(run.status == Status::Completed),
            )
        })
    }
    fn title(&self) -> String {
        let (active, done) = self.counts();
        let total = self.runs.len();
        if total == 0 {
            "No agent runs".into()
        } else if active > 0 {
            format!("{active} of {total} running")
        } else if done == total {
            format!("{done} completed")
        } else if self.runs.iter().any(|r| r.status == Status::Failed) {
            format!("{done} of {total} done · failed")
        } else if self.runs.iter().any(|r| r.status == Status::Paused) {
            "Agents paused".into()
        } else if self.runs.iter().any(|r| r.status == Status::Queued) {
            "Agents queued".into()
        } else {
            "Agents stopped".into()
        }
    }
}
fn activity(status: Status) -> ActivityState {
    match status {
        Status::Running => ActivityState::Working,
        Status::Completed => ActivityState::Done,
        Status::Failed => ActivityState::Failed,
        Status::Queued => ActivityState::Queued,
        Status::Paused => ActivityState::NeedsInput,
        Status::Stopped => ActivityState::Idle,
    }
}

// Measure and draw with the same cursor. Section breaks and row gaps are
// charged exactly once, including when a command wraps to a second line.
struct Column<'a, 't> {
    doc: Doc,
    ctx: &'a UiContext<'t>,
    x: f32,
    y: f32,
    width: f32,
}
impl Column<'_, '_> {
    fn block(&mut self, h: f32) -> Rect {
        let r = Rect::new(self.x, self.y, self.width, h);
        self.y += h;
        r
    }
    fn rule(&mut self) {
        let t = self.ctx.theme;
        self.y += t.spacing.s2;
        self.doc.line(
            Point::new(self.x, self.y),
            Point::new(self.x + self.width, self.y),
            t.palette.border_subtle,
        );
        self.y += t.spacing.s2;
    }
    fn paragraph(&mut self, label: &str, body: &str) {
        if body.is_empty() {
            return;
        }
        let t = self.ctx.theme;
        let m = metrics(self.ctx);
        self.y += t.spacing.s3;
        let r = self.block(font::line_height(m.label));
        self.doc.text(r, label, m.label, t.palette.muted);
        self.y += t.spacing.s1;
        self.y += self
            .doc
            .para(self.x, self.y, self.width, body, m.copy, t.palette.text);
    }
    fn meter(&mut self, value: f32) {
        let t = self.ctx.theme;
        self.y += t.spacing.s2;
        let r = self.block(t.spacing.s1_5);
        self.doc
            .rect(r, t.radii.pill, Some(t.palette.border_subtle), None);
        if value > 0. {
            self.doc.rect(
                Rect::new(r.x, r.y, r.width * value.clamp(0., 1.), r.height),
                t.radii.pill,
                Some(t.palette.accent_ink),
                None,
            );
        }
    }
    fn run(&mut self, run: &AgentRun, key: u64, view: View, expanded: bool) {
        let t = self.ctx.theme;
        let p = t.palette;
        let s = t.spacing;
        let m = metrics(self.ctx);
        let lh = font::line_height(m.copy);
        let caption = font::line_height(m.label);
        let row = self.block((lh + caption + s.s1 + s.s2).max(m.row));
        let time = run.elapsed_label();
        let step = run
            .current_step()
            .map(|step| step.label.as_str())
            .unwrap_or_default();
        let expandable = matches!(view, View::Expand | View::Details);
        let info = format!("{} · {} · {}", run.status.label(), step, time);
        let mut stop = Stop::new(key, row, &run.name).described(&info);
        stop = match view {
            View::Expand => stop.chrome(Chrome::Row).expanded(expanded).arrow(),
            View::Details => stop.chrome(Chrome::Row).arrow(),
            _ => stop.passive(AccessRole::ListItem),
        };
        self.doc.stop(stop);
        let indent = m.icon + s.s2;
        let x = row.x + indent;
        let mut right = row.right();
        if expandable {
            right -= m.icon + s.s1;
            self.doc.icon(
                Rect::new(right, row.center().y - m.icon * 0.5, m.icon, m.icon),
                if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                p.muted,
            );
            right -= s.s1;
        }
        let y = row.center().y - (lh + caption + s.s1) * 0.5;
        self.doc.status(
            Point::new(row.x + m.icon * 0.5, y + lh * 0.5),
            activity(run.status),
        );
        let clock = text_width(&time, m.label)
            .ceil()
            .min((right - x).max(0.) * 0.5);
        self.doc.text(
            Rect::new(right - clock, y, clock, lh),
            &time,
            m.label,
            p.muted,
        );
        self.doc.text(
            Rect::new(x, y, (right - x - clock - s.s2).max(0.), lh),
            &run.name,
            m.copy,
            p.text,
        );
        let state = if step.is_empty() {
            run.status.label().to_owned()
        } else {
            format!("{} · {step}", run.status.label())
        };
        self.doc.text(
            Rect::new(x, y + lh + s.s1, (right - x).max(0.), caption),
            &state,
            m.label,
            p.muted,
        );
        if view == View::Controls {
            self.controls(run, key);
        }
        if view == View::Expand && expanded {
            self.timeline(run, key, false);
        }
        if view == View::Progress {
            self.meter(run.progress());
        }
    }
    fn controls(&mut self, run: &AgentRun, key: u64) {
        let t = self.ctx.theme;
        let m = metrics(self.ctx);
        let gap = t.spacing.s2.max(m.gap);
        let mut x = self.x + m.icon + gap;
        let mut placed = false;
        for (i, action) in ACTIONS.into_iter().enumerate() {
            if !run.status.allows(action) {
                continue;
            }
            let width = (text_width(action.label(), m.copy).ceil() + t.spacing.s3 * 2.)
                .max(m.row)
                .min(self.width);
            if !placed || x + width > self.x + self.width {
                if placed {
                    self.y += m.row;
                }
                self.y += gap;
                if placed || x + width > self.x + self.width {
                    x = self.x;
                }
            }
            let rect = Rect::new(x, self.y, width, m.row);
            let mut button = Stop::new(
                key + 1 + i as u64,
                rect,
                format!("{} {}", action.label(), run.name),
            )
            .chrome(Chrome::Button(ButtonVariant::Secondary))
            .arrow();
            button.text = action.label().into();
            self.doc.stop(button);
            placed = true;
            x += width + gap;
        }
        if placed {
            self.y += m.row;
        }
    }
    fn timeline(&mut self, run: &AgentRun, key: u64, full: bool) {
        let top = self.y;
        let t = self.ctx.theme;
        let m = metrics(self.ctx);
        let mut description = String::new();
        if full {
            self.paragraph("Subagent of", &run.parent);
            self.paragraph("Reasoning", &run.reasoning);
            description.push_str(&format!("{}\n{}\n", run.parent, run.reasoning));
        }
        if !run.steps.is_empty() {
            self.y += t.spacing.s3;
            let title = self.block(font::line_height(m.label));
            self.doc.text(title, "Tool calls", m.label, t.palette.muted);
        }
        for step in &run.steps {
            self.y += t.spacing.s2;
            let indent = m.icon + t.spacing.s2;
            let x = self.x + indent;
            let width = (self.width - indent).max(0.);
            self.doc.status(
                Point::new(
                    self.x + m.icon * 0.5,
                    self.y + font::line_height(m.copy) * 0.5,
                ),
                activity(step.status),
            );
            self.y += self
                .doc
                .para(x, self.y, width, &step.label, m.copy, t.palette.text);
            let mut line = format!(
                "{} · {:.1}s",
                step.status.label(),
                step.elapsed_ms as f64 / 1000.
            );
            if !step.detail.is_empty() {
                line.push_str(" · ");
                line.push_str(&step.detail);
            }
            self.y += t.spacing.s0_5
                + self
                    .doc
                    .para(x, self.y, width, &line, m.label, t.palette.muted);
            description.push_str(&format!("{} · {line}\n", step.label));
        }
        self.paragraph("Result", &run.result);
        description.push_str(&run.result);
        if self.y == top {
            self.paragraph("Steps", "No calls yet");
            description.push_str("No calls yet");
        }
        self.doc.stop(
            Stop::new(
                key + 5,
                Rect::new(self.x, top, self.width, self.y - top),
                description,
            )
            .passive(AccessRole::StaticText),
        );
    }
}
impl Model for AgentRuns {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "AgentRuns"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named("Agent runs")
            .described(self.title())
    }
    fn build(&self, o: Point, width: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let p = t.palette;
        let m = metrics(ctx);
        let mut col = Column {
            doc: Doc::new(),
            ctx,
            x: o.x + m.pad,
            y: o.y + m.pad,
            width: (width - 2. * m.pad).max(0.),
        };
        let header = col.block(m.row);
        if let Some(run) = self
            .runs
            .iter()
            .find(|r| Some(&r.id) == self.detail.as_ref())
        {
            col.doc.stop(
                Stop::new(BACK, header, "Back to all agents")
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .arrow(),
            );
            col.rule();
            let key = self.keys[&run.id];
            col.run(run, key, View::LiveStatus, false);
            col.timeline(run, key, true);
        } else {
            let merged = self.variant == View::Merge && !self.summary.is_empty();
            let label = if self.open {
                "Hide agent runs"
            } else {
                "Show runs"
            };
            let title = self.title();
            let title_box = col.doc.disclosure(header, HEADER, label, self.open, ctx);
            col.doc.text(
                title_box,
                if merged && !self.open {
                    "Merged result"
                } else {
                    &title
                },
                m.copy,
                p.text,
            );
            if self.variant == View::Progress && !self.runs.is_empty() {
                let done = self.counts().1;
                let progress = format!("{done} of {} done", self.runs.len());
                let r = col.block(font::line_height(m.label));
                col.doc
                    .stop(Stop::new(PROGRESS, r, &progress).passive(AccessRole::Status));
                col.doc.text(r, &progress, m.label, p.muted);
                col.meter(done as f32 / self.runs.len() as f32);
            }
            if merged {
                col.rule();
                let h = col
                    .doc
                    .para(col.x, col.y, col.width, &self.summary, m.copy, p.text);
                let block = col.block(h);
                col.doc
                    .stop(Stop::new(SUMMARY, block, &self.summary).passive(AccessRole::StaticText));
            }
            if self.open && !self.runs.is_empty() {
                col.rule();
                for (i, run) in self.runs.iter().enumerate() {
                    if i > 0 {
                        col.y += t.spacing.s3;
                    }
                    col.run(
                        run,
                        self.keys[&run.id],
                        self.variant,
                        self.is_expanded(&run.id),
                    );
                }
            }
        }
        let h = col.y + m.pad - o.y;
        col.doc.height = h;
        col.doc.card_behind(Rect::new(o.x, o.y, width, h), t);
        col.doc
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if ctx.is_focused(self.shell.id)
            && self.detail.is_some()
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            )
        {
            self.back();
            Some(EventResponse::HANDLED_REPAINT)
        } else {
            None
        }
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        if key == HEADER {
            self.open = !self.open;
        } else if key == BACK {
            self.back();
        } else {
            let base = key - key % STRIDE;
            let Some(run) = self.runs.iter().find(|r| self.keys[&r.id] == base) else {
                return EventResponse::IGNORED;
            };
            match (self.variant, key - base) {
                (View::Details, 0) => {
                    self.detail = Some(run.id.clone());
                    self.shell.nav.focus_on(BACK);
                }
                (View::Expand, 0) => {
                    if !self.expanded.remove(&run.id) {
                        self.expanded.insert(run.id.clone());
                    }
                }
                (View::Controls, offset @ 1..=4) => {
                    let action = ACTIONS[offset as usize - 1];
                    if !run.status.allows(action) {
                        return EventResponse::IGNORED;
                    }
                    // A command the host has not taken yet is not issued twice.
                    let command = (run.id.clone(), action);
                    if !self.actions.contains(&command) {
                        self.actions.push_back(command);
                    }
                }
                _ => return EventResponse::IGNORED,
            }
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(AgentRuns);
