//! Developer artifacts and agent presence widgets.
pub(crate) mod kit;

pub mod activity_indicator;
pub mod agent_avatar;
pub mod artifact_card;
pub mod file_tree;
pub mod orb;
pub mod stack_trace;
pub mod test_results;
pub mod voice_session;

pub use activity_indicator::{ActivityIndicator, IndicatorSize, IndicatorStyle};
pub use agent_avatar::{AgentAvatar, PATTERN_CELLS, agent_avatar_hues, agent_avatar_pattern};
pub use artifact_card::{ArtifactAction, ArtifactCard, ArtifactKind};
pub use file_tree::{FileChange, FileNode, FileTree};
pub use orb::{Orb, OrbSize, OrbState};
pub use stack_trace::{StackFrame, StackTrace};
pub use test_results::{
    StatusFilter, TestCase, TestFailure, TestResults, TestStatus, TestSuite, format_duration,
};
pub use voice_session::{TalkMode, VoiceCaption, VoiceEvent, VoiceSession};
