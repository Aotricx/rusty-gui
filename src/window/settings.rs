//! Initial native window configuration.
use crate::{Point, Size, Theme, WindowConfig, WindowId};

/// What kind of native window to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WindowKind {
    /// An ordinary titled window that appears in the window list.
    #[default]
    Normal,
    /// A borderless, transparent, always-on-top panel for desktop overlays such as the
    /// desktop symbiote's shelf and the idle screen. It never shows chrome and stays out of
    /// the window list.
    Panel(PanelStyle),
}

/// How a [`WindowKind::Panel`] behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelStyle {
    /// Pointer events pass through the panel to the windows below (change at runtime with
    /// [`WindowAction::SetClickThrough`](super::WindowAction::SetClickThrough)).
    pub click_through: bool,
    /// The panel can become the key window and take the keyboard. Non-focusable panels
    /// never activate the application when clicked.
    pub focusable: bool,
    /// Show on every Space and over full-screen apps. Windows has no public API to pin a
    /// window to every virtual desktop, so there the panel stays on the desktop it opened on.
    pub all_spaces: bool,
    /// Draw the system window shadow around the opaque shape.
    pub shadow: bool,
}

impl PanelStyle {
    /// A passive overlay: click-through, never focused, on every Space, no shadow.
    #[must_use]
    pub const fn overlay() -> Self {
        Self {
            click_through: true,
            focusable: false,
            all_spaces: true,
            shadow: false,
        }
    }
}

/// Requested content dimensions and appearance, in logical pixels.
#[derive(Clone, Debug)]
pub struct WindowSettings {
    /// Native title bar text.
    pub title: String,
    /// Initial content width.
    pub width: u32,
    /// Initial content height.
    pub height: u32,
    /// Optional minimum content dimensions.
    pub min_size: Option<Size>,
    /// Allow user resizing.
    pub resizable: bool,
    /// Window-local appearance.
    pub theme: Theme,
    /// Use touch-sized controls.
    pub compact: bool,
    /// Optional cross-thread wake handle bound when the window opens.
    pub handle: Option<crate::platform::WindowHandle>,
    /// Title bar, window controls and title visibility.
    pub chrome: crate::platform::WindowChrome,
    /// Normal window or overlay panel.
    pub kind: WindowKind,
    /// Screen position of the content's top-left corner in logical points, with the origin
    /// at the top-left of the primary display. `None` centers the window.
    pub position: Option<Point>,
    /// Identity to use, reserved earlier with [`WindowId::next`] so an
    /// [`ApplicationHost`](crate::ApplicationHost) can be built before its window opens.
    /// `None` allocates one.
    pub id: Option<WindowId>,
}

impl Default for WindowSettings {
    fn default() -> Self {
        WindowConfig::desktop("rusty-gui", 800, 600, Theme::default_dark()).into()
    }
}

impl From<WindowConfig> for WindowSettings {
    fn from(config: WindowConfig) -> Self {
        Self {
            title: config.title,
            width: config.width,
            height: config.height,
            theme: config.theme,
            compact: config.compact,
            handle: config.handle,
            chrome: config.chrome,
            min_size: None,
            resizable: true,
            kind: WindowKind::Normal,
            position: None,
            id: None,
        }
    }
}
