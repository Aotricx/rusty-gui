//! Agent run snapshots and an optional deterministic, locally driven demo.
//! Applying a command updates the snapshot only. Applications own their worker
//! or service and can replace snapshots as new information arrives.

/// Lifecycle shared by a run and its individual steps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AgentRunStatus {
    /// Waiting for a worker.
    #[default]
    Queued,
    /// In progress.
    Running,
    /// Suspended until resumed.
    Paused,
    /// Finished successfully.
    Completed,
    /// Finished with an error.
    Failed,
    /// Cancelled by the operator.
    Stopped,
}

impl AgentRunStatus {
    /// Human-readable state suitable for display and accessibility.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }

    /// Whether this attempt has ended, including failures and cancellations.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Stopped)
    }

    /// Whether a control for this command can be enabled.
    #[must_use]
    pub fn allows(self, action: AgentRunAction) -> bool {
        match action {
            AgentRunAction::Pause => self == Self::Running,
            AgentRunAction::Resume => self == Self::Paused,
            AgentRunAction::Stop => !self.is_terminal(),
            AgentRunAction::Retry => matches!(self, Self::Failed | Self::Stopped),
        }
    }
}

/// Operator command for a single run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRunAction {
    /// Suspend the current attempt.
    Pause,
    /// Continue a paused attempt.
    Resume,
    /// Cancel unfinished work.
    Stop,
    /// Start a fresh attempt of a failed or stopped run.
    Retry,
}

impl AgentRunAction {
    /// Verb for a button or accessibility action.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Stop => "Stop",
            Self::Retry => "Retry",
        }
    }
}

/// One operation in a run's ordered history.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentRunStep {
    /// Short description of the operation.
    pub label: String,
    /// Optional additional context.
    pub detail: String,
    /// Active execution time, excluding waits and pauses.
    pub elapsed_ms: u64,
    /// State of the operation.
    pub status: AgentRunStatus,
}

impl AgentRunStep {
    /// Creates a queued operation.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// Adds context for the step.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Sets the step's state.
    #[must_use]
    pub fn with_status(mut self, status: AgentRunStatus) -> Self {
        self.status = status;
        self
    }

    /// Supplies active execution time.
    #[must_use]
    pub fn with_elapsed_ms(mut self, elapsed_ms: u64) -> Self {
        self.elapsed_ms = elapsed_ms;
        self
    }
}

/// A single run, identified independently of its position in the UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentRun {
    /// Stable caller-assigned key, unique in the displayed collection.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Current lifecycle state.
    pub status: AgentRunStatus,
    /// Ordered work items, if available.
    pub steps: Vec<AgentRunStep>,
    /// Active execution time for the current attempt.
    pub elapsed_ms: u64,
    /// Output or failure message, empty when unavailable.
    pub result: String,
    /// Optional explanation of the task's approach for the details view.
    pub reasoning: String,
    /// Optional parent task or agent name.
    pub parent: String,
}

impl AgentRun {
    /// Creates an empty queued run.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// Sets the overall state without rewriting supplied step history.
    #[must_use]
    pub fn with_status(mut self, status: AgentRunStatus) -> Self {
        self.status = status;
        self
    }

    /// Supplies the step history.
    #[must_use]
    pub fn with_steps(mut self, steps: Vec<AgentRunStep>) -> Self {
        self.steps = steps;
        self
    }

    /// Supplies the elapsed time for the attempt.
    #[must_use]
    pub fn with_elapsed_ms(mut self, elapsed_ms: u64) -> Self {
        self.elapsed_ms = elapsed_ms;
        self
    }

    /// Supplies output or a failure message.
    #[must_use]
    pub fn with_result(mut self, result: impl Into<String>) -> Self {
        self.result = result.into();
        self
    }

    /// Adds an explanation of the task's approach.
    #[must_use]
    pub fn with_reasoning(mut self, reasoning: impl Into<String>) -> Self {
        self.reasoning = reasoning.into();
        self
    }

