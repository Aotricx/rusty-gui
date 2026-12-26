//! Fails when code that faces outward appears in a file nobody reviewed for it, or when a file
//! grows a private copy of a rule `rusty_gui::untrusted` owns. See `docs/UNTRUSTED-INPUT.md`.

use std::{fs, path::Path};

/// Every source file with its lines of code: no comments, nothing from its unit tests on.
fn sources(dir: &Path, out: &mut Vec<(String, Vec<String>)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        panic!("cannot read {}", dir.display());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let Ok(text) = fs::read_to_string(&path) else {
                panic!("cannot read {}", path.display());
            };
            let lines = text
                .lines()
                .take_while(|l| !l.starts_with("mod tests"))
                .filter(|l| !l.trim_start().starts_with("//"))
                .map(str::to_owned)
                .collect();
            let root = Path::new(env!("CARGO_MANIFEST_DIR"));
            let name = path.strip_prefix(root).unwrap_or(&path);
            out.push((name.to_string_lossy().replace('\\', "/"), lines));
        }
    }
}

/// Asserts that lines `matches` accepts occur in exactly the `reviewed` files.
fn only_in(what: &str, matches: impl Fn(&str) -> bool, reviewed: &[(&str, &str)]) {
    let mut all = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    assert!(all.len() > 200, "the scan must see the crate");
    let mut problems = Vec::new();
    for (file, lines) in &all {
        let hit = lines.iter().find(|l| matches(l));
        let known = reviewed.iter().any(|(name, _)| name == file);
        match (hit, known) {
            (Some(line), false) => problems.push(format!("{file} is new: {}", line.trim())),
            (None, true) => problems.push(format!("{file} no longer does this: drop its entry")),
            _ => {}
        }
    }
    assert!(
        problems.is_empty(),
        "{what}. Read docs/UNTRUSTED-INPUT.md, then record why it is safe here:\n{}",
        problems.join("\n")
    );
}

#[test]
fn only_reviewed_files_listen_for_connections() {
    only_in(
        "Code that accepts connections must authenticate its peers",
        |l| l.contains("Listener::bind(") || l.contains("CreateNamedPipe"),
        &[
            (
                "src/net/tls/macos.rs",
                "loopback relay that carries ciphertext for one STARTTLS stream",
            ),
            (
                "src/platform/daemon.rs",
                "loopback readiness signal for a child this process starts",
            ),
            ("src/platform/dbus/fake.rs", "test bus on a private socket"),
            (
                "src/platform/single_instance.rs",
                "owner-only socket, or loopback with a secret token",
            ),
            (
                "src/platform/web.rs",
                "loopback preview a developer asks for with --serve: reads the built page, nothing else",
            ),
        ],
    );
}

#[test]
fn only_reviewed_files_start_processes() {
    only_in(
        "Code that starts a process must take arguments separately and never a command line",
        |l| {
            [
                "Command::new(",
                "posix_spawn(",
                "CreateProcessW(",
                "ShellExecuteW(",
            ]
            .iter()
            .any(|call| l.contains(call))
        },
        &[
            (
                "src/platform/appearance.rs",
                "fixed settings reader, fixed names passed separately",
            ),
            (
                "src/platform/daemon.rs",
                "host-chosen program and arguments",
            ),
            (
                "src/platform/dialogs.rs",
                "fixed Linux dialog helpers, arguments passed separately",
            ),
            (
                "src/platform/keystore/security_tool.rs",
                "fixed system tool, names passed separately or quoted, secrets only through a pipe",
            ),
            (
                "src/platform/notify/macos.rs",
                "fixed script, text passed as arguments",
            ),
            (
                "src/platform/permissions/macos.rs",
                "fixed system settings pages",
            ),
            (
                "src/platform/permissions/windows.rs",
                "fixed system settings pages",
            ),
            ("src/platform/power/linux.rs", "fixed inhibitor helper"),
            (
                "src/platform/safe_open.rs",
                "opens only what `decide` allows, reveals the rest",
            ),
            (
                "src/platform/web.rs",
                "Cargo and rustc for the developer's own project, arguments passed separately",
            ),
            (
                "src/terminal/pty.rs",
                "the host's PtyCommand, arguments passed separately",
            ),
        ],
    );
}

#[test]
fn only_the_shared_module_judges_links_and_reading_order() {
    only_in(
        "Link schemes and reordering characters are judged by rusty_gui::untrusted",
        |l| {
            [
                "\"javascript:",
                "\"vbscript:",
                "\"data:text",
                "202A}'",
                "202E}'",
                "2066}'",
            ]
            .iter()
            .any(|own| l.contains(own))
        },
        &[("src/untrusted.rs", "the shared rules")],
    );
}
