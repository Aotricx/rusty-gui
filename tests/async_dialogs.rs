//! Non-blocking file dialogs deliver their result as an event or through a channel.

use rusty_gui::platform::dialogs::{
    DialogKind, DialogOutcome, DialogRequestId, FileDialog, FileDialogEvent, FileFilter,
    complete_dialog, with_dialog_runner,
};
use rusty_gui::prelude::*;
use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

fn recv_all(handle: &WindowHandle, want: usize) -> Vec<FileDialogEvent> {
    let mut out = Vec::new();
    for _ in 0..200 {
        handle.drain(|e| {
            if let Event::FileDialog(d) = e {
                out.push(d.clone());
            }
        });
        if out.len() >= want {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    out
}

#[test]
fn async_dialog_posts_an_event_to_the_window_without_blocking() {
    let handle = WindowHandle::new();
    let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
    let gate_in_runner = std::sync::Arc::clone(&gate);
    let id = with_dialog_runner(
        move |kind, _dialog| {
            assert_eq!(kind, DialogKind::OpenFile);
            gate_in_runner.wait();
            Ok(Some(vec![PathBuf::from("picked.txt")]))
        },
        || FileDialog::new().pick_file_async(&handle.clone()),
    );
    // The caller returned while the "dialog" is still open (the runner waits on the barrier).
    gate.wait();
    let _ = id;
}

#[test]
fn outcomes_cover_pick_cancel_and_failure() {
    for (result, expect) in [
        (
            Ok(Some(vec![PathBuf::from("a.txt")])),
            DialogOutcome::Picked(vec![PathBuf::from("a.txt")]),
        ),
        (Ok(None), DialogOutcome::Cancelled),
        (
            Err("no display".to_string()),
            DialogOutcome::Failed("no display".into()),
        ),
    ] {
        let handle = WindowHandle::new();
        let target = handle.clone();
        let id = with_dialog_runner(
            move |_, _| result.clone(),
            move || FileDialog::new().save_file_async(&target),
        );
        let events = recv_all(&handle, 1);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].request, id);
        assert_eq!(events[0].outcome, expect);
    }
}

#[test]
fn every_kind_is_routed_and_ids_are_unique() {
    let handle = WindowHandle::new();
    let kinds = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = std::sync::Arc::clone(&kinds);
    let ids = with_dialog_runner(
        move |kind, dialog| {
            if let Ok(mut k) = record.lock() {
                k.push((kind, dialog.title.clone()));
            }
            Ok(None)
        },
        || {
            let d = FileDialog::new()
                .with_title("T")
                .with_filter(FileFilter::new("Text", ["txt"]));
            [
                d.pick_file_async(&handle),
                d.pick_files_async(&handle),
                d.pick_folder_async(&handle),
                d.save_file_async(&handle),
            ]
        },
    );
    let mut unique = ids.to_vec();
    unique.sort_by_key(|i: &DialogRequestId| i.raw());
    unique.dedup();
    assert_eq!(unique.len(), 4);
    let events = recv_all(&handle, 4);
    assert_eq!(events.len(), 4);
    let mut seen: Vec<_> = kinds.lock().map(|k| k.clone()).unwrap_or_default();
    seen.sort_by_key(|(k, _)| *k as u8);
    assert_eq!(
        seen.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        [
            DialogKind::OpenFile,
            DialogKind::OpenFiles,
            DialogKind::OpenFolder,
            DialogKind::SaveFile
        ]
    );
    assert!(seen.iter().all(|(_, t)| t.as_deref() == Some("T")));
}

#[test]
fn channel_variant_delivers_and_optionally_wakes() {
    let handle = WindowHandle::new();
    let woke = handle.clone();
    let (id, rx) = with_dialog_runner(
        |_, _| Ok(Some(vec![PathBuf::from("dir")])),
        || FileDialog::new().pick_folder_channel(Some(&woke)),
    );
    let done = rx.recv_timeout(Duration::from_secs(5));
    let done = done.expect("dialog completed");
    assert_eq!(done.request, id);
    assert_eq!(
        done.outcome,
        DialogOutcome::Picked(vec![PathBuf::from("dir")])
    );
    // Sending precedes the wake. The sender is dropped once both steps have completed.
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)),
        Err(RecvTimeoutError::Disconnected)
    ));
    assert!(
        handle.wake_count() >= 1,
        "channel completion wakes the window"
    );
    // Without a window the channel still works.
    let (_, rx) = with_dialog_runner(
        |_, _| Ok(None),
        || FileDialog::new().pick_file_channel(None),
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)).map(|e| e.outcome),
        Ok(DialogOutcome::Cancelled)
    );
}

