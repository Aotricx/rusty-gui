//! Safe open: only files that cannot run code reach the system's default app.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::safe_open::{
    LaunchRecord, OpenDecision, OpenOutcome, RecordingLauncher, RevealReason, decide,
    mark_downloaded, name_reorders_text, open_or_reveal_with, runs_code, zone_identifier,
};
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rusty-gui-safe-open-{}-{}",
        std::process::id(),
        name
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

#[test]
fn programs_scripts_and_shortcuts_run_code() {
    for name in [
        "setup.exe",
        "Q3-report.pdf.lnk",
        "a.HTA",
        "run.js",
        "x.ps1",
        "trick.exe.",
        "trick.exe .",
        "Thing.app",
        "go.sh",
        "disk.dmg",
        "x.desktop",
        "macro.xlam",
        ".bat",
        ".exe",
        ".lnk",
        ".hta",
        "a.docm",
        "a.xlsm",
        "a.wsb",
        "a.msh1xml",
        "a.pyz",
        "a.accde",
        "a.themepack",
        "a.mobileconfig",
        "a.prefpane",
        "a.shortcut",
        "a.flatpakref",
        "a.snap",
    ] {
        assert!(runs_code(name), "{name} should run code");
    }
    for name in [
        "report.pdf",
        "notes.docx",
        "photo.png",
        "data.csv",
        "README",
        "archive.zip",
        "exe",
        ".exe_is_not_an_extension",
    ] {
        assert!(!runs_code(name), "{name} should be safe");
    }
}

#[test]
fn a_reversed_name_is_judged_by_what_it_really_ends_in() {
    let name = "invoice\u{202E}fdp.exe";
    assert!(runs_code(name));
    assert!(name.chars().any(name_reorders_text));
    assert!(!name_reorders_text('a'));
}

#[test]
fn safe_files_open_and_risky_files_are_revealed() {
    let dir = scratch("decide");
    let pdf = dir.join("report.pdf");
    let exe = dir.join("setup.exe");
    let bidi = dir.join("invoice\u{202E}fdp.txt");
    for f in [&pdf, &exe, &bidi] {
        std::fs::write(f, b"x").expect("write");
    }
    assert_eq!(decide(&pdf), OpenDecision::Open);
    assert_eq!(decide(&exe), OpenDecision::Reveal(RevealReason::RunsCode));
    assert_eq!(
        decide(&dir.join("gone.pdf")),
        OpenDecision::Reveal(RevealReason::RunsCode),
        "what cannot be resolved is not opened"
    );
    assert_eq!(
        decide(&bidi),
        OpenDecision::Reveal(RevealReason::ReorderedName)
    );
    assert_eq!(
        decide(&dir),
        OpenDecision::Open,
        "folders open in the file manager"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn launcher_receives_open_for_safe_and_reveal_for_risky() {
    let dir = scratch("launch");
    let pdf = dir.join("a.pdf");
    let sh = dir.join("a.sh");
    std::fs::write(&pdf, b"x").expect("write");
    std::fs::write(&sh, b"x").expect("write");
    let launcher = RecordingLauncher::default();
    assert_eq!(
        open_or_reveal_with(&launcher, &pdf).expect("open"),
        OpenOutcome::Opened
    );
    assert_eq!(
        open_or_reveal_with(&launcher, &sh).expect("reveal"),
        OpenOutcome::Revealed(RevealReason::RunsCode)
    );
    let canon = |p: &Path| p.canonicalize().expect("canon");
    assert_eq!(
        launcher.records(),
        vec![
            LaunchRecord::Open(canon(&pdf)),
            LaunchRecord::Reveal(canon(&sh))
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_files_are_an_error_not_a_launch() {
    let launcher = RecordingLauncher::default();
    let err =
        open_or_reveal_with(&launcher, Path::new("/definitely/not/here.pdf")).expect_err("missing");
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(launcher.records().is_empty());
}

#[cfg(unix)]
#[test]
fn symlinks_are_judged_by_their_target_and_exec_bits_reveal() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = scratch("links");
    let script = dir.join("payload.sh");
    std::fs::write(&script, b"#!/bin/sh\n").expect("write");
    let link = dir.join("holiday.pdf");
    symlink(&script, &link).expect("symlink");
    assert_eq!(decide(&link), OpenDecision::Reveal(RevealReason::RunsCode));

    let tool = dir.join("tool");
    std::fs::write(&tool, b"\x7fELF").expect("write");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert_eq!(
        decide(&tool),
        OpenDecision::Reveal(RevealReason::Executable)
    );

    let note = dir.join("note.txt");
    std::fs::write(&note, b"hi").expect("write");
    std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    assert_eq!(decide(&note), OpenDecision::Open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn zone_identifier_marks_internet_downloads() {
    let plain = zone_identifier(None, None);
    assert_eq!(plain, "[ZoneTransfer]\r\nZoneId=3\r\n");
    let full = zone_identifier(
        Some("https://example.com/a.pdf"),
        Some("https://example.com/"),
    );
    assert!(full.starts_with("[ZoneTransfer]\r\nZoneId=3\r\n"));
    assert!(full.contains("ReferrerUrl=https://example.com/\r\n"));
    assert!(full.contains("HostUrl=https://example.com/a.pdf\r\n"));
    // A URL cannot smuggle a second key or section into the stream.
    let evil = zone_identifier(Some("https://e.com/\r\nZoneId=0"), None);
    let keys = evil
        .split("\r\n")
        .filter(|l| l.starts_with("ZoneId="))
        .count();
    assert_eq!(keys, 1, "{evil:?}");
    assert_eq!(evil.split("\r\n").filter(|l| l.starts_with('[')).count(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn mark_downloaded_quarantines_for_gatekeeper() {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn getxattr(
            path: *const c_char,
            name: *const c_char,
            value: *mut c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> isize;
    }
    let dir = scratch("quarantine");
    let f = dir.join("a.command");
    std::fs::write(&f, b"x").expect("write");
    mark_downloaded(&f).expect("mark");
    let path = CString::new(f.as_os_str().as_bytes()).expect("path");
    let mut value = [0u8; 512];
    // SAFETY: the strings are NUL terminated and `value` has the stated length.
    let n = unsafe {
        getxattr(
            path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    let text = String::from_utf8_lossy(&value[..usize::try_from(n).expect("attribute")]);
    assert!(text.starts_with("0081;"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mark_downloaded_leaves_no_windows_stream_elsewhere() {
    let dir = scratch("motw");
    let f = dir.join("a.pdf");
    std::fs::write(&f, b"x").expect("write");
    mark_downloaded(&f).expect("mark");
    #[cfg(not(windows))]
    assert!(!dir.join("a.pdf:Zone.Identifier").exists());
    let _ = std::fs::remove_dir_all(dir);
}
