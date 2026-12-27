//! Agent UI widgets: conversations (messages, prompt input, model selection, citations),
//! agent work (reasoning, plans, tool calls, approvals, queues, subagents, checkpoints),
//! developer artifacts (file trees, stack traces, test results, artifact cards) and agent
//! presence (activity indicators, orbs, avatars, voice sessions).

pub mod activity_indicator;
pub mod agent_avatar;
pub mod artifact_card;
pub mod chain;
pub mod character;
pub(crate) mod chat_kit;
pub mod checkpoint;
pub mod citation;
pub(crate) mod common;
pub mod confirmation;
pub mod context_usage;
pub mod conversation;
pub mod file_tree;
pub(crate) mod kit;
pub mod message;
pub mod message_actions;
pub mod model_selector;
pub mod orb;
pub mod plan;
pub mod prompt_input;
pub mod queue;
pub mod quota_window;
pub mod reasoning;
pub mod reasoning_effort;
pub mod runs;
pub mod secure_input;
pub mod stack_trace;
pub mod streaming_text;
pub mod subagent;
pub mod suggestions;
pub mod test_results;
pub mod tool_call;
pub mod voice_session;
pub mod workbench;

pub use activity_indicator::{ActivityIndicator, IndicatorSize, IndicatorStyle};
pub use agent_avatar::{AgentAvatar, PATTERN_CELLS, agent_avatar_hues, agent_avatar_pattern};
pub use artifact_card::{ArtifactAction, ArtifactCard, ArtifactKind};
pub use chain::{ChainOfThought, ChainStep};
// Characters and reactions.
pub use character::{
    Celebration, Companion, CompanionBubble, CompanionCrew, CompanionPeek, CompanionSize,
    CompanionState, CrewEvent, CrewMember, HandOff, MoodMeter, MoodReason, MoodScale, Reaction,
    ReactionBurst, ReactionChange, ReactionCount, ReactionPicker, Species,
};
pub use checkpoint::Checkpoint;
pub use citation::{Citation, InlineCitation, Sources};
pub use confirmation::{Confirmation, ConfirmationState, Decision, RiskLevel};
pub use context_usage::{ContextUsage, UsageLevel};
pub use conversation::Conversation;
pub use file_tree::{FileChange, FileNode, FileTree};
pub use message::{Message, MessageRole};
pub use message_actions::{MessageAction, MessageActionEvent, MessageActions, Rating};
pub use model_selector::{ModelChoice, ModelGroup, ModelOption, ModelSelector};
pub use orb::{Orb, OrbSize, OrbState, OrbStyle, OrbTint};
pub use plan::{Plan, PlanStep, TaskItem, TaskList};
pub use prompt_input::{PromptInput, Submission};
pub use queue::{Queue, QueueItem, QueueMove, QueueSection};
pub use quota_window::{QuotaWindow, ResetState};
pub use reasoning::{Reasoning, ThinkingKind, ThinkingState};
pub use reasoning_effort::{EffortLevel, ReasoningEffort};
pub use runs::{AgentRuns, AgentRunsVariant};
pub use secure_input::SecureInput;
pub use stack_trace::{StackFrame, StackTrace};
pub use streaming_text::{StreamingText, TextResponse};
pub use subagent::Subagent;
pub use suggestions::Suggestions;
pub use test_results::{
    StatusFilter, TestCase, TestFailure, TestResults, TestStatus, TestSuite, format_duration,
};
pub use tool_call::{ToolCall, ToolState};
pub use voice_session::{TalkMode, VoiceCaption, VoiceEvent, VoiceSession};
