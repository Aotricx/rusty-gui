//! A titled [`Plan`] checklist and a [`TaskList`] with nested file references.
use super::common::{
    Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width, tick_phase,
};
use crate::{
    AccessRole, EventResponse, IconName, Point, Rect, Semantics, UiContext, font,
    widgets::ActivityState,
};

/// One line of a [`Plan`].
#[derive(Clone, Debug)]
pub struct PlanStep {
    /// What will happen.
    pub text: String,
    /// Lifecycle of the step.
    pub state: ActivityState,
}

impl PlanStep {
    /// Creates a step.
    #[must_use]
    pub fn new(text: impl Into<String>, state: ActivityState) -> Self {
        Self {
            text: text.into(),
            state,
        }
    }
}

/// A collapsible plan card: title, summary and a checklist with live progress.
#[derive(Debug)]
pub struct Plan {
    shell: Shell,
    title: String,
    description: Option<String>,
    revision: String,
    added: Vec<bool>,
    removed: Vec<String>,
    show_all: bool,
    steps: Vec<PlanStep>,
    open: bool,
    streaming: bool,
    stopped: Option<String>,
    phase: f32,
}

impl Plan {
    /// Creates an open plan.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            shell: Shell::new(),
            title: title.into(),
            description: None,
            revision: String::new(),
            added: vec![],
            removed: vec![],
            show_all: false,
            steps: Vec::new(),
            open: true,
            streaming: false,
            stopped: None,
            phase: 0.,
        }
    }
    /// Adds a short summary under the title.
    #[must_use]
    pub fn with_description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// Sets the checklist.
    #[must_use]
    pub fn with_steps(mut self, steps: Vec<PlanStep>) -> Self {
        self.added.clear();
        self.removed.clear();
        self.revision.clear();
        self.steps = steps;
        self
    }
    /// Marks the plan as still being written.
    #[must_use]
    pub fn with_streaming(mut self, streaming: bool) -> Self {
        self.streaming = streaming;
        self
    }
    /// Says that the run ended early, with a short public reason or an empty one. Steps that were
    /// working or waiting show as stopped and queued ones as not started. The steps keep their
    /// states, so `None` shows them live again. This never cancels any work.
    pub fn set_stopped(&mut self, reason: Option<&str>) {
        self.stopped = reason.map(super::workbench::one_line);
    }
    /// Sets whether the body is visible.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Appends a step while the plan streams in.
    pub fn push_step(&mut self, step: PlanStep) {
        self.steps.push(step);
    }
    /// Replace the live checklist without changing its disclosure or streaming state.
    /// Use the new order and keep each matching step’s state by exact text. Use [Self::set_step_state] for status
    /// changes. An empty reason suppresses the change list and all New marks.
    pub fn revise(&mut self, steps: Vec<PlanStep>, reason: impl AsRef<str>) {
        self.revision =
            super::workbench::bounded(reason.as_ref().trim(), super::workbench::MAX_NAME);
        self.show_all = false;
        self.added.clear();
        self.removed.clear();
        // Match repeated names once per occurrence without scanning the list for each step.
        let mut previous = std::collections::HashMap::new();
        for (i, step) in self.steps.iter().enumerate() {
            previous
                .entry(step.text.as_str())
                .or_insert_with(std::collections::VecDeque::new)
                .push_back(i);
        }
        let mut kept = vec![false; self.steps.len()];
        let mut next = steps;
        for step in &mut next {
            let old = previous
                .get_mut(step.text.as_str())
                .and_then(|matches| matches.pop_front());
            if let Some(i) = old {
                kept[i] = true;
                step.state = self.steps[i].state;
            }
            if !self.revision.is_empty() {
                self.added.push(old.is_none());
            }
        }
        let old = std::mem::replace(&mut self.steps, next);
        if !self.revision.is_empty() {
            self.removed = old
                .into_iter()
                .zip(kept)
                .filter_map(|(step, kept)| (!kept).then_some(step.text))
                .collect();
        }
    }
    /// Updates one step.
    pub fn set_step_state(&mut self, index: usize, state: ActivityState) {
        if let Some(s) = self.steps.get_mut(index) {
            s.state = state;
        }
    }
    /// Starts or stops the streaming shimmer.
    pub fn set_streaming(&mut self, streaming: bool) {
        self.streaming = streaming;
    }
    /// Whether the plan is still streaming.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        self.streaming
    }
    /// Opens or closes the body.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }
    /// Whether the body is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Steps already done.
    #[must_use]
    pub fn completed(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| s.state == ActivityState::Done)
            .count()
    }
    /// Progress wording such as `2 of 5`.
    #[must_use]
    pub fn progress_label(&self) -> String {
        format!("{} of {}", self.completed(), self.steps.len())
    }
}

