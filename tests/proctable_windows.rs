//! What the process table tells about a program on Windows: its folder, its command line and the
//! variable it was started with.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::proctable::{self, Marker};
use std::process::{Command, Stdio};

const MARKER: &str = "RUSTY_GUI_PROCTABLE_MARK";

struct Ended(std::process::Child);
impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Waits for its input to close when the test below starts it, and does nothing else.
#[test]
fn waiting_program() {
    if std::env::var_os(MARKER).is_some() {
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

#[test]
fn a_program_is_found_by_its_folder_its_words_and_its_variable() {
    let folder = std::env::temp_dir().join(format!("table of ä {}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let value = format!("mark-{}", std::process::id());
    let child = Ended(
        Command::new(std::env::current_exe().expect("exe"))
            .args([
                "--exact",
                "waiting_program",
                "--skip",
                "two words \"quoted\"",
            ])
            .current_dir(&folder)
            .env(MARKER.to_lowercase(), &value)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("child"),
    );
    let list = proctable::list(Some(MARKER)).expect("list");
    let row = list.iter().find(|p| p.pid == child.0.id()).expect("row");
    assert_eq!(row.cwd.as_deref(), Some(folder.as_path()));
    assert_eq!(
        row.argv.as_ref().and_then(|a| a.last()).map(String::as_str),
        Some("two words \"quoted\"")
    );
    assert_eq!(row.marker, Marker::Value(value));
    let own = list.iter().find(|p| p.pid == std::process::id());
    assert_eq!(own.expect("own").marker, Marker::Unset);

    let origins = proctable::origins().expect("origins");
    assert!(!origins.unrelated(child.0.id(), std::process::id()));
    assert!(origins.unrelated(std::process::id(), child.0.id()));
    // The first program of the system was there before every other one.
    assert!(origins.unrelated(4, std::process::id()));
    drop(child);
    let _ = std::fs::remove_dir_all(&folder);
}
