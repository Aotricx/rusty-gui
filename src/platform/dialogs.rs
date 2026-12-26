//! File panels and native desktop menus. AppKit operations require the main thread.
//! On unsupported platforms a panel behaves like cancellation and menu installation fails.
//!
//! Every panel has a blocking form (`pick_file`, `save_file`, ...) and a non-blocking form
//! (`pick_file_async`, `pick_file_channel`, ...). The non-blocking form returns a
//! [`DialogRequestId`] immediately and later delivers [`Event::FileDialog`] to a
//! [`WindowHandle`] (or a channel). macOS presents the panel on the main thread and completes
//! from AppKit's completion handler; Linux (the desktop portal, else `zenity` or `kdialog`) and Windows
//! (comdlg32/shell32) run the blocking panel on a worker thread.
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

#[cfg(target_os = "linux")]
mod portal;

use super::WindowHandle;
use crate::event::Event;
pub use crate::event::{DialogOutcome, DialogRequestId, FileDialogEvent};
use crate::untrusted::safe_file_name;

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
    /// Suggested filename for saving. It is reduced to a plain file name before use, see
    /// [`safe_file_name`].
    pub default_name: Option<String>,
}
/// Which native file panel to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// Choose one existing file.
    OpenFile,
    /// Choose several existing files.
    OpenFiles,
    /// Choose one directory.
    OpenFolder,
    /// Choose a destination path without writing to it.
    SaveFile,
}

/// Result type produced by a blocking panel run.
pub type DialogResult = Result<Option<Vec<PathBuf>>, String>;

type Runner = Arc<dyn Fn(DialogKind, &FileDialog) -> DialogResult + Send + Sync>;

thread_local! {
    static RUNNER: std::cell::RefCell<Option<Runner>> = const { std::cell::RefCell::new(None) };
}

/// Runs `body` with every asynchronous dialog started by the calling thread served by
/// `runner` on a worker thread instead of the native panel. Intended for headless tests.
pub fn with_dialog_runner<R>(
    runner: impl Fn(DialogKind, &FileDialog) -> DialogResult + Send + Sync + 'static,
    body: impl FnOnce() -> R,
) -> R {
    let previous = RUNNER.with_borrow_mut(|slot| slot.replace(Arc::new(runner)));
    let result = body();
    RUNNER.with_borrow_mut(|slot| *slot = previous);
    result
}

/// Builds the result event for `request` and hands it to `deliver` exactly once.
pub fn complete_dialog(
    request: DialogRequestId,
    outcome: DialogOutcome,
    deliver: impl FnOnce(FileDialogEvent),
) {
    deliver(FileDialogEvent { request, outcome });
}

fn outcome(result: DialogResult) -> DialogOutcome {
    match result {
        Ok(Some(paths)) if !paths.is_empty() => DialogOutcome::Picked(paths),
        Ok(_) => DialogOutcome::Cancelled,
        Err(error) => DialogOutcome::Failed(error),
    }
}