impl Model for Plan {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let mut y = o.y + m.pad;
        let head = d.disclosure(Rect::new(ix, y, iw, m.row), 0, &self.title, self.open, ctx);
        let prog = self.progress_label();
        let pw = text_width(&prog, m.label);
        let title = Rect::new(
            head.x,
            head.y,
            (head.width - pw - s.s2).max(0.),
            head.height,
        );
        let live = self.streaming && self.stopped.is_none();
        if live {
            d.shimmer(title, &self.title, m.copy, self.phase);
        } else {
            d.text(title, &self.title, m.copy, p.text);
        }
        d.text(
            Rect::new(
                (head.right() - pw).max(head.x),
                head.y,
                pw.min(head.width),
                head.height,
            ),
            &prog,
            m.label,
            p.muted,
        );
        y += m.row;
        let tx = ix + s.s2 + m.icon + s.s2;
        let tw = (ix + iw - tx - s.s2).max(1.);
        // A closed card has to say it too.
        if let Some(reason) = &self.stopped {
            let top = y + s.s1;
            let line = font::line_height(m.label);
            d.strong(Rect::new(tx, top, tw, line), "Stopped", m.label, p.text);
            y = top + line;
            let mut says = "Stopped".to_owned();
            if !reason.trim().is_empty() {
                y += s.s1;
                y += d.para(tx, y, tw, reason, m.copy, p.muted);
                says = format!("Stopped · {reason}");
            }
            super::workbench::announce(&mut d, 4, Rect::new(tx, top, tw, y - top), &says);
            y += s.s2;
        }
        if self.open {
            if !self.revision.is_empty() {
                let start = y + s.s2;
                y = start;
                let line = font::line_height(m.label);
                d.strong(Rect::new(tx, y, tw, line), "Plan changed", m.label, p.text);
                y += line + s.s1;
                y += d.para(tx, y, tw, &self.revision, m.copy, p.muted);
                let rail = Rect::new(ix + s.s2 + m.icon * 0.5 - s.s0_5, start, s.s1, y - start);
                d.rect(rail, s.s0_5, Some(p.muted), None);
                super::workbench::announce(
                    &mut d,
                    1,
                    Rect::new(tx, start, tw, y - start),
                    &format!("Plan changed. {}", self.revision),
                );
                y += s.s3;
            }
            if let Some(desc) = &self.description {
                y += m.gap;
                y += d.para(tx, y, tw, desc, m.copy, p.muted) + s.s2;
            }
            let lh = font::line_height(m.copy);
            for (index, step) in self.steps.iter().enumerate() {
                y += s.s1;
                let new = self.added.get(index) == Some(&true);
                let mut width = tw;
                if new {
                    let tag = super::workbench::tag_width("New", t);
                    super::workbench::tag(&mut d, tx + tw - tag, y + lh * 0.5, "New", p.text, t);
                    width = (tw - tag - s.s2).max(1.);
                }
                let cut = self.stopped.is_some()
                    && matches!(
                        step.state,
                        ActivityState::Working | ActivityState::NeedsInput
                    );
                let state = match step.state {
                    _ if cut => "Stopped",
                    ActivityState::Queued if self.stopped.is_some() => "Not started",
                    state => state.label(),
                };
                let h = d.para(
                    tx,
                    y,
                    width,
                    &step.text,
                    m.copy,
                    if matches!(step.state, ActivityState::Idle | ActivityState::Queued) {
                        p.muted
                    } else {
                        p.text
                    },
                );
                let row = Rect::new(ix, y, iw, h.max(lh));
                d.stop(
                    Stop::new(
                        1000 + index as u64,
                        row,
                        format!("{}, {}{}", step.text, state, if new { ", New" } else { "" }),
                    )
                    .passive(AccessRole::ListItem),
                );
                let mark = Point::new(ix + s.s2 + m.icon * 0.5, y + lh * 0.5);
                if cut {
                    let r = Rect::new(mark.x - m.icon * 0.5, mark.y - m.icon * 0.5, m.icon, m.icon);
                    d.icon(r, IconName::Stop, p.muted);
                } else {
                    d.status(mark, step.state);
                }
                y += h.max(lh) + s.s1;
            }
            if !self.removed.is_empty() {
                y += s.s2;
                d.line(Point::new(tx, y), Point::new(tx + tw, y), p.border_subtle);
                y += s.s2;
                let heading = Rect::new(tx, y, tw, font::line_height(m.label));
                d.strong(heading, "No longer planned", m.label, p.muted);
                d.stop(Stop::new(2, heading, "No longer planned").passive(AccessRole::StaticText));
                y = heading.bottom();
                let shown = if self.show_all { self.removed.len() } else { 3 };
                for (i, text) in self.removed.iter().take(shown).enumerate() {
                    y += s.s1;
                    let h = d.para(tx, y, tw, text, m.copy, p.muted).max(lh);
                    let mid = y + lh * 0.5;
                    d.line(
                        Point::new(ix + s.s2, mid),
                        Point::new(ix + s.s2 + m.icon, mid),
                        p.muted,
                    );
                    d.stop(
                        Stop::new(
                            1000 + (self.steps.len() + i) as u64,
                            Rect::new(tx, y, tw, h),
                            text,
                        )
                        .passive(AccessRole::ListItem),
                    );
                    y += h;
                    if i == 2 && self.removed.len() > 3 {
                        y += m.gap;
                        let label = if self.show_all {
                            "Show fewer".into()
                        } else {
                            format!("Show {} more", self.removed.len() - 3)
                        };
                        let r = d.disclosure(
                            Rect::new(ix, y, iw, m.row),
                            3,
                            &label,
                            self.show_all,
                            ctx,
                        );
                        d.text(r, &label, m.copy, p.text);
                        y += m.row;
                    }
                }
            }
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(format!("Plan: {}", self.title))
            .described(self.progress_label())
    }
    fn node_name(&self) -> &'static str {
        "Plan"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == 3 {
            self.show_all = !self.show_all;
        } else {
            self.open = !self.open;
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        let live = self.streaming && self.stopped.is_none();
        tick_phase(&mut self.phase, dt_ms, live, ctx)
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        self.streaming && self.stopped.is_none() && !ctx.theme.motion.reduced
    }
}
model_widget!(Plan);