    /// Names the parent task or agent.
    #[must_use]
    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = parent.into();
        self
    }

    /// The active or interrupted step, the next pending step for a queued run,
    /// or the last step on success. Empty histories return no step.
    #[must_use]
    pub fn current_step(&self) -> Option<&AgentRunStep> {
        if self.status == AgentRunStatus::Completed {
            self.steps.last()
        } else {
            self.steps
                .iter()
                .find(|s| s.status == self.status)
                .or_else(|| self.steps.iter().find(|s| !s.status.is_terminal()))
                .or_else(|| self.steps.last())
        }
    }

    /// Active time as MM:SS, with hours included for runs of an hour or longer.
    #[must_use]
    pub fn elapsed_label(&self) -> String {
        let seconds = self.elapsed_ms / 1000;
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes:02}:{seconds:02}")
        }
    }

    /// Fraction of completed steps. Success is always 1, even without a history.
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.status == AgentRunStatus::Completed {
            return 1.;
        }
        let done = self
            .steps
            .iter()
            .filter(|s| s.status == AgentRunStatus::Completed)
            .count();
        done as f32 / self.steps.len().max(1) as f32
    }

    /// Applies a valid command and returns whether the snapshot changed.
    /// Retry keeps the identity and plan but clears timing and prior output.
    pub fn apply(&mut self, action: AgentRunAction) -> bool {
        use AgentRunStatus::*;
        if !self.status.allows(action) {
            return false;
        }
        match action {
            AgentRunAction::Pause | AgentRunAction::Resume => {
                let next = if action == AgentRunAction::Pause {
                    Paused
                } else {
                    Running
                };
                for step in &mut self.steps {
                    if step.status == self.status {
                        step.status = next;
                    }
                }
                self.status = next;
            }
            AgentRunAction::Stop => {
                for step in &mut self.steps {
                    if !step.status.is_terminal() {
                        step.status = Stopped;
                    }
                }
                self.status = Stopped;
            }
            AgentRunAction::Retry => {
                self.result.clear();
                self.elapsed_ms = 0;
                self.status = Running;
                for (i, step) in self.steps.iter_mut().enumerate() {
                    step.elapsed_ms = 0;
                    step.status = if i == 0 { Running } else { Queued };
                }
            }
        }
        true
    }
}

/// Optional demonstration with four independent local runs. No background
/// tasks are started. Feed elapsed time to [Self::advance] while [Self::is_active].
/// The failed test run waits for an explicit retry, which then succeeds.
#[derive(Clone, Debug)]
pub struct AgentRunsDemo {
    runs: [AgentRun; 4],
    queue_ms: u64,
    fractions: [f64; 4],
}

const STEP_MS: u64 = 3_000;
const OUTPUTS: [&str; 4] = [
    "Found three sources for the trail guide.",
    "Indexed 12 trails and four trailheads.",
    "All 18 map checks passed.",
    "Saved the route notes for review.",
];

impl Default for AgentRunsDemo {
    fn default() -> Self {
        use AgentRunStatus::*;
        let task = |id: &str, name: &str, explanation: &str, steps: [(&str, &str); 3]| {
            AgentRun::new(id, name)
                .with_reasoning(explanation)
                .with_parent("Trail guide")
                .with_steps(
                    steps
                        .map(|(name, detail)| AgentRunStep::new(name).with_detail(detail))
                        .into(),
                )
        };
        let mut runs = [
            task(
                "research",
                "Research",
                "Check recent reports for changes to trail access.",
                [
                    ("Find reports", "Locate the latest park bulletins."),
                    ("Verify dates", "Compare notices with the current season."),
                    ("Collect sources", "Save the reports used in the guide."),
                ],
            ),
            task(
                "map-index",
                "Map index",
                "Group routes by trailhead to support nearby searches.",
                [
                    ("Read routes", "Open the trail map."),
                    ("Match trailheads", "Group routes by starting point."),
                    ("Build index", "Save the searchable map."),
                ],
            ),
            task(
                "tests",
                "Tests",
                "Check that every route opens at the right trailhead.",
                [
                    ("Load fixtures", "Read the sample routes."),
                    ("Check links", "Open each route from the map."),
                    ("Verify distances", "Compare route lengths with the guide."),
                ],
            ),
            task(
                "notes",
                "Notes",
                "Summarize the route details for the guide editor.",
                [
                    ("Read itinerary", "Review the selected trails."),
                    ("Draft notes", "List distances and access details."),
                    ("Save draft", "Send the notes to the review queue."),
                ],
            ),
        ];
        set_time(&mut runs[0], 4_000, OUTPUTS[0]);
        set_time(&mut runs[1], 9_000, OUTPUTS[1]);
        set_time(&mut runs[2], 5_000, OUTPUTS[2]);
        runs[2].steps[1].status = Failed;
        runs[2].status = Failed;
        runs[2].result = "The map service timed out. Retry the checks.".into();
        Self {
            runs,
            queue_ms: 2_000,
            fractions: [0.; 4],
        }
    }
}