/// Command-line arguments for the `zenity` or `kdialog` helper (Linux file dialogs).
#[must_use]
pub fn helper_args(program: &str, kind: DialogKind, dialog: &FileDialog) -> Vec<String> {
    let exts = |f: &FileFilter| {
        f.extensions
            .iter()
            .map(|e| e.trim_start_matches('.'))
            .filter(|e| !e.is_empty())
            .map(|e| format!("*.{e}"))
            .collect::<Vec<_>>()
    };
    let default_name = dialog
        .safe_default_name()
        .filter(|_| kind == DialogKind::SaveFile);
    let start = dialog.directory.as_ref().map(|d| {
        let mut path = d.to_string_lossy().into_owned();
        if !path.ends_with('/') {
            path.push('/');
        }
        if let Some(name) = &default_name {
            path.push_str(name);
        }
        path
    });
    let start = start.or_else(|| default_name.clone());
    let mut args = Vec::new();
    if program == "kdialog" {
        args.push(
            match kind {
                DialogKind::OpenFile | DialogKind::OpenFiles => "--getopenfilename",
                DialogKind::OpenFolder => "--getexistingdirectory",
                DialogKind::SaveFile => "--getsavefilename",
            }
            .to_string(),
        );
        // A leading dash would read as an option.
        let start = start.map(|s| {
            if s.starts_with('-') {
                format!("./{s}")
            } else {
                s
            }
        });
        args.push(start.unwrap_or_else(|| ".".into()));
        if kind != DialogKind::OpenFolder {
            let filter = dialog
                .filters
                .iter()
                .flat_map(&exts)
                .collect::<Vec<_>>()
                .join(" ");
            if !filter.is_empty() {
                args.push(filter);
            }
        }
        if kind == DialogKind::OpenFiles {
            args.extend(["--multiple".into(), "--separate-output".into()]);
        }
        if let Some(title) = &dialog.title {
            args.extend(["--title".into(), title.clone()]);
        }
        return args;
    }
    args.push("--file-selection".into());
    match kind {
        DialogKind::OpenFiles => args.push("--multiple".into()),
        DialogKind::OpenFolder => args.push("--directory".into()),
        DialogKind::SaveFile => args.extend(["--save".into(), "--confirm-overwrite".into()]),
        DialogKind::OpenFile => {}
    }
    args.push(
        "--separator=
"
        .to_string(),
    );
    if let Some(title) = &dialog.title {
        args.push(format!("--title={title}"));
    }
    if let Some(start) = start {
        args.push(format!("--filename={start}"));
    }
    if kind != DialogKind::OpenFolder {
        for filter in &dialog.filters {
            let patterns = exts(filter);
            if !patterns.is_empty() {
                args.push(format!(
                    "--file-filter={} | {}",
                    filter.name,
                    patterns.join(" ")
                ));
            }
        }
    }
    args
}

