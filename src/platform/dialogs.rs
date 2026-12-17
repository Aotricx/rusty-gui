//! File panels and native desktop menus. AppKit operations require the main thread.
//! On unsupported platforms a panel behaves like cancellation and menu installation fails.
use std::path::PathBuf;

/// Named set of accepted filename extensions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    /// Human-readable group name.
    pub name: String,
    /// Extensions without leading dots.
    pub extensions: Vec<String>,
}
impl FileFilter {
    /// Groups the given extensions.
    pub fn new(
        name: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
        }
    }
}

/// Reusable native file panel settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[must_use]
pub struct FileDialog {
    /// Optional window title.
    pub title: Option<String>,
    /// Initial directory.
    pub directory: Option<PathBuf>,
    /// Allowed file groups. AppKit accepts their union.
    pub filters: Vec<FileFilter>,
    /// Suggested filename for saving.
    pub default_name: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    File,
    Files,
    Folder,
    Save,
}
impl FileDialog {
    /// Creates an unrestricted panel.
    pub fn new() -> Self {
        Self::default()
    }
    /// Sets the panel title.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    /// Sets the initial directory.
    pub fn with_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }
    /// Adds a group of allowed extensions.
    pub fn with_filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }
    /// Sets the proposed save name.
    pub fn with_default_name(mut self, name: impl Into<String>) -> Self {
        self.default_name = Some(name.into());
        self
    }

    fn paths(&self, kind: Panel) -> Result<Option<Vec<PathBuf>>, String> {
        #[cfg(target_os = "macos")]
        {
            super::macos_native::panel(self, kind)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = kind;
            Ok(None)
        }
    }
    fn single(&self, kind: Panel) -> Result<Option<PathBuf>, String> {
        Ok(self.paths(kind)?.and_then(|mut paths| paths.pop()))
    }
    /// Chooses one file, returning None for cancellation.
    pub fn pick_file(&self) -> Result<Option<PathBuf>, String> {
        self.single(Panel::File)
    }
    /// Chooses multiple files, returning None for cancellation.
    pub fn pick_files(&self) -> Result<Option<Vec<PathBuf>>, String> {
        self.paths(Panel::Files)
    }
    /// Chooses one directory, returning None for cancellation.
    pub fn pick_folder(&self) -> Result<Option<PathBuf>, String> {
        self.single(Panel::Folder)
    }
    /// Chooses a destination without writing to it.
    pub fn save_file(&self) -> Result<Option<PathBuf>, String> {
        self.single(Panel::Save)
    }
}

/// A command, separator, or nested native menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeMenuItem {
    /// An action delivered as [`crate::Event::MenuAction`].
    Action {
        /// Stable command identifier.
        id: String,
        /// Menu label.
        label: String,
        /// Key equivalent, for example `Cmd+Shift+S`.
        shortcut: Option<String>,
        /// Whether the action can be selected.
        enabled: bool,
        /// Whether AppKit displays a checkmark.
        checked: bool,
    },
    /// Visual divider.
    Separator,
    /// A cascading group of items.
    Submenu {
        /// Visible submenu title.
        label: String,
        /// Nested entries.
        items: Vec<NativeMenuItem>,
    },
}
impl NativeMenuItem {
    /// Creates an enabled command without a shortcut or checkmark.
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            enabled: true,
            checked: false,
        }
    }
}
/// A named native application, context, or tray menu.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NativeMenu {
    /// Top-level title.
    pub label: String,
    /// Commands in display order.
    pub items: Vec<NativeMenuItem>,
}
impl NativeMenu {
    /// Creates a named menu.
    pub fn new(label: impl Into<String>, items: impl IntoIterator<Item = NativeMenuItem>) -> Self {
        Self {
            label: label.into(),
            items: items.into_iter().collect(),
        }
    }
}
/// The application's top-level menus in display order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NativeMenuBar {
    /// Menus including the application menu.
    pub menus: Vec<NativeMenu>,
}
impl NativeMenuBar {
    /// Creates an application menu bar.
    pub fn new(menus: impl IntoIterator<Item = NativeMenu>) -> Self {
        Self {
            menus: menus.into_iter().collect(),
        }
    }
}
/// Status bar item and its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuConfig {
    /// Visible status item title or symbol.
    pub title: String,
    /// Commands shown on click.
    pub menu: NativeMenu,
}
impl TrayMenuConfig {
    /// Creates a labeled tray item.
    pub fn new(title: impl Into<String>, menu: NativeMenu) -> Self {
        Self {
            title: title.into(),
            menu,
        }
    }
}

#[cfg(target_os = "macos")]
pub use super::macos_native::{install_menu_bar, install_tray, remove_tray};
#[cfg(not(target_os = "macos"))]
/// Returns an unsupported-platform error.
pub fn install_menu_bar(_: &NativeMenuBar) -> Result<(), String> {
    Err("Native menu bars require macOS".into())
}
#[cfg(not(target_os = "macos"))]
/// Returns an unsupported-platform error.
pub fn install_tray(_: &TrayMenuConfig) -> Result<(), String> {
    Err("Native tray menus require macOS".into())
}
#[cfg(not(target_os = "macos"))]
/// Returns an unsupported-platform error.
pub fn remove_tray() -> Result<(), String> {
    Err("Native tray menus require macOS".into())
}

/// Opens a native context menu in a live window at a logical top-left position.
pub fn show_context_menu(
    window: crate::WindowId,
    pos: crate::Point,
    menu: &NativeMenu,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let view = super::macos::MacWindowExecutor::view(window).map_err(|e| e.to_string())?;
        // The thread-local registry only contains live AppKit views. Retain
        // through nested menu tracking, where the window can be closed.
        unsafe {
            use super::macos::{msg_id, msg_void, sel};
            msg_id(view, sel("retain"));
            let result = super::macos_native::show_context_menu(view, pos, menu);
            msg_void(view, sel("release"));
            result
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, pos, menu);
        Err("Native context menus require macOS".into())
    }
}
