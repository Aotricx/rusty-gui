//! Agent UI widgets: reasoning, plans, tool calls, approvals, queues, subagents, checkpoints,
//! developer artifacts (file trees, stack traces, test results, artifact cards) and agent
//! presence (activity indicators, orbs, avatars, voice sessions).

pub mod activity_indicator;
pub mod agent_avatar;
pub mod artifact_card;
pub mod chain;
pub mod checkpoint;
pub(crate) mod common;
pub mod confirmation;
pub mod file_tree;
pub(crate) mod kit;
pub mod orb;
pub mod plan;
pub mod queue;
pub mod reasoning;
pub mod stack_trace;
pub mod subagent;
pub mod test_results;
pub mod tool_call;
pub mod voice_session;

pub use activity_indicator::{ActivityIndicator, IndicatorSize, IndicatorStyle};
pub use agent_avatar::{AgentAvatar, PATTERN_CELLS, agent_avatar_hues, agent_avatar_pattern};
pub use artifact_card::{ArtifactAction, ArtifactCard, ArtifactKind};
pub use chain::{ChainOfThought, ChainStep};
pub use checkpoint::Checkpoint;
pub use confirmation::{Confirmation, ConfirmationState, Decision, RiskLevel};
pub use file_tree::{FileChange, FileNode, FileTree};
pub use orb::{Orb, OrbSize, OrbState};
pub use plan::{Plan, PlanStep, TaskItem, TaskList};
pub use queue::{Queue, QueueItem, QueueMove, QueueSection};
pub use reasoning::{Reasoning, ThinkingKind, ThinkingState};
pub use stack_trace::{StackFrame, StackTrace};
pub use subagent::Subagent;
pub use test_results::{
    StatusFilter, TestCase, TestFailure, TestResults, TestStatus, TestSuite, format_duration,
};
pub use tool_call::{ToolCall, ToolState};
pub use voice_session::{TalkMode, VoiceCaption, VoiceEvent, VoiceSession};
