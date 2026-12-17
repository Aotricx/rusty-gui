//! Rule 0 guard: `rusty-gui` must have zero third-party crate dependencies.

use std::fs;

fn find_manifest_dependency_offenders(manifest: &str) -> Vec<String> {
    let mut current_section = "";
    let mut offenders = Vec::new();

    for (line_no, raw_line) in manifest.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current_section = line;
            let inner = line.trim_start_matches('[').trim_end_matches(']').trim();
            let is_subtable_dep = inner.starts_with("dependencies.")
                || inner.starts_with("dev-dependencies.")
                || inner.starts_with("build-dependencies.")
                || inner.contains(".dependencies.")
                || inner.contains(".dev-dependencies.")
                || inner.contains(".build-dependencies.");
            if is_subtable_dep {
                offenders.push(format!("line {}: {}", line_no + 1, line));
            }
            continue;
        }
        let is_dep_section = current_section == "[dependencies]"
            || current_section == "[dev-dependencies]"
            || current_section == "[build-dependencies]"
            || current_section.ends_with(".dependencies]")
            || current_section.ends_with(".dev-dependencies]")
            || current_section.ends_with(".build-dependencies]");

        if is_dep_section {
            offenders.push(format!(
                "line {}: {} ({})",
                line_no + 1,
                line,
                current_section
            ));
        }
    }

    offenders
}

#[test]
fn cargo_toml_has_zero_dependencies() {
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("Cargo.toml must be readable");
    let offenders = find_manifest_dependency_offenders(&manifest);
    assert!(
        offenders.is_empty(),
        "Rule 0 violation: third-party dependencies are forbidden in Cargo.toml:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn zero_dep_guard_catches_subtable_dependencies() {
    let sample = r#"
[package]
name = "sample"

[dependencies.serde]
version = "1.0"

[target.'cfg(unix)'.dependencies.libc]
version = "0.2"
"#;
    let offenders = find_manifest_dependency_offenders(sample);
    assert!(
        offenders.len() >= 2,
        "expected subtable dependency offenders, got {offenders:?}"
    );
}
