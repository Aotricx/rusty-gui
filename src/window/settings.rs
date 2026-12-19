//! Initial native window configuration.
use crate::{Size, Theme, WindowConfig};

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
        }
    }
}