#[cfg(target_os = "linux")]
fn run_helper(kind: DialogKind, dialog: &FileDialog) -> DialogResult {
    use std::process::Command;
    // Without a display server there is nothing to show: behave like cancellation.
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Ok(None);
    }
    if let Some(result) = super::dbus::Connection::session()
        .ok()
        .and_then(|bus| portal::run(&bus, kind, dialog))
    {
        return result;
    }
    for program in ["zenity", "kdialog"] {
        let output = match Command::new(program)
            .args(helper_args(program, kind, dialog))
            .output()
        {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{program}: {e}")),
        };
        return match output.status.code() {
            Some(0) => {
                let text = String::from_utf8_lossy(&output.stdout);
                let paths: Vec<PathBuf> = text
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .collect();
                Ok((!paths.is_empty()).then_some(paths))
            }
            Some(1) => Ok(None),
            code => Err(format!("{program} exited with {code:?}")),
        };
    }
    Err("This desktop has no file dialog. Install xdg-desktop-portal, zenity or kdialog".into())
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
    /// Sets the proposed save name, reduced to a plain file name: a remote download name
    /// cannot choose the folder the panel opens in.
    pub fn with_default_name(mut self, name: impl Into<String>) -> Self {
        self.default_name = Some(safe_file_name(&name.into()));
        self
    }

    /// The name to hand to a native panel. Checked again here because the field is public.
    pub(crate) fn safe_default_name(&self) -> Option<String> {
        self.default_name.as_deref().map(safe_file_name)
    }

    /// Runs the blocking native panel for `kind` on the calling thread.
    fn run(&self, kind: DialogKind) -> DialogResult {
        #[cfg(target_os = "macos")]
        {
            super::macos_native::panel(self, kind)
        }
        #[cfg(target_os = "linux")]
        {
            run_helper(kind, self)
        }
        #[cfg(target_os = "windows")]
        {
            super::windows::blocking_dialog(self, kind)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = kind;
            Ok(None)
        }
    }
    fn single(&self, kind: DialogKind) -> Result<Option<PathBuf>, String> {
        Ok(self.run(kind)?.and_then(|mut paths| paths.pop()))
    }
    /// Chooses one file, returning None for cancellation.
    pub fn pick_file(&self) -> Result<Option<PathBuf>, String> {
        self.single(DialogKind::OpenFile)
    }
    /// Chooses multiple files, returning None for cancellation.
    pub fn pick_files(&self) -> Result<Option<Vec<PathBuf>>, String> {
        self.run(DialogKind::OpenFiles)
    }
    /// Chooses one directory, returning None for cancellation.
    pub fn pick_folder(&self) -> Result<Option<PathBuf>, String> {
        self.single(DialogKind::OpenFolder)
    }
    /// Chooses a destination without writing to it.
    pub fn save_file(&self) -> Result<Option<PathBuf>, String> {
        self.single(DialogKind::SaveFile)
    }

    /// Starts `kind` without blocking the caller and passes the finished event to `deliver`
    /// (on the AppKit main thread on macOS, on a worker thread elsewhere).
    fn start(
        &self,
        kind: DialogKind,
        deliver: impl FnOnce(FileDialogEvent) + Send + 'static,
    ) -> DialogRequestId {
        let request = DialogRequestId::next();
        let done = move |result: DialogResult| complete_dialog(request, outcome(result), deliver);
        let dialog = self.clone();
        if let Some(runner) = RUNNER.with_borrow(Clone::clone) {
            spawn_worker(move || done(runner(kind, &dialog)));
            return request;
        }
        #[cfg(target_os = "macos")]
        super::macos_native::begin(dialog, kind, Box::new(done));
        #[cfg(not(target_os = "macos"))]
        spawn_worker(move || done(dialog.run(kind)));
        request
    }

    /// [`Self::start`] for the plain result.
    pub(crate) fn start_with(
        &self,
        kind: DialogKind,
        deliver: impl FnOnce(DialogResult) + Send + 'static,
    ) {
        self.start(kind, |event| {
            deliver(match event.outcome {
                DialogOutcome::Picked(paths) => Ok(Some(paths)),
                DialogOutcome::Cancelled => Ok(None),
                DialogOutcome::Failed(error) => Err(error),
            });
        });
    }

    fn start_for(&self, kind: DialogKind, target: &WindowHandle) -> DialogRequestId {
        let target = target.clone();
        self.start(kind, move |event| {
            target.post_event(Event::FileDialog(event));
        })
    }

    /// Chooses one file without blocking; the result arrives as [`Event::FileDialog`].
    pub fn pick_file_async(&self, target: &WindowHandle) -> DialogRequestId {
        self.start_for(DialogKind::OpenFile, target)
    }
    /// Chooses several files without blocking; the result arrives as [`Event::FileDialog`].
    pub fn pick_files_async(&self, target: &WindowHandle) -> DialogRequestId {
        self.start_for(DialogKind::OpenFiles, target)
    }
    /// Chooses a directory without blocking; the result arrives as [`Event::FileDialog`].
    pub fn pick_folder_async(&self, target: &WindowHandle) -> DialogRequestId {
        self.start_for(DialogKind::OpenFolder, target)
    }
    /// Chooses a save destination without blocking; the result arrives as [`Event::FileDialog`].
    pub fn save_file_async(&self, target: &WindowHandle) -> DialogRequestId {
        self.start_for(DialogKind::SaveFile, target)
    }

    /// Starts `kind` and returns the result through a channel. When `wake` is given the
    /// window is woken after the result is queued so an event loop can poll the receiver.
    pub fn open_channel(
        &self,
        kind: DialogKind,
        wake: Option<&WindowHandle>,
    ) -> (DialogRequestId, Receiver<FileDialogEvent>) {
        let (tx, rx) = channel();
        let wake = wake.cloned();
        let id = self.start(kind, move |event| {
            let _ = tx.send(event);
            if let Some(wake) = wake {
                wake.wake();
            }
        });
        (id, rx)
    }
    /// Channel variant of [`Self::pick_file_async`].
    pub fn pick_file_channel(
        &self,
        wake: Option<&WindowHandle>,
    ) -> (DialogRequestId, Receiver<FileDialogEvent>) {
        self.open_channel(DialogKind::OpenFile, wake)
    }
    /// Channel variant of [`Self::pick_files_async`].
    pub fn pick_files_channel(
        &self,
        wake: Option<&WindowHandle>,
    ) -> (DialogRequestId, Receiver<FileDialogEvent>) {
        self.open_channel(DialogKind::OpenFiles, wake)
    }
    /// Channel variant of [`Self::pick_folder_async`].
    pub fn pick_folder_channel(
        &self,
        wake: Option<&WindowHandle>,
    ) -> (DialogRequestId, Receiver<FileDialogEvent>) {
        self.open_channel(DialogKind::OpenFolder, wake)
    }
    /// Channel variant of [`Self::save_file_async`].
    pub fn save_file_channel(
        &self,
        wake: Option<&WindowHandle>,
    ) -> (DialogRequestId, Receiver<FileDialogEvent>) {
        self.open_channel(DialogKind::SaveFile, wake)
    }
}