/// One entry of a [`TaskList`].
#[derive(Clone, Debug)]
pub struct TaskItem {
    /// Task title.
    pub title: String,
    /// Lifecycle of the task.
    pub state: ActivityState,
    /// Files the task touches; each is a clickable reference.
    pub files: Vec<String>,
}

impl TaskItem {
    /// Creates a task without file references.
    #[must_use]
    pub fn new(title: impl Into<String>, state: ActivityState) -> Self {
        Self {
            title: title.into(),
            state,
            files: Vec::new(),
        }
    }
    /// Attaches file references shown when the task is expanded.
    #[must_use]
    pub fn with_files<I, S>(mut self, files: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.files = files.into_iter().map(Into::into).collect();
        self
    }
}

fn file_key(task: usize, file: usize) -> u64 {
    ((task as u64 + 1) << 32) | (file as u64 + 1)
}

/// The task and file a [`file_key`] names; `None` for header and task keys.
fn file_of(key: u64) -> Option<(usize, usize)> {
    let task = (key >> 32).checked_sub(1)?;
    let file = (key & 0xFFFF_FFFF).checked_sub(1)?;
    Some((task as usize, file as usize))
}

/// A card of tasks with status, a done/total count and expandable file references.
#[derive(Debug)]
pub struct TaskList {
    shell: Shell,
    title: String,
    tasks: Vec<TaskItem>,
    expanded: Vec<bool>,
    open: bool,
    opened: Option<String>,
}

impl TaskList {
    /// Creates an open list.
    #[must_use]
    pub fn new(tasks: Vec<TaskItem>) -> Self {
        Self {
            shell: Shell::new(),
            title: "Tasks".into(),
            expanded: vec![false; tasks.len()],
            tasks,
            open: true,
            opened: None,
        }
    }
    /// Replaces the header title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// Expands a task's file references.
    #[must_use]
    pub fn with_task_expanded(mut self, index: usize, expanded: bool) -> Self {
        self.set_task_expanded(index, expanded);
        self
    }
    /// Expands or collapses a task that has files.
    pub fn set_task_expanded(&mut self, index: usize, expanded: bool) {
        if let (Some(t), Some(e)) = (self.tasks.get(index), self.expanded.get_mut(index)) {
            *e = expanded && !t.files.is_empty();
        }
    }
    /// Whether a task shows its files.
    #[must_use]
    pub fn is_task_expanded(&self, index: usize) -> bool {
        self.expanded.get(index).copied().unwrap_or(false)
    }
    /// Updates a task.
    pub fn set_task_state(&mut self, index: usize, state: ActivityState) {
        if let Some(t) = self.tasks.get_mut(index) {
            t.state = state;
        }
    }
    /// Appends a task.
    pub fn push_task(&mut self, task: TaskItem) {
        self.tasks.push(task);
        self.expanded.push(false);
    }
    /// Done tasks.
    #[must_use]
    pub fn completed(&self) -> usize {
        self.tasks
            .iter()
            .filter(|t| t.state == ActivityState::Done)
            .count()
    }
    /// Count wording such as `2/5`.
    #[must_use]
    pub fn progress_label(&self) -> String {
        format!("{}/{}", self.completed(), self.tasks.len())
    }
    /// Whether the list body is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Opens or closes the list body.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }
    /// Consumes the most recently activated file reference.
    pub fn take_opened_file(&mut self) -> Option<String> {
        self.opened.take()
    }
}

