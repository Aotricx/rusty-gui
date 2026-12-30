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
    "wsb",
    "sct",
    "shb",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
    "msu",
    "pyz",
    "pyzw",
    "pyc",
    "docm",
    "dotm",
    "xlsm",
    "xlsb",
    "xltm",
    "xla",
    "pptm",
    "ppsm",
    "potm",
    "sldm",
    "mdb",
    "accdb",
    "accde",
    "ade",
    "adp",
    "mde",
    "theme",
    "themepack",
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
    "scptd",
    "prefpane",
    "saver",
    "qlgenerator",
    "mobileconfig",
    "shortcut",
    "bundle",
    "ftploc",
    "afploc",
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
    "flatpakref",
    "snap",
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
    // `.bat` has no stem, yet Windows still runs it.
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| RUNS_CODE.contains(&ext))
}

pub use crate::untrusted::reorders_text as name_reorders_text;

/// Why a file is revealed instead of opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevealReason {
    /// Its extension (or its symlink target's) is one that runs code, or the path could
    /// not be resolved, so what it leads to is unknown.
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
/// and their final target; a path that cannot be resolved is never opened.
#[must_use]
pub fn decide(path: &Path) -> OpenDecision {
    judge(path, path.canonicalize().ok().as_deref())
}

/// [`decide`] for a target already resolved, so the file judged is the file launched.
fn judge(path: &Path, real: Option<&Path>) -> OpenDecision {
    let own = file_name(path);
    if own.chars().any(name_reorders_text) {
        return OpenDecision::Reveal(RevealReason::ReorderedName);
    }
    if runs_code(&own) {
        return OpenDecision::Reveal(RevealReason::RunsCode);
    }
    let Some(real) = real else {
        return OpenDecision::Reveal(RevealReason::RunsCode);
    };
    let target = file_name(real);
    if target.chars().any(name_reorders_text) {
        return OpenDecision::Reveal(RevealReason::ReorderedName);
    }
    if runs_code(&target) {
        return OpenDecision::Reveal(RevealReason::RunsCode);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let executable = std::fs::metadata(real)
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
    match judge(path, Some(&canonical)) {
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

/// Gives an address that [`super::open_address`] approved to the system.
pub(super) fn open_checked(address: &str) -> io::Result<()> {
    system::open(Path::new(address))
}

/// Marks a file just written as downloaded from the internet, so the OS still asks before
/// trusting it: the Mark-of-the-Web on Windows, `com.apple.quarantine` (which Gatekeeper
/// checks) on macOS. Other platforms have nothing to set.
///
/// # Errors
/// Fails when the volume cannot store the mark (FAT/exFAT).
pub fn mark_downloaded(path: &Path) -> io::Result<()> {
    mark_downloaded_from(path, None, None)
}

/// [`mark_downloaded`] recording where the file came from (Windows only).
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
    #[cfg(target_os = "macos")]
    {
        let _ = (host_url, referrer_url);
        quarantine(path)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (path, host_url, referrer_url);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> io::Result<()> {
    use crate::crypto::{OsRandom, SecureRandom, hex_encode};
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;

    unsafe extern "C" {
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }

    let file = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let id = hex_encode(
        &OsRandom
            .bytes::<16>()
            .map_err(|e| io::Error::other(e.to_string()))?,
    );
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // The name shown in Gatekeeper's prompt; `;` separates the fields.
    let app: String = std::env::current_exe()
        .ok()
        .map(|exe| file_name(&exe))
        .unwrap_or_default()
        .chars()
        .filter(|c| *c != ';' && !c.is_control())
        .collect();
    let value = format!(
        "0081;{seconds:08x};{app};{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    );
    // SAFETY: both strings are NUL terminated and `value` is live for `value.len()` bytes.
    let status = unsafe {
        setxattr(
            file.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Starts a launcher helper and waits for it on a short-lived thread, so no zombie is left
/// and a failure is at least logged.
#[cfg(unix)]
fn launch(
    mut command: std::process::Command,
) -> io::Result<std::thread::JoinHandle<Option<std::process::ExitStatus>>> {
    let mut child = command.spawn()?;
    std::thread::Builder::new()
        .name("rusty-gui-launcher".into())
        .spawn(move || {
            let status = child.wait().ok();
            if let Some(status) = status.filter(|s| !s.success()) {
                eprintln!("safe_open: the launcher helper failed ({status})");
            }
            status
        })
}

/// `C:\...` for `\\?\C:\...` and `\\server\share` for `\\?\UNC\server\share`, which is what
/// Explorer understands. `None` keeps the path as it is: it is not of those forms, or
/// Windows would read the plain form as another file (trailing dots or spaces).
#[cfg(any(windows, test))]
fn plain_windows_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    if rest.split('\\').any(|part| part.ends_with(['.', ' '])) {
        return None;
    }
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{share}"));
    }
    let b = rest.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
        .then(|| rest.to_owned())
}

#[cfg(target_os = "macos")]
mod system {
    use super::launch;
    use std::{io, path::Path, process::Command};

    pub fn open(path: &Path) -> io::Result<()> {
        let mut command = Command::new("open");
        command.arg(path);
        launch(command).map(drop)
    }
    pub fn reveal(path: &Path) -> io::Result<()> {
        let mut command = Command::new("open");
        command.arg("-R").arg(path);
        launch(command).map(drop)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::launch;
    use crate::platform::dbus::{Connection, Message, Value};
    use std::{io, path::Path, process::Command, time::Duration};

    pub fn open(path: &Path) -> io::Result<()> {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        launch(command).map(drop)
    }
    pub fn reveal(path: &Path) -> io::Result<()> {
        // The file manager itself can show which file is meant. `xdg-open` only opens the folder.
        if Connection::session().is_ok_and(|bus| select(&bus, path)) {
            return Ok(());
        }
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let mut command = Command::new("xdg-open");
        command.arg(dir);
        launch(command).map(drop)
    }

    /// Asks the file manager to show `path` selected. `false` when there is none to ask.
    pub(super) fn select(bus: &Connection, path: &Path) -> bool {
        let Ok(list) = crate::platform::uri_list::write(&[path.to_path_buf()]) else {
            return false;
        };
        let Some(uri) = list.lines().next() else {
            return false;
        };
        let call = Message::method_call(
            "org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1",
            "ShowItems",
        )
        .with_body(vec![
            Value::array("s", vec![Value::str(uri)]),
            Value::str(""),
        ]);
        bus.call(call, Duration::from_secs(5)).is_ok()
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

    /// `path` without the `\\?\` prefix `canonicalize` adds, which the shell mishandles.
    fn shell_path(path: &Path) -> std::ffi::OsString {
        path.to_str()
            .and_then(super::plain_windows_path)
            .map_or_else(|| path.as_os_str().to_owned(), Into::into)
    }

    pub fn open(path: &Path) -> io::Result<()> {
        let verb = wide(std::ffi::OsStr::new("open"));
        let file = wide(&shell_path(path));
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
            .raw_arg(format!(
                "/select,\"{}\"",
                Path::new(&shell_path(path)).display()
            ))
            .spawn()
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_file_manager_shows_the_file_itself() {
        use crate::platform::dbus::{
            Connection, Value,
            fake::{FakeBus, FakeReply},
        };
        let bus = FakeBus::start().expect("bus");
        let client = Connection::connect_address(&bus.address()).expect("client");
        let path = Path::new("/tmp/a b.txt");
        bus.set_handler(|_| FakeReply::Return(vec![]));
        assert!(system::select(&client, path));
        let asked = bus.received();
        let call = asked
            .iter()
            .find(|m| m.member.as_deref() == Some("ShowItems"));
        assert_eq!(
            call.and_then(|m| m.body.first()?.as_array()?.first()),
            Some(&Value::str("file:///tmp/a%20b.txt"))
        );
        // Without a file manager on the bus the folder is opened instead.
        bus.set_handler(|_| FakeReply::Error("org.freedesktop.DBus.Error.X".into(), String::new()));
        assert!(!system::select(&client, path));
    }

    #[test]
    fn explorer_gets_paths_without_the_verbatim_prefix() {
        let plain = |p: &str| plain_windows_path(p);
        assert_eq!(plain(r"\\?\C:\a b\c.txt").as_deref(), Some(r"C:\a b\c.txt"));
        assert_eq!(
            plain(r"\\?\UNC\server\share\c.txt").as_deref(),
            Some(r"\\server\share\c.txt")
        );
        assert_eq!(plain(r"C:\c.txt"), None);
        assert_eq!(plain(r"\\?\Volume{1}\c.txt"), None);
        assert_eq!(plain(r"\\?\C:\dir.\c.txt"), None);
    }

    #[cfg(unix)]
    #[test]
    fn launcher_helpers_are_reaped() -> io::Result<()> {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "exit 3"]);
        let status = launch(command)?.join().ok().flatten();
        assert_eq!(status.and_then(|s| s.code()), Some(3));
        Ok(())
    }
}