// Derive all crossed boundaries directly from the attempt clock. Even an
// arbitrarily large frame takes one pass over the steps.
fn set_time(run: &mut AgentRun, elapsed: u64, output: &str) {
    use AgentRunStatus::*;
    let total = run.steps.len() as u64 * STEP_MS;
    run.elapsed_ms = elapsed.min(total);
    let current = run.elapsed_ms / STEP_MS;
    for (index, step) in run.steps.iter_mut().enumerate() {
        let index = index as u64;
        step.elapsed_ms = run.elapsed_ms.saturating_sub(index * STEP_MS).min(STEP_MS);
        step.status = if index < current {
            Completed
        } else if index == current {
            Running
        } else {
            Queued
        };
    }
    run.status = if run.elapsed_ms == total {
        run.result = output.into();
        Completed
    } else {
        Running
    };
}

impl AgentRunsDemo {
    /// Current snapshots in display order.
    #[must_use]
    pub fn runs(&self) -> &[AgentRun] {
        &self.runs
    }

    /// Whether a later frame can change a run without user input.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.runs
            .iter()
            .any(|r| matches!(r.status, AgentRunStatus::Running | AgentRunStatus::Queued))
    }

    /// Whether every attempt has ended. Paused work remains unfinished.
    #[must_use]
    pub fn finished(&self) -> bool {
        self.runs.iter().all(|r| r.status.is_terminal())
    }

    /// Overall state, including any action needed after the last run settles.
    #[must_use]
    pub fn summary(&self) -> &str {
        use AgentRunStatus::*;
        let has = |state| self.runs.iter().any(|r| r.status == state);
        if self.is_active() {
            "Preparing the trail guide"
        } else if has(Paused) {
            "Waiting for paused work to resume"
        } else if has(Failed) {
            "Map checks failed. Retry Tests to continue."
        } else if has(Stopped) {
            "Some work was stopped"
        } else {
            "Trail guide ready for review"
        }
    }

    /// Targets a run by stable ID. Unknown IDs and invalid commands are inert.
    pub fn apply(&mut self, id: &str, action: AgentRunAction) -> bool {
        let Some(index) = self.runs.iter().position(|r| r.id == id) else {
            return false;
        };
        if !self.runs[index].apply(action) {
            return false;
        }
        if action == AgentRunAction::Retry {
            self.fractions[index] = 0.;
        }
        true
    }

    /// Advances active work by a finite, positive time delta. Returns true
    /// only when a displayed second, step, status or output changes. A false
    /// result can still mean a timer is needed, see [Self::is_active].
    pub fn advance(&mut self, dt_ms: f32) -> bool {
        use AgentRunStatus::*;
        if !dt_ms.is_finite() || dt_ms <= 0. {
            return false;
        }
        let mut changed = false;
        for (i, run) in self.runs.iter_mut().enumerate() {
            if !matches!(run.status, Running | Queued) {
                continue;
            }
            let delta = self.fractions[i] + f64::from(dt_ms);
            self.fractions[i] = delta.fract();
            let mut ms = delta as u64;
            if run.status == Queued {
                let wait = self.queue_ms.min(ms);
                self.queue_ms -= wait;
                if self.queue_ms > 0 {
                    continue;
                }
                ms -= wait;
                changed = true;
            }
            let previous = run.elapsed_ms / 1000;
            set_time(run, run.elapsed_ms.saturating_add(ms), OUTPUTS[i]);
            changed |= previous != run.elapsed_ms / 1000;
        }
        changed
    }
}
