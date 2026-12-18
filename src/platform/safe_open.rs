//! Open a file with the system's default app only when it cannot run code.
//!
//! A file someone sent, or one pulled from a vault, goes to the operating system to open
//! only when its extension (and, on Unix, its permission bits) cannot make the OS run it.
//! Programs, scripts, shortcuts, installers and anything executable are *revealed* in
//! their folder instead, so the person opens them on purpose. On Windows,
//! [`mark_downloaded`] writes the Mark-of-the-Web so SmartScreen and Office Protected View
//! still ask before trusting a download.
//!
//! [`open_or_reveal`] blocks while it spawns the OS helper; call it off the UI thread.
//! Tests use [`RecordingLauncher`] so nothing real is ever opened.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Extensions that run code when opened (Windows, macOS, Linux), lowercase.
const RUNS_CODE: &[&str] = &[
    // Windows programs, scripts, shortcuts and installers.
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "dll",
    "sys",
    "drv",
    "ocx",
    "msi",
    "msp",
    "mst",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "bat",
    "cmd",
    "ps1",
    "ps2",
    "psm1",
    "psd1",
    "ps1xml",
    "psc1",
    "vb",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "ws",
    "wsc",
    "hta",
    "lnk",
    "url",
    "scf",
    "inf",
    "reg",
    "msc",
    "gadget",
    "jar",
    "jnlp",
    "chm",
    "hlp",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "xll",
    "xlam",
    "ppam",
    "iqy",
    "slk",
    "cab",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "website",
    "diagcab",
    "mof",
    "rdp",
    // macOS.
    "app",
    "command",
    "tool",
    "pkg",
    "mpkg",
    "dmg",
    "workflow",
    "terminal",
    "scpt",
    "applescript",
    "action",
    "osax",
    "webloc",
    "inetloc",
    "fileloc",
    // Linux and anything with a shebang.
    "sh",
    "bash",
    "zsh",
    "csh",
    "ksh",
    "fish",
    "run",
    "bin",
    "appimage",
    "desktop",
    "deb",
    "rpm",
    "py",
    "pyw",
    "pl",
    "rb",
    "php",
];

/// Whether opening `name` could run code: its extension (case aside, and with the trailing
/// dots and spaces Windows ignores) is one that does.
#[must_use]
pub fn runs_code(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']).to_lowercase();
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && RUNS_CODE.contains(&ext))
}

/// Characters that reorder how a name reads (`invoice\u{202E}fdp.exe` shows as
/// "invoiceexe.pdf"): never part of a real file name.
#[must_use]
pub fn name_reorders_text(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// Why a file is revealed instead of opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevealReason {
    /// Its extension (or its symlink target's) is one that runs code.
    RunsCode,
    /// Its name contains bidirectional controls that disguise the real extension.
    ReorderedName,
    /// It has an execute permission bit (Unix).
    Executable,
}

/// What [`decide`] chose for a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenDecision {
    /// Safe to hand to the system's default app.
    Open,
    /// Show it in its folder; do not run it.
    Reveal(RevealReason),
}

/// What [`open_or_reveal`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    /// The system's default app was asked to open the file.
    Opened,
    /// The file was shown in its folder for the stated reason.
    Revealed(RevealReason),
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Judges `path` without launching anything. Symlinks are judged by both their own name
/// and their final target; the path must exist.
#[must_use]
pub fn decide(path: &Path) -> OpenDecision {
    let own = file_name(path);
    if own.chars().any(name_reorders_text) {
        return OpenDecision::Reveal(RevealReason::ReorderedName);
    }
    if runs_code(&own) {
        return OpenDecision::Reveal(RevealReason::RunsCode);
    }
    let Ok(real) = path.canonicalize() else {
        return OpenDecision::Open;
    };
    let target = file_name(&real);
    if target.chars().any(name_reorders_text) {
        return OpenDecision::Reveal(RevealReason::ReorderedName);
    }
    if runs_code(&target) {
        return OpenDecision::Reveal(RevealReason::RunsCode);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let executable = std::fs::metadata(&real)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false);
        if executable {
            return OpenDecision::Reveal(RevealReason::Executable);
        }
    }
    OpenDecision::Open
}

/// Hands paths to the operating system. Implement it to fake the desktop in tests.
pub trait Launcher: Send + Sync {
    /// Opens `path` (absolute, canonical) with the system's default app.
    ///
    /// # Errors
    /// Fails when the OS helper cannot be started.
    fn open(&self, path: &Path) -> io::Result<()>;
    /// Shows `path` (absolute, canonical) selected in the system file manager.
    ///
    /// # Errors
    /// Fails when the OS helper cannot be started.
    fn reveal(&self, path: &Path) -> io::Result<()>;
}

/// A call a [`RecordingLauncher`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRecord {
    /// `open` was called with this path.
    Open(PathBuf),
    /// `reveal` was called with this path.
    Reveal(PathBuf),
}

