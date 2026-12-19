//! Unified error types for `rusty-gui` subsystems.

use std::fmt;
use std::io;

/// Top-level library error type.
#[derive(Debug)]
pub enum Error {
    /// Widget tree reconciliation failed (e.g. duplicate sibling keys).
    Reconcile(ReconcileError),
    /// Layout computation failed.
    Layout(LayoutError),
    /// Scene rendering or surface presentation failed.
    Render(RenderError),
    /// Clipboard operation failed.
    Clipboard(ClipboardError),
    /// Platform windowing error.
    Window(WindowError),
    /// Underlying I/O error.
    Io(io::Error),
    /// A key binding, key context, predicate or keystroke string was malformed.
    KeyBinding(KeyBindingError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reconcile(e) => write!(f, "reconcile error: {e}"),
            Self::Layout(e) => write!(f, "layout error: {e}"),
            Self::Render(e) => write!(f, "render error: {e}"),
            Self::Clipboard(e) => write!(f, "clipboard error: {e}"),
            Self::Window(e) => write!(f, "window error: {e}"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::KeyBinding(e) => write!(f, "key binding error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ReconcileError> for Error {
    fn from(value: ReconcileError) -> Self {
        Self::Reconcile(value)
    }
}

impl From<LayoutError> for Error {
    fn from(value: LayoutError) -> Self {
        Self::Layout(value)
    }
}

impl From<RenderError> for Error {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}

impl From<ClipboardError> for Error {
    fn from(value: ClipboardError) -> Self {
        Self::Clipboard(value)
    }
}

impl From<WindowError> for Error {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}

impl From<KeyBindingError> for Error {
    fn from(value: KeyBindingError) -> Self {
        Self::KeyBinding(value)
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Errors emitted during declarative element-to-tree reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileError {
    /// Two sibling elements declared the exact same explicit key.
    DuplicateKey(String),
}

impl fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateKey(key) => write!(f, "duplicate sibling key: {key}"),
        }
    }
}

impl std::error::Error for ReconcileError {}

/// Errors emitted during constraint solving and layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// Non-finite (`NaN` or infinite) geometry encountered where finite bounds are required.
    NonFiniteGeometry(String),
    /// Mismatch between expected and actual child count in the persistent tree.
    TreeMismatch {
        /// Expected number of children.
        expected: usize,
        /// Actual number of children found.
        actual: usize,
    },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteGeometry(msg) => write!(f, "non-finite geometry: {msg}"),
            Self::TreeMismatch { expected, actual } => {
                write!(
                    f,
                    "tree mismatch: expected {expected} children, found {actual}"
                )
            }
        }
    }
}

impl std::error::Error for LayoutError {}

/// Errors emitted by CPU or GPU rendering backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// Rendering surface has invalid zero dimensions.
    InvalidSurfaceSize,
    /// GPU backend or pipeline initialization failed.
    BackendUnavailable(String),
    /// Rendering operation failed.
    Failed(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSurfaceSize => write!(f, "invalid zero surface size"),
            Self::BackendUnavailable(msg) => write!(f, "backend unavailable: {msg}"),
            Self::Failed(msg) => write!(f, "render failed: {msg}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Errors emitted by clipboard backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    /// Clipboard backend is unavailable on this platform.
    Unavailable(String),
    /// Clipboard operation failed.
    Failed(String),
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(msg) => write!(f, "clipboard unavailable: {msg}"),
            Self::Failed(msg) => write!(f, "clipboard failed: {msg}"),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// Errors emitted by native window hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowError {
    /// Target OS has no interactive window backend implemented.
    UnsupportedPlatform(String),
    /// Native window creation or event loop failure.
    CreationFailed(String),
    /// Referenced window ID does not exist.
    UnknownWindow(u64),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform(msg) => write!(f, "unsupported platform: {msg}"),
            Self::CreationFailed(msg) => write!(f, "window creation failed: {msg}"),
            Self::UnknownWindow(id) => write!(f, "unknown window id: {id}"),
        }
    }
}

impl std::error::Error for WindowError {}

/// Errors from parsing key contexts, context predicates, and keystroke strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyBindingError {
    /// A key context string such as `"Editor mode=full"` was malformed.
    InvalidContext {
        /// Offending input.
        input: String,
        /// Human-readable reason.
        reason: String,
    },
    /// A context predicate such as `"Workspace > Editor && !readonly"` was malformed.
    InvalidPredicate {
        /// Offending input.
        input: String,
        /// Human-readable reason.
        reason: String,
    },
    /// A keystroke sequence such as `"cmd-k cmd-s"` was malformed.
    InvalidKeystroke {
        /// Offending input.
        input: String,
        /// Human-readable reason.
        reason: String,
    },
}

impl fmt::Display for KeyBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidContext { input, reason } => {
                write!(f, "invalid key context {input:?}: {reason}")
            }
            Self::InvalidPredicate { input, reason } => {
                write!(f, "invalid context predicate {input:?}: {reason}")
            }
            Self::InvalidKeystroke { input, reason } => {
                write!(f, "invalid keystroke {input:?}: {reason}")
            }
        }
    }
}

impl std::error::Error for KeyBindingError {}
