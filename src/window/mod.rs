//! Multi-window state registry, window settings, and window lifecycle commands.

pub mod command;
pub mod registry;
pub mod settings;

pub use command::WindowCommand;
pub use registry::{WindowRegistry, WindowState};
pub use settings::{PanelStyle, WindowKind, WindowSettings};

mod accessibility;
pub use accessibility::{AccessibilityNode, AccessibilityTree, Role};
pub use command::{WindowAction, WindowCommandExecutor};