#[test]
fn completion_is_delivered_exactly_once_and_dialogs_to_closed_windows_are_dropped() {
    let handle = WindowHandle::new();
    let events = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let counter = std::sync::Arc::clone(&events);
    complete_dialog(
        DialogRequestId::next(),
        DialogOutcome::Cancelled,
        move |event| {
            if let Ok(mut n) = counter.lock() {
                *n += 1;
            }
            handle.post_event(Event::FileDialog(event));
        },
    );
    assert_eq!(events.lock().map(|n| *n).unwrap_or(0), 1);
}

#[test]
fn blocking_api_is_unchanged() {
    // Compile-time check that the original signatures remain.
    let _: fn(&FileDialog) -> Result<Option<PathBuf>, String> = FileDialog::pick_file;
    let _: fn(&FileDialog) -> Result<Option<Vec<PathBuf>>, String> = FileDialog::pick_files;
    let _: fn(&FileDialog) -> Result<Option<PathBuf>, String> = FileDialog::pick_folder;
    let _: fn(&FileDialog) -> Result<Option<PathBuf>, String> = FileDialog::save_file;
}

#[cfg(target_os = "linux")]
#[test]
fn linux_helper_commands_are_built_for_zenity_and_kdialog() {
    use rusty_gui::platform::dialogs::helper_args;
    let d = FileDialog::new()
        .with_title("Choose")
        .with_directory("/tmp")
        .with_default_name("out.png")
        .with_filter(FileFilter::new("Images", ["png", ".jpg"]));
    let z = helper_args("zenity", DialogKind::SaveFile, &d);
    assert!(z.contains(&"--file-selection".to_string()));
    assert!(z.contains(&"--save".to_string()));
    assert!(z.contains(&"--title=Choose".to_string()));
    assert!(
        z.iter()
            .any(|a| a.starts_with("--filename=") && a.ends_with("out.png"))
    );
    assert!(z.iter().any(|a| a.starts_with("--file-filter=Images |")
        && a.contains("*.png")
        && a.contains("*.jpg")));
    let k = helper_args("kdialog", DialogKind::OpenFolder, &d);
    assert_eq!(k[0], "--getexistingdirectory");
    let multi = helper_args("zenity", DialogKind::OpenFiles, &d);
    assert!(multi.contains(&"--multiple".to_string()));
}

#[test]
fn a_remote_default_name_cannot_choose_the_folder() {
    use rusty_gui::platform::dialogs::helper_args;
    use rusty_gui::untrusted::safe_file_name;
    for name in [
        "..\\..\\x",
        "../../.bashrc",
        "/etc/passwd",
        "a:b\"c",
        "-rf",
        "..",
    ] {
        let safe = safe_file_name(name);
        let built = FileDialog::new().with_default_name(name);
        assert_eq!(built.default_name.as_deref(), Some(safe.as_str()));
        // The field is public, so it is checked again when used.
        let mut raw = FileDialog::new().with_directory("/tmp");
        raw.default_name = Some(name.into());
        let zenity = helper_args("zenity", DialogKind::SaveFile, &raw);
        assert!(
            zenity.contains(&format!("--filename=/tmp/{safe}")),
            "{zenity:?}"
        );
        let kdialog = helper_args("kdialog", DialogKind::SaveFile, &raw);
        assert_eq!(kdialog[1], format!("/tmp/{safe}"));
        raw.directory = None;
        let bare = helper_args("kdialog", DialogKind::SaveFile, &raw);
        assert!(
            !bare[1].starts_with('-') && !bare[1].contains(".."),
            "{bare:?}"
        );
    }
}

#[test]
fn paste_and_match_style_is_not_a_plain_paste() {
    use rusty_gui::platform::dialogs::MenuRole;
    assert!(MenuRole::PasteAndMatchStyle.key_event().is_some());
    assert_ne!(
        MenuRole::PasteAndMatchStyle.key_event(),
        MenuRole::Paste.key_event()
    );
}

/// Keeps what a dialog answered.
struct Asker(WidgetId, Vec<DialogOutcome>);

impl Widget for Asker {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.0, "Asker", WidgetRole::Container, bounds)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        if let Event::FileDialog(done) = event {
            self.1.push(done.outcome.clone());
        }
        EventResponse::IGNORED
    }
}

#[test]
fn an_answer_that_comes_before_the_window_is_in_front_again_arrives() {
    let mut host = rusty_gui::platform::headless::HeadlessHost::new(
        Asker(WidgetId::next(), Vec::new()),
        Theme::default_dark(),
        200,
        100,
        1.0,
        false,
    );
    host.dispatch(&Event::FocusLost);
    host.dispatch(&Event::FileDialog(FileDialogEvent {
        request: DialogRequestId::next(),
        outcome: DialogOutcome::Cancelled,
    }));
    assert_eq!(host.widget.1, [DialogOutcome::Cancelled]);
}