fn spawn_worker(work: impl FnOnce() + Send + 'static) {
    let slot = Arc::new(Mutex::new(Some(work)));
    let retry = Arc::clone(&slot);
    let spawned = std::thread::Builder::new()
        .name("rusty-gui-dialog".into())
        .spawn(move || {
            if let Some(work) = slot.lock().ok().and_then(|mut w| w.take()) {
                work();
            }
        });
    if spawned.is_err() {
        // Could not start a thread: run inline rather than losing the completion.
        if let Some(work) = retry.lock().ok().and_then(|mut w| w.take()) {
            work();
        }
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

/// [`crate::Event::MenuAction`] id delivered instead of closing a window whose close is guarded
/// (`MacWindowExecutor::set_close_guard`). The application decides whether to close or quit.
pub const CLOSE_REQUESTED: &str = "rusty.window.close-requested";
/// [`crate::Event::MenuAction`] id delivered instead of terminating while a close guard is set:
/// the Dock's Quit, a logout or `terminate:` from elsewhere. The application decides whether to quit.
pub const QUIT_REQUESTED: &str = "rusty.app.quit-requested";

/// Standard application, editing and window commands. macOS sends them to AppKit (the
/// application, the key window or the focused editor) instead of [`crate::Event::MenuAction`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuRole {
    /// The standard About panel.
    About,
    /// Hide this application.
    Hide,
    /// Hide every other application.
    HideOthers,
    /// Show every hidden application.
    ShowAll,
    /// Undo in the focused editor.
    Undo,
    /// Redo in the focused editor.
    Redo,
    /// Cut the selection.
    Cut,
    /// Copy the selection.
    Copy,
    /// Paste the clipboard.
    Paste,
    /// Paste the clipboard as plain text.
    PasteAndMatchStyle,
    /// Delete the selection.
    Delete,
    /// Select everything in the focused editor.
    SelectAll,
    /// Minimize the key window.
    Minimize,
    /// Zoom the key window.
    Zoom,
    /// Bring every window of the application to the front.
    BringAllToFront,
}

impl MenuRole {
    /// Every role, in menu order.
    pub const ALL: [MenuRole; 15] = [
        Self::About,
        Self::Hide,
        Self::HideOthers,
        Self::ShowAll,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::PasteAndMatchStyle,
        Self::Delete,
        Self::SelectAll,
        Self::Minimize,
        Self::Zoom,
        Self::BringAllToFront,
    ];

    /// The reserved action id of this role.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::About => "rusty.role.about",
            Self::Hide => "rusty.role.hide",
            Self::HideOthers => "rusty.role.hide-others",
            Self::ShowAll => "rusty.role.show-all",
            Self::Undo => "rusty.role.undo",
            Self::Redo => "rusty.role.redo",
            Self::Cut => "rusty.role.cut",
            Self::Copy => "rusty.role.copy",
            Self::Paste => "rusty.role.paste",
            Self::PasteAndMatchStyle => "rusty.role.paste-and-match-style",
            Self::Delete => "rusty.role.delete",
            Self::SelectAll => "rusty.role.select-all",
            Self::Minimize => "rusty.role.minimize",
            Self::Zoom => "rusty.role.zoom",
            Self::BringAllToFront => "rusty.role.front",
        }
    }

    /// The role whose reserved id is `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.id() == id)
    }

    /// The macOS label, naming `app` where AppKit does.
    #[must_use]
    pub fn label(self, app: &str) -> String {
        match self {
            Self::About => format!("About {app}"),
            Self::Hide => format!("Hide {app}"),
            Self::HideOthers => "Hide Others".into(),
            Self::ShowAll => "Show All".into(),
            Self::Undo => "Undo".into(),
            Self::Redo => "Redo".into(),
            Self::Cut => "Cut".into(),
            Self::Copy => "Copy".into(),
            Self::Paste => "Paste".into(),
            Self::PasteAndMatchStyle => "Paste and Match Style".into(),
            Self::Delete => "Delete".into(),
            Self::SelectAll => "Select All".into(),
            Self::Minimize => "Minimize".into(),
            Self::Zoom => "Zoom".into(),
            Self::BringAllToFront => "Bring All to Front".into(),
        }
    }

    /// The standard key equivalent, if any.
    #[must_use]
    pub const fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::Hide => Some("Cmd+H"),
            Self::HideOthers => Some("Alt+Cmd+H"),
            Self::Undo => Some("Cmd+Z"),
            Self::Redo => Some("Shift+Cmd+Z"),
            Self::Cut => Some("Cmd+X"),
            Self::Copy => Some("Cmd+C"),
            Self::Paste => Some("Cmd+V"),
            Self::PasteAndMatchStyle => Some("Alt+Shift+Cmd+V"),
            Self::SelectAll => Some("Cmd+A"),
            Self::Minimize => Some("Cmd+M"),
            Self::About | Self::ShowAll | Self::Delete | Self::Zoom | Self::BringAllToFront => None,
        }
    }

    /// The key event an editing role delivers to the focused widget, so a menu click edits
    /// exactly like its shortcut. Other roles act on the application or window.
    #[must_use]
    pub fn key_event(self) -> Option<Event> {
        use crate::event::{Key, Modifiers};
        let (key, shift) = match self {
            Self::Undo => (Key::Character('z'), false),
            Self::Redo => (Key::Character('z'), true),
            Self::Cut => (Key::Character('x'), false),
            Self::Copy => (Key::Character('c'), false),
            Self::Paste => (Key::Character('v'), false),
            // Shift asks rich editors for plain text; Alt matches the advertised shortcut.
            Self::PasteAndMatchStyle => (Key::Character('v'), true),
            Self::SelectAll => (Key::Character('a'), false),
            Self::Delete => {
                return Some(Event::KeyDown {
                    key: Key::Delete,
                    modifiers: Modifiers::default(),
                    keypad: false,
                });
            }
            _ => return None,
        };
        Some(Event::KeyDown {
            key,
            modifiers: Modifiers {
                shift,
                alt: self == Self::PasteAndMatchStyle,
                meta: true,
                ..Modifiers::default()
            },
            keypad: false,
        })
    }
}

impl NativeMenuItem {
    /// The standard command `role`, labelled for `app`.
    #[must_use]
    pub fn role(role: MenuRole, app: &str) -> Self {
        Self::Action {
            id: role.id().into(),
            label: role.label(app),
            shortcut: role.shortcut().map(Into::into),
            enabled: true,
            checked: false,
        }
    }
}

#[cfg(target_os = "macos")]
pub use super::macos_native::install_dock_menu;
#[cfg(not(target_os = "macos"))]
/// Returns an unsupported-platform error.
pub fn install_dock_menu(_: &NativeMenu) -> Result<(), String> {
    Err("Dock menus require macOS".into())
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
        // SAFETY: the thread-local registry only contains live AppKit views. Retain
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