/// A fake [`Launcher`] that only records what it was asked to do.
#[derive(Default)]
pub struct RecordingLauncher {
    records: Mutex<Vec<LaunchRecord>>,
}

impl RecordingLauncher {
    /// Calls received so far, oldest first.
    #[must_use]
    pub fn records(&self) -> Vec<LaunchRecord> {
        self.records
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn push(&self, record: LaunchRecord) {
        self.records
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(record);
    }
}

impl Launcher for RecordingLauncher {
    fn open(&self, path: &Path) -> io::Result<()> {
        self.push(LaunchRecord::Open(path.to_path_buf()));
        Ok(())
    }
    fn reveal(&self, path: &Path) -> io::Result<()> {
        self.push(LaunchRecord::Reveal(path.to_path_buf()));
        Ok(())
    }
}

/// The real desktop: `open` / `xdg-open` / `ShellExecuteW`, and the file manager's
/// "show in folder".
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemLauncher;

impl Launcher for SystemLauncher {
    fn open(&self, path: &Path) -> io::Result<()> {
        system::open(path)
    }
    fn reveal(&self, path: &Path) -> io::Result<()> {
        system::reveal(path)
    }
}

/// Opens `path` with the system app if it cannot run code, otherwise reveals it.
///
/// # Errors
/// `NotFound` when the path does not exist; otherwise whatever the launcher reports.
pub fn open_or_reveal(path: &Path) -> io::Result<OpenOutcome> {
    open_or_reveal_with(&SystemLauncher, path)
}

/// [`open_or_reveal`] through an explicit [`Launcher`].
///
/// # Errors
/// `NotFound` when the path does not exist; otherwise whatever the launcher reports.
pub fn open_or_reveal_with(launcher: &dyn Launcher, path: &Path) -> io::Result<OpenOutcome> {
    // Hand the OS an absolute canonical path: it can never be read as an option.
    let canonical = path.canonicalize()?;
    match decide(path) {
        OpenDecision::Open => launcher.open(&canonical).map(|()| OpenOutcome::Opened),
        OpenDecision::Reveal(reason) => launcher
            .reveal(&canonical)
            .map(|()| OpenOutcome::Revealed(reason)),
    }
}

/// The `Zone.Identifier` stream contents for a file from the internet (zone 3). URLs are
/// stripped of line breaks so they cannot add keys or sections.
#[must_use]
pub fn zone_identifier(host_url: Option<&str>, referrer_url: Option<&str>) -> String {
    let clean = |s: &str| s.replace(['\r', '\n', '\0'], "");
    let mut out = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(r) = referrer_url {
        out.push_str(&format!("ReferrerUrl={}\r\n", clean(r)));
    }
    if let Some(h) = host_url {
        out.push_str(&format!("HostUrl={}\r\n", clean(h)));
    }
    out
}

/// Marks a file just written as downloaded from the internet (Mark-of-the-Web) so Windows
/// warns before running or trusting it. On other platforms there is nothing to do.
///
/// # Errors
/// On Windows, fails when the volume has no alternate data streams (FAT/exFAT).
pub fn mark_downloaded(path: &Path) -> io::Result<()> {
    mark_downloaded_from(path, None, None)
}

/// [`mark_downloaded`] recording where the file came from.
///
/// # Errors
/// See [`mark_downloaded`].
pub fn mark_downloaded_from(
    path: &Path,
    host_url: Option<&str>,
    referrer_url: Option<&str>,
) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(stream, zone_identifier(host_url, referrer_url))
    }
    #[cfg(not(windows))]
    {
        let _ = (path, host_url, referrer_url);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::{io, path::Path, process::Command};

    pub fn open(path: &Path) -> io::Result<()> {
        Command::new("open").arg(path).spawn().map(drop)
    }
    pub fn reveal(path: &Path) -> io::Result<()> {
        Command::new("open").arg("-R").arg(path).spawn().map(drop)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use std::{io, path::Path, process::Command};

    pub fn open(path: &Path) -> io::Result<()> {
        Command::new("xdg-open").arg(path).spawn().map(drop)
    }
    pub fn reveal(path: &Path) -> io::Result<()> {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        Command::new("xdg-open").arg(dir).spawn().map(drop)
    }
}

#[cfg(windows)]
mod system {
    use std::{io, os::windows::ffi::OsStrExt, os::windows::process::CommandExt, path::Path};

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn open(path: &Path) -> io::Result<()> {
        let verb = wide(std::ffi::OsStr::new("open"));
        let file = wide(path.as_os_str());
        // SAFETY: all pointers are NUL-terminated buffers alive for the call.
        let result = unsafe {
            ShellExecuteW(
                0,
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if result > 32 {
            Ok(())
        } else {
            Err(io::Error::other(format!("ShellExecuteW failed ({result})")))
        }
    }

    pub fn reveal(path: &Path) -> io::Result<()> {
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map(drop)
    }
}
