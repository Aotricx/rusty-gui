//! Reactive Elm-style application contract ([`ReactiveApp`]) and runtime configuration
//! ([`RuntimeConfig`]).

use std::time::Duration;

use crate::core::WindowId;
use crate::runtime::subscription::Subscription;
use crate::runtime::task::Task;
use crate::theme::Theme;

/// Elm-style reactive application contract executed on the UI thread by
/// [`crate::runtime::RuntimeDriver`].
///
/// Application state lives strictly on the UI thread and evolves solely through
/// [`ReactiveApp::update`], returning owned [`Task`] descriptions for side effects and declaring
/// ongoing external event sources via [`ReactiveApp::subscription`].
pub trait ReactiveApp: Sized + 'static {
    /// Application message type produced by user input, tasks, and subscriptions.
    type Message: Send + 'static;

    /// Constructs the initial application state alongside any startup [`Task`].
    fn new() -> (Self, Task<Self::Message>);

    /// Processes a single message on the UI thread and returns any follow-up work.
    fn update(&mut self, message: Self::Message) -> Task<Self::Message>;

    /// Declares the desired subscriptions for the current application state.
    ///
    /// Reconciled automatically by identity and configuration fingerprint after each update.
    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    /// Returns the active [`Theme`] for `window`.
    fn theme(&self, _window: WindowId) -> Theme {
        Theme::default_dark()
    }
}

/// Configuration knobs for [`crate::runtime::RuntimeDriver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Number of worker threads in the wake-driven async [`crate::runtime::Executor`].
    pub executor_workers: usize,
    /// Number of worker threads in the bounded [`crate::runtime::BlockingPool`].
    pub blocking_workers: usize,
    /// Maximum number of mailbox events drained per [`crate::runtime::RuntimeDriver::step`].
    pub drain_budget: usize,
    /// Soft turn budget checked between events, including updates and subscription work.
    /// Even a zero budget permits one event. Synchronous updates are never preempted.
    pub max_drain_duration: Duration,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            executor_workers: 2,
            blocking_workers: 2,
            drain_budget: 64,
            max_drain_duration: Duration::from_millis(8),
        }
    }
}

use crate::tree::Element;

/// A reactive application with a disposable view for each window. Implement
/// [`ReactiveApp`] for initialization, updates, subscriptions and theme.
pub trait Application: ReactiveApp {
    /// Describes the current window contents, optionally borrowing application data.
    fn view(&self, window: WindowId) -> Element<'_, Self::Message>;
    /// Current native window title.
    fn title(&self, _window: WindowId) -> String {
        String::new()
    }
}
pub use super::host::ApplicationHost;
