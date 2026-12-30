use super::*;
use crate::SimpleDate;
mod input;
mod view;
/// Shape and scheduling semantics of a timeline entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// A span of work.
    Work,
    /// A named phase bracket.
    Phase,
    /// An instant, consuming no days.
    Milestone,
}
/// A task in project-local days, with finish-to-start predecessors.
#[derive(Clone, PartialEq, Eq)]
pub struct PlanTask {
    /// Display name.
    pub name: String,
    /// Offset from project origin.
    pub start: u32,
    /// Duration in calendar days.
    pub days: u32,
    /// Indices in input order.
    pub predecessors: Vec<usize>,
    /// Percent complete.
    pub progress: u8,
    /// Calendar mark.
    pub kind: TaskKind,
}
impl PlanTask {
    /// A unit of work. Zero days denotes a milestone.
    pub fn new(name: impl Into<String>, start: u32, days: u32) -> Self {
        Self {
            name: name.into(),
            start,
            days,
            predecessors: vec![],
            progress: 0,
            kind: if days == 0 {
                TaskKind::Milestone
            } else {
                TaskKind::Work
            },
        }
    }
    /// Add a dependency by index.
    pub fn after(mut self, id: usize) -> Self {
        self.predecessors.push(id);
        self
    }
    /// Completion percentage.
    pub fn with_progress(mut self, value: u8) -> Self {
        self.progress = value.min(100);
        self
    }
    /// Render this span as a phase bracket.
    pub fn phase(mut self) -> Self {
        self.kind = TaskKind::Phase;
        self
    }
    fn end(&self) -> u32 {
        self.start.saturating_add(self.days)
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Target {
    Bar(usize),
    Name(usize),
    ZoomIn,
    ZoomOut,
    More,
    Left,
    Right,
    Start(usize),
    Finish(usize),
    Link(usize),
}
#[derive(Clone, Copy)]
enum Handle {
    Move,
    Start,
    Finish,
    Connect,
}
struct Gesture {
    task: usize,
    handle: Handle,
    base: Vec<PlanTask>,
    origin: P,
}
/// Interactive project calendar. The project origin and today marker are independent.
pub struct GanttPlanner {
    hits: Hits<Target>,
    tasks: Vec<PlanTask>,
    critical: Vec<bool>,
    date: SimpleDate,
    today: i32,
    unit: f32,
    scroll: f32,
    first: usize,
    selected: usize,
    capacity: usize,
    chart: R,
    row: f32,
    gesture: Option<Gesture>,
    edits: Vec<usize>,
    history: Vec<Vec<PlanTask>>,
    link: Option<usize>,
    warning: String,
    show_path: bool,
}
desk!(GanttPlanner);
impl GanttPlanner {
    /// Indices of the last transaction's tasks, including successors moved by a dependency.
    /// Read once after each input, including undo.
    pub fn take_edits(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.edits)
    }
    /// Validate references, reject cycles and resolve the earliest legal starts.
    pub fn new(tasks: impl IntoIterator<Item = PlanTask>) -> Result<Self, &'static str> {
        let mut planner = Self {
            hits: Hits::new(),
            tasks: tasks.into_iter().collect(),
            date: SimpleDate::today(),
            today: 0,
            unit: 0.,
            scroll: 0.,
            first: 0,
            selected: 0,
            capacity: 1,
            chart: R::ZERO,
            row: 0.,
            gesture: None,
            edits: vec![],
            history: vec![],
            critical: vec![],
            link: None,
            warning: String::new(),
            show_path: true,
        };
        planner.resolve()?;
        Ok(planner)
    }
    /// Set the first displayed date and offset of the current day.
    pub fn with_calendar(mut self, date: SimpleDate, today: i32) -> Self {
        self.date = date;
        self.today = today;
        self
    }
    /// Scheduled tasks, including live changes.
    pub fn tasks(&self) -> &[PlanTask] {
        &self.tasks
    }
    /// True if delaying this task would delay the finish.
    pub fn critical(&self, i: usize) -> bool {
        self.critical.get(i).copied().unwrap_or(false)
    }
    /// Set loading state.
    pub fn set_loading(&mut self, b: bool) {
        self.hits.loading = b
    }
    // Topological forward pass followed by latest permissible finishes.
    fn resolve(&mut self) -> Result<(), &'static str> {
        let count = self.tasks.len();
        let mut next = vec![Vec::new(); count];
        let mut degree = vec![];
        let mut order = vec![];
        for (i, t) in self.tasks.iter().enumerate() {
            degree.push(t.predecessors.len());
            if t.predecessors.is_empty() {
                order.push(i)
            }
            for &parent in &t.predecessors {
                next.get_mut(parent).ok_or("Missing task")?.push(i)
            }
        }
        let mut cursor = 0;
        let mut finish = 0;
        while let Some(&i) = order.get(cursor) {
            let end = self.tasks[i]
                .start
                .checked_add(self.tasks[i].days)
                .ok_or("Date outside calendar")?;
            finish = finish.max(end);
            for &j in &next[i] {
                self.tasks[j].start = self.tasks[j].start.max(end);
                degree[j] -= 1;
                if degree[j] == 0 {
                    order.push(j)
                }
            }
            cursor += 1;
        }
        if order.len() != count {
            return Err("This link would create a cycle");
        }
        let mut latest = vec![finish; count];
        self.critical.resize(count, false);
        for &i in order.iter().rev() {
            let t = &self.tasks[i];
            self.critical[i] = t.end() == latest[i];
            for &parent in &t.predecessors {
                latest[parent] = latest[parent].min(latest[i] - t.days)
            }
        }
        Ok(())
    }
    fn record(&mut self, base: &[PlanTask]) {
        self.edits = self
            .tasks
            .iter()
            .zip(base)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
    }
    fn save(&mut self, base: Vec<PlanTask>) {
        if let Err(reason) = self.resolve() {
            self.warning = reason.into();
            self.tasks = base;
            let _ = self.resolve();
        } else {
            self.record(&base);
            self.history.push(base);
            self.warning.clear()
        }
    }
    fn connect(&mut self, from: usize, to: usize) {
        if from != to && !self.tasks[to].predecessors.contains(&from) {
            let base = self.tasks.clone();
            self.tasks[to].predecessors.push(from);
            self.save(base)
        }
    }
    fn apply(&mut self, index: usize, handle: Handle, delta: i32) {
        let t = &mut self.tasks[index];
        match handle {
            Handle::Move => t.start = t.start.saturating_add_signed(delta),
            Handle::Start if t.days > 0 => {
                let end = t.end();
                t.start = t.start.saturating_add_signed(delta).min(end - 1);
                t.days = end - t.start
            }
            Handle::Finish if t.days > 0 => t.days = t.days.saturating_add_signed(delta).max(1),
            _ => {}
        }
    }
    fn x(&self, day: u32) -> f32 {
        self.chart.x + (day as f32 - self.scroll) * self.unit
    }
    fn lane(&self, i: usize) -> R {
        R::new(
            self.chart.x,
            self.chart.y + (i as f32 - self.first as f32) * self.row,
            self.chart.width,
            self.row,
        )
    }
    fn bar(&self, i: usize, c: &UiContext) -> R {
        let t = &self.tasks[i];
        let h = c.theme.control_heights.xs;
        let lane = self.lane(i);
        let y = if c.compact {
            lane.bottom() - h - c.theme.spacing.s2
        } else {
            lane.center().y - h / 2.
        };
        let x = self.x(t.start);
        if t.kind == TaskKind::Milestone {
            R::new(x - h / 2., y, h, h)
        } else {
            R::new(x, y, (self.unit * t.days as f32).max(c.theme.spacing.s1), h)
        }
    }
}
