//! Which program the windows belong to.

use crate::Pixmap;
use std::sync::OnceLock;

/// The name and pictures of the program, as desktops look for them.
#[derive(Debug, Clone, Default)]
pub struct AppIdentity {
    /// The name of the program's `.desktop` file without its ending, such as `example`. X11
    /// windows carry it as `WM_CLASS`, so the desktop shows the right icon and name and groups the
    /// windows.
    pub id: String,
    /// The icon in one or more sizes, for desktops that have no `.desktop` file to take it from.
    pub icons: Vec<Pixmap>,
}

static IDENTITY: OnceLock<AppIdentity> = OnceLock::new();

/// Names the program. Call it once before the first window. Without it Linux windows carry the
/// file name of the program and no icon. macOS and Windows take both from the program itself, but
/// the notifications of Windows show the largest icon given here.
pub fn set_app_identity(identity: AppIdentity) {
    let _ = IDENTITY.set(identity);
}

/// The identity set, or the file name of the program.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
pub(crate) fn app_identity() -> &'static AppIdentity {
    IDENTITY.get_or_init(|| AppIdentity {
        id: std::env::current_exe()
            .ok()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "rusty-gui".into()),
        icons: Vec::new(),
    })
}
