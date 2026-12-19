//! Typed requests for the native window host.
use super::WindowSettings;
use crate::platform::WindowChrome;
use crate::{Pixmap, Size, WindowError, WindowId};

/// A window operation with an application-level completion message for opening.
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the public Open payload by value as specified by the window command API"
)]
pub enum WindowCommand<M> {
    /// Create a window and report success or failure once.
    Open {
        /// Initial geometry and appearance.
        settings: WindowSettings,
        /// Message constructor invoked by the host.
        complete: Box<dyn FnOnce(Result<WindowId, WindowError>) -> M + Send>,
    },
    /// Minimize the target to the dock.
    Minimize(WindowId),
    /// Zoom to the available display area.
    Maximize(WindowId),
    /// Move the content's top-left corner to a screen point.
    MoveTo(WindowId, crate::Point),
    /// Let pointer events pass through a panel, or take them again.
    SetClickThrough(WindowId, bool),
    /// Capture content pixels at backing scale and report success or failure once.
    Screenshot(
        WindowId,
        Box<dyn FnOnce(Result<Pixmap, WindowError>) -> M + Send>,
    ),
    /// Close the target.
    Close(WindowId),
    /// Set the logical content size.
    Resize(WindowId, Size),
    /// Change the title bar text.
    SetTitle(WindowId, String),
    /// Bring the window forward and focus it.
    Focus(WindowId),
    /// Schedule a frame.
    RequestRedraw(WindowId),
    /// Enter or leave fullscreen.
    SetFullscreen(WindowId, bool),
    /// Replace the title bar, window controls and title visibility.
    SetChrome(WindowId, WindowChrome),
}

impl<M: 'static> WindowCommand<M> {
    /// Lift the completion into a parent message without executing the operation.
    pub fn map<N>(self, f: impl FnOnce(M) -> N + Send + 'static) -> WindowCommand<N> {
        match self {
            Self::Open { settings, complete } => WindowCommand::Open {
                settings,
                complete: Box::new(move |result| f(complete(result))),
            },
            Self::Screenshot(id, complete) => {
                WindowCommand::Screenshot(id, Box::new(move |result| f(complete(result))))
            }
            Self::Minimize(id) => WindowCommand::Minimize(id),
            Self::Maximize(id) => WindowCommand::Maximize(id),
            Self::MoveTo(id, point) => WindowCommand::MoveTo(id, point),
            Self::SetClickThrough(id, value) => WindowCommand::SetClickThrough(id, value),
            Self::Close(id) => WindowCommand::Close(id),
            Self::Resize(id, size) => WindowCommand::Resize(id, size),
            Self::SetTitle(id, title) => WindowCommand::SetTitle(id, title),
            Self::Focus(id) => WindowCommand::Focus(id),
            Self::RequestRedraw(id) => WindowCommand::RequestRedraw(id),
            Self::SetFullscreen(id, value) => WindowCommand::SetFullscreen(id, value),
            Self::SetChrome(id, chrome) => WindowCommand::SetChrome(id, chrome),
        }
    }
}

/// A validated operation on an existing window, without a completion payload.
pub enum WindowAction {
    /// Close this window.
    Close,
    /// Set logical content dimensions.
    Resize(Size),
    /// Update the title.
    SetTitle(String),
    /// Make the window key.
    Focus,
    /// Schedule a new frame.
    RequestRedraw,
    /// Change fullscreen state.
    SetFullscreen(bool),
    /// Replace the window chrome.
    SetChrome(WindowChrome),
    /// Minimize this window.
    Minimize,
    /// Zoom this window.
    Maximize,
    /// Move the content's top-left corner to a screen point (origin at the primary
    /// display's top-left).
    MoveTo(crate::Point),
    /// Let pointer events pass through a panel (or take them again). Fails on a normal window.
    SetClickThrough(bool),
}

/// Synchronous host interface. Completion-bearing commands return their message even on failure.
pub trait WindowCommandExecutor {
    /// Allocate a new target.
    fn create(&mut self, settings: WindowSettings) -> Result<WindowId, WindowError>;
    /// Read a backing-scale image of the content area.
    fn screenshot(&mut self, id: WindowId) -> Result<Pixmap, WindowError>;
    /// Apply one operation to an existing target.
    fn apply(&mut self, id: WindowId, action: WindowAction) -> Result<(), WindowError>;
    /// Execute the command once, returning the optional completion message to the caller.
    fn execute<M>(&mut self, command: WindowCommand<M>) -> Result<Option<M>, WindowError> {
        use WindowAction as A;
        use WindowCommand as C;
        let (id, action) = match command {
            C::Open { settings, complete } => return Ok(Some(complete(self.create(settings)))),
            C::Screenshot(id, complete) => return Ok(Some(complete(self.screenshot(id)))),
            C::Close(id) => (id, A::Close),
            C::Resize(id, size)
                if size.width.is_finite()
                    && size.height.is_finite()
                    && size.width > 0.
                    && size.height > 0. =>
            {
                (id, A::Resize(size))
            }
            C::Resize(..) => {
                return Err(WindowError::CreationFailed("Invalid content size".into()));
            }
            C::SetTitle(id, title) => (id, A::SetTitle(title.replace('\0', ""))),
            C::Focus(id) => (id, A::Focus),
            C::RequestRedraw(id) => (id, A::RequestRedraw),
            C::SetFullscreen(id, value) => (id, A::SetFullscreen(value)),
            C::SetChrome(id, chrome) => (id, A::SetChrome(chrome)),
            C::Minimize(id) => (id, A::Minimize),
            C::Maximize(id) => (id, A::Maximize),
            C::MoveTo(id, point) => (id, A::MoveTo(point)),
            C::SetClickThrough(id, value) => (id, A::SetClickThrough(value)),
        };
        self.apply(id, action)?;
        Ok(None)
    }
}
