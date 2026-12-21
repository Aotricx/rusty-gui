//! A realistic agent-run screen plus a states sheet for the agent-work widgets.
//!
//! Run live:
//!   cargo run --release --example agent_work
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example agent_work -- --snapshot .private/evidence/agent-work-dark.png
//!   cargo run --example agent_work -- --snapshot .private/evidence/agent-work-light.png --light

use std::env;

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{AccessRole, Semantics, font};

/// A small section caption drawn purely from theme tokens.
struct Caption {
    id: WidgetId,
    bounds: Rect,
    text: &'static str,
}

impl Caption {
    fn new(text: &'static str) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            text,
        }
    }
}

impl Widget for Caption {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            c.max_width.min(ctx.theme.spacing.s8 * 8.),
            ctx.theme.control_heights.xs,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, self.text, WidgetRole::Text, r)
            .with_semantics(Semantics::new(AccessRole::Heading(2)).named(self.text))
            .with_contrast(ctx.theme.palette.muted, ctx.theme.palette.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let size = t.type_scale.label;
        let m = font::measure_text(self.text, size, FontWeight::SemiBold);
        c.draw_text(
            self.text,
            Point::new(
                self.bounds.x + t.spacing.s1,
                self.bounds.center().y - m.height * 0.5,
            ),
            size,
            FontWeight::SemiBold,
            t.palette.muted,
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn fill() -> Sizing {
    Sizing::new(Length::Fill, Length::Shrink)
}

/// Builds the agent-run screen; public so the film recorder can drive it.
pub fn build(theme: &Theme) -> Scrollable<Row> {
    let gap = theme.spacing.s4;
    let reasoning = Reasoning::new()
        .with_text(
            "The failing test only breaks when two sessions refresh at once.\n\
             A lock around the token cache is the smallest fix; moving refresh behind a queue \
             would be cleaner but touches every caller.",
        )
        .with_duration_secs(12)
        .with_open(true);
    let chain = ChainOfThought::new(vec![
        ChainStep::new("Read the failing test output", ActivityState::Done),
        ChainStep::new("Search the codebase for token refresh", ActivityState::Done)
            .with_detail("Found three call sites; two already hold the session lock.")
            .with_results(["src/auth/refresh.rs", "src/auth/session.rs", "docs/auth.md"])
            .with_images(["Refresh sequence diagram"]),
        ChainStep::new("Add the lock and a regression test", ActivityState::Working),
        ChainStep::new("Run the full suite", ActivityState::Queued),
    ])
    .with_step_expanded(1, true);
    let read_call = ToolCall::new("read_file", ToolState::Completed)
        .with_duration("84ms")
        .with_params([("path", "src/auth/refresh.rs"), ("lines", "1-120")])
        .with_output("Read 120 lines. refresh_token() takes no lock before updating the cache.")
        .with_open(true);
    let test_call = ToolCall::new("run_tests", ToolState::Running)
        .with_duration("3.1s")
        .with_input_code("{\n  \"filter\": \"auth::refresh\",\n  \"parallel\": true\n}");
    let confirm = Confirmation::new(
        "Run a shell command",
        "The agent wants to remove the stale build directory before re-running the tests.",
    )
    .with_tool("shell: rm -rf target/debug")
    .with_risk(RiskLevel::High);
    let sub = Subagent::new(
        "Reviewer",
        "Checks the change for races",
        ActivityState::Working,
    )
    .with_elapsed("00:42")
    .with_progress(60)
    .with_summary(
        "Read the diff and the two callers. No second lock is taken inside refresh, so \
             nested locking is not a risk.",
    )
    .with_tool_calls(vec![
        ToolCall::new("read_diff", ToolState::Completed).with_duration("0.2s"),
        ToolCall::new("grep_callers", ToolState::Completed).with_duration("0.4s"),
    ])
    .with_open(true);
    let transcript = Column::new()
        .with_gap(gap)
        .push_sized(Caption::new("AGENT RUN"), fill())
        .push_sized(reasoning, fill())
        .push_sized(chain, fill())
        .push_sized(
            Checkpoint::new("Before the refactor").with_time("2:14 PM"),
            fill(),
        )
        .push_sized(read_call, fill())
        .push_sized(test_call, fill())
        .push_sized(confirm, fill())
        .push_sized(sub, fill());

    let plan = Plan::new("Fix the token refresh race")
        .with_description("Serialize refresh calls, then prove it with a regression test.")
        .with_steps(vec![
            PlanStep::new("Reproduce the failure", ActivityState::Done),
            PlanStep::new(
                "Lock the token cache during refresh",
                ActivityState::Working,
            ),
            PlanStep::new("Add a two-session regression test", ActivityState::Queued),
            PlanStep::new(
                "Run the full suite and update the changelog",
                ActivityState::Queued,
            ),
        ]);
    let tasks = TaskList::new(vec![
        TaskItem::new("Locate refresh call sites", ActivityState::Done)
            .with_files(["src/auth/refresh.rs", "src/auth/session.rs"]),
        TaskItem::new("Patch refresh_token", ActivityState::Working)
            .with_files(["src/auth/refresh.rs"]),
        TaskItem::new("Update docs", ActivityState::Queued),
    ])
    .with_task_expanded(0, true);
    let queue = Queue::new(vec![
        QueueSection::new(
            "Up next",
            vec![
                QueueItem::new("a", "Rename the cache module").with_detail("queued 2m ago"),
                QueueItem::new("b", "Add logging around refresh failures"),
                QueueItem::new("c", "Bump the crate version"),
            ],
        ),
        QueueSection::new("Later", vec![QueueItem::new("d", "Tidy the examples")]),
    ]);
    let right = Column::new()
        .with_gap(gap)
        .push_sized(Caption::new("PLAN AND TASKS"), fill())
        .push_sized(plan, fill())
        .push_sized(tasks, fill())
        .push_sized(queue, fill());

    let states = Column::new()
        .with_gap(theme.spacing.s2)
        .push_sized(Caption::new("STATES"), fill())
        .push(ThinkingState::new(ThinkingKind::Thinking))
        .push(ThinkingState::new(ThinkingKind::Searching))
        .push(ThinkingState::new(ThinkingKind::ReadingFiles))
        .push(ThinkingState::new(ThinkingKind::Writing).with_active(false));
    let sheet = Column::new()
        .with_gap(gap)
        .push_sized(states, fill())
        .push_sized(
            Reasoning::new()
                .with_text("Weighing the lock against a refresh queue…")
                .with_streaming(true),
            fill(),
        )
        .push_sized(
            ToolCall::new("deploy_preview", ToolState::AwaitingApproval).with_duration("0.0s"),
            fill(),
        )
        .push_sized(
            ToolCall::new("run_tests", ToolState::Error)
                .with_duration("4.8s")
                .with_error("2 tests failed: refresh_race, refresh_expired")
                .with_open(true),
            fill(),
        )
        .push_sized(
            Confirmation::new(
                "Install a dependency",
                "Add the formatting helper to the project.",
            )
            .with_tool("cargo add")
            .with_risk(RiskLevel::Low)
            .with_state(ConfirmationState::Approved),
            fill(),
        )
        .push_sized(
            Checkpoint::new("After the lock")
                .with_time("2:31 PM")
                .with_confirming(true),
            fill(),
        )
        .push_sized(
            Checkpoint::new("Initial state")
                .with_time("1:58 PM")
                .with_restored(true),
            fill(),
        );

    let rhs = Column::new()
        .with_gap(gap * 1.5)
        .push_sized(right, fill())
        .push_sized(sheet, fill());
    Scrollable::new(
        Row::new()
            .with_gap(gap * 1.5)
            .push_sized(transcript, fill())
            .push_sized(rhs, fill())
            // Its gap keeps the panels clear of the scrollbar.
            .push(Column::new()),
    )
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let light = args.iter().any(|a| a == "--light");
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };

    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let out = args
            .get(pos + 1)
            .map(String::as_str)
            .unwrap_or(".private/evidence/agent-work.png");
        let mut host = HeadlessHost::new(build(&theme), theme, 1280, 1500, 2.0, false);
        let findings = host.audit();
        assert!(findings.is_empty(), "probe audit failed: {findings:#?}");
        if let Err(err) = host.render_to_png(out) {
            eprintln!("Failed to save agent_work snapshot: {err}");
            std::process::exit(1);
        }
        println!("Saved audited 2x snapshot to {out}");
        return;
    }

    let config = WindowConfig::desktop("Agent work — rusty-gui", 1280, 900, theme.clone());
    if let Err(err) = run_window(config, build(&theme)) {
        eprintln!("{err}");
    }
}