impl Model for TaskList {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let mut y = o.y + m.pad;
        let head = d.disclosure(Rect::new(ix, y, iw, m.row), 0, &self.title, self.open, ctx);
        let prog = self.progress_label();
        let pw = text_width(&prog, m.label);
        d.text(
            Rect::new(
                head.x,
                head.y,
                (head.width - pw - s.s2).max(0.),
                head.height,
            ),
            &self.title,
            m.copy,
            p.text,
        );
        d.text(
            Rect::new(
                (head.right() - pw).max(head.x),
                head.y,
                pw.min(head.width),
                head.height,
            ),
            &prog,
            m.label,
            p.muted,
        );
        y += m.row;
        if self.open {
            let tx = ix + s.s2 + m.icon + s.s2;
            for (i, task) in self.tasks.iter().enumerate() {
                y += m.gap;
                let row = Rect::new(ix, y, iw, m.row);
                let name = format!("{}, {}", task.title, task.state.label());
                let has_files = !task.files.is_empty();
                if has_files {
                    d.stop(
                        Stop::new(i as u64 + 1, row, name)
                            .chrome(Chrome::Row)
                            .expanded(self.expanded[i])
                            .arrow(),
                    );
                } else {
                    d.stop(Stop::new(i as u64 + 1, row, name).passive(AccessRole::ListItem));
                }
                d.status(
                    Point::new(ix + s.s2 + m.icon * 0.5, row.center().y),
                    task.state,
                );
                let mut label = Rect::new(tx, row.y, (row.right() - tx - s.s2).max(0.), row.height);
                if has_files {
                    label.width = (label.width - m.icon - s.s2).max(0.);
                    d.icon(
                        Rect::new(
                            row.right() - s.s2 - m.icon,
                            row.center().y - m.icon * 0.5,
                            m.icon,
                            m.icon,
                        ),
                        if self.expanded[i] {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        p.muted,
                    );
                }
                let idle = matches!(task.state, ActivityState::Idle | ActivityState::Queued);
                d.text(
                    label,
                    &task.title,
                    m.copy,
                    if idle { p.muted } else { p.text },
                );
                y += m.row;
                if self.expanded[i] {
                    for (j, f) in task.files.iter().enumerate() {
                        y += m.gap;
                        let fr = Rect::new(tx - s.s2, y, (ix + iw - tx + s.s2).max(0.), m.row);
                        d.stop(
                            Stop::new(file_key(i, j), fr, format!("Open {f}"))
                                .chrome(Chrome::Row)
                                .arrow(),
                        );
                        d.icon(
                            Rect::new(fr.x + s.s2, fr.center().y - m.icon * 0.5, m.icon, m.icon),
                            IconName::File,
                            p.muted,
                        );
                        let fx = fr.x + s.s2 + m.icon + s.s2;
                        d.text(
                            Rect::new(fx, fr.y, (fr.right() - fx - s.s2).max(0.), fr.height),
                            f,
                            m.label,
                            p.muted,
                        );
                        y += m.row;
                    }
                }
            }
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::List)
            .named(self.title.clone())
            .described(format!("{} done", self.progress_label()))
    }
    fn node_name(&self) -> &'static str {
        "TaskList"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == 0 {
            self.open = !self.open;
        } else if let Some((task, file)) = file_of(key) {
            self.opened = self
                .tasks
                .get(task)
                .and_then(|t| t.files.get(file))
                .cloned();
        } else if let Some(e) = self.expanded.get_mut((key - 1) as usize) {
            *e = !*e;
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(TaskList);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_keys_survive_more_than_sixteen_bits_of_files() {
        for (task, file) in [(0, 0), (0, 65_535), (3, 70_000), (65_535, 1)] {
            assert_eq!(file_of(file_key(task, file)), Some((task, file)));
        }
        assert_eq!(file_of(7), None);
    }
}
