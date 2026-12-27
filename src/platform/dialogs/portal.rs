//! The file dialog of the desktop, asked for over D-Bus (`org.freedesktop.portal.FileChooser`).
use super::{DialogKind, DialogResult, FileDialog};
use crate::platform::dbus::{Connection, DbusError, Message, Value};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// A portal that cannot show its dialog says so at once. Nobody closes one this soon.
const SHOWN: Duration = Duration::from_millis(500);

/// Shows the dialog and waits for the person. `None` when this desktop has no portal for files.
pub(super) fn run(bus: &Connection, kind: DialogKind, dialog: &FileDialog) -> Option<DialogResult> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let token = format!(
        "rusty_gui_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let sender = bus.unique_name().trim_start_matches(':').replace('.', "_");
    let expected = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");

    // The answer can come before the reply to the call, so listen first and sort out later.
    let (tx, rx) = mpsc::channel();
    let handler = bus.on_signal(std::sync::Arc::new(move |signal: &Message| {
        if signal.interface.as_deref() == Some(REQUEST)
            && signal.member.as_deref() == Some("Response")
        {
            let _ = tx.send((signal.path.clone(), signal.body.clone()));
        }
    }));
    let result = ask(bus, kind, dialog, &token, expected, &rx);
    bus.remove_signal_handler(handler);
    result
}

fn ask(
    bus: &Connection,
    kind: DialogKind,
    dialog: &FileDialog,
    token: &str,
    expected: String,
    answers: &mpsc::Receiver<(Option<String>, Vec<Value>)>,
) -> Option<DialogResult> {
    let rule =
        |path: &str| format!("type='signal',interface='{REQUEST}',member='Response',path='{path}'");
    bus.add_match(&rule(&expected)).ok()?;
    let member = match kind {
        DialogKind::SaveFile => "SaveFile",
        _ => "OpenFile",
    };
    let call = Message::method_call(
        SERVICE,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
        member,
    )
    .with_body(vec![
        Value::str(crate::platform::linux::parent_window()),
        Value::str(title(kind, dialog)),
        options(kind, dialog, token),
    ]);
    // Starting the service on demand takes a while on a cold desktop.
    let reply = match bus.call(call, Duration::from_secs(30)) {
        Ok(reply) => reply,
        // No portal, or one without a file dialog: the caller has other ways.
        Err(DbusError::Remote { .. } | DbusError::Timeout) => return None,
        Err(error) => return Some(Err(error.to_string())),
    };
    // Portals before version 0.9 choose the path themselves.
    let handle = match reply.body.first() {
        Some(Value::Path(path)) if *path != expected => {
            bus.add_match(&rule(path)).ok()?;
            path.clone()
        }
        _ => expected,
    };
    // Who answered. Asking only now would miss a portal that stopped right after its answer.
    let portal = reply.sender.filter(|name| name.starts_with(':'));
    let portal = portal.or_else(|| owner(bus).ok().flatten());
    let mut gone = false;
    let since = Instant::now();
    loop {
        match answers.recv_timeout(Duration::from_secs(1)) {
            Ok((path, body)) if path.as_deref() == Some(&handle) => {
                return answer(&body, since.elapsed() >= SHOWN);
            }
            Ok(_) => {}
            Err(_) if !bus.is_connected() => {
                return Some(Err("the desktop closed the file dialog".into()));
            }
            // A portal that stopped or started again knows nothing of this dialog any more. Its
            // last answer may still be on the way, so look once more before asking differently.
            Err(_) if gone => return None,
            Err(_) => gone = owner(bus).is_ok_and(|now| now.is_none() || now != portal),
        }
    }
}

/// GTK's portal shows a window without any name when it gets none.
fn title(kind: DialogKind, dialog: &FileDialog) -> &str {
    dialog.title.as_deref().unwrap_or(match kind {
        DialogKind::OpenFile => "Open File",
        DialogKind::OpenFiles => "Open Files",
        DialogKind::SaveFile => "Save File",
        DialogKind::OpenFolder => "Choose Folder",
    })
}

/// The program that is the portal at this moment, or none. An error when the bus did not say.
fn owner(bus: &Connection) -> Result<Option<String>, DbusError> {
    let reply = bus.call_method(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        vec![Value::str(SERVICE)],
        Duration::from_secs(5),
    );
    match reply {
        Ok(reply) => Ok(reply
            .body
            .first()
            .and_then(Value::as_str)
            .map(str::to_owned)),
        Err(DbusError::Remote { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

fn options(kind: DialogKind, dialog: &FileDialog, token: &str) -> Value {
    let mut options = vec![
        ("handle_token", Value::str(token)),
        ("modal", Value::Bool(true)),
    ];
    match kind {
        DialogKind::OpenFiles => options.push(("multiple", Value::Bool(true))),
        DialogKind::OpenFolder => options.push(("directory", Value::Bool(true))),
        DialogKind::SaveFile => {
            if let Some(name) = dialog.safe_default_name() {
                options.push(("current_name", Value::str(name)));
            }
        }
        DialogKind::OpenFile => {}
    }
    if let Some(folder) = &dialog.directory {
        let mut bytes = folder.as_os_str().as_bytes().to_vec();
        bytes.push(0);
        options.push(("current_folder", Value::byte_array(&bytes)));
    }
    let filters: Vec<Value> = dialog
        .filters
        .iter()
        .filter(|_| kind != DialogKind::OpenFolder)
        .filter_map(|filter| {
            let patterns: Vec<Value> = filter
                .extensions
                .iter()
                .map(|e| e.trim_start_matches('.'))
                .filter(|e| !e.is_empty())
                .map(|e| Value::Struct(vec![Value::U32(0), Value::str(any_case(e))]))
                .collect();
            (!patterns.is_empty()).then(|| {
                Value::Struct(vec![
                    Value::str(&*filter.name),
                    Value::array("(us)", patterns),
                ])
            })
        })
        .collect();
    if !filters.is_empty() {
        options.push(("filters", Value::array("(sa(us))", filters)));
    }
    Value::props(options)
}

/// Portal patterns heed the case, and cameras write `.JPG`.
fn any_case(extension: &str) -> String {
    let mut out = String::from("*.");
    for c in extension.chars() {
        if c.is_ascii_alphabetic() {
            out.extend(['[', c.to_ascii_lowercase(), c.to_ascii_uppercase(), ']']);
        } else {
            out.push(c);
        }
    }
    out
}

/// `None` when the portal could not show its dialog, so another way is tried. `shown` tells that
/// the dialog was open for a while: GTK's portal answers Escape and its close button like a fault.
fn answer(body: &[Value], shown: bool) -> Option<DialogResult> {
    match body.first().and_then(Value::as_u32) {
        Some(0) => {}
        Some(1) => return Some(Ok(None)),
        Some(2) if shown => return Some(Ok(None)),
        _ => return None,
    }
    let uris = body
        .get(1)
        .and_then(|results| results.get("uris"))
        .map(|uris| uris.as_variant().unwrap_or(uris))
        .and_then(Value::as_array)
        .unwrap_or_default();
    let list: Vec<&str> = uris.iter().filter_map(Value::as_str).collect();
    let files = crate::platform::uri_list::parse(list.join("\n").as_bytes()).0;
    Some(Ok((!files.is_empty()).then_some(files)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dbus::fake::{FakeBus, FakeReply};
    use crate::platform::dialogs::FileFilter;
    use std::path::PathBuf;

    /// Runs a dialog against a portal that answers with `code` and `uris`.
    fn answered(
        kind: DialogKind,
        dialog: &FileDialog,
        code: u32,
        uris: &[&str],
    ) -> (Option<DialogResult>, Message) {
        let bus = FakeBus::start().expect("bus");
        let handle = "/org/freedesktop/portal/desktop/request/old/1";
        bus.set_handler(|call| match call.member.as_deref() {
            Some("OpenFile" | "SaveFile") => FakeReply::Return(vec![Value::path(
                "/org/freedesktop/portal/desktop/request/old/1",
            )]),
            _ => FakeReply::Return(vec![]),
        });
        let portal = Connection::connect_address(&bus.address()).expect("portal");
        assert!(portal.request_name(SERVICE).expect("name"));
        let client = Connection::connect_address(&bus.address()).expect("client");
        std::thread::scope(|scope| {
            let running = scope.spawn(|| run(&client, kind, dialog));
            let wait = Duration::from_secs(20);
            let call = bus
                .wait_for(
                    |m| matches!(m.member.as_deref(), Some("OpenFile" | "SaveFile")),
                    wait,
                )
                .expect("the dialog was asked for");
            let uris = uris.iter().map(|u| Value::str(*u)).collect();
            bus.emit(Message::signal(handle, REQUEST, "Response").with_body(vec![
                Value::U32(code),
                Value::props(vec![("uris", Value::array("s", uris))]),
            ]));
            (running.join().expect("no panic"), call)
        })
    }

    #[test]
    fn the_desktops_dialog_gives_the_chosen_files() {
        let dialog = FileDialog::new()
            .with_title("Add files")
            .with_directory("/home/me")
            .with_filter(FileFilter::new("Pictures", ["png"]));
        let (result, call) = answered(
            DialogKind::OpenFiles,
            &dialog,
            0,
            &["file:///home/me/a%20b.png", "file:///home/me/c.png"],
        );
        let files: Vec<PathBuf> = vec!["/home/me/a b.png".into(), "/home/me/c.png".into()];
        assert_eq!(result, Some(Ok(Some(files))));
        assert_eq!(call.body[1].as_str(), Some("Add files"));
        let options = &call.body[2];
        let option = |name| {
            options
                .get(name)
                .map(|v| v.as_variant().unwrap_or(v).clone())
        };
        assert_eq!(option("multiple"), Some(Value::Bool(true)));
        assert_eq!(
            option("current_folder"),
            Some(Value::byte_array(b"/home/me\0"))
        );
        assert!(format!("{:?}", option("filters")).contains("*.[pP][nN][gG]"));
    }

    #[test]
    fn closing_the_dialog_cancels_and_a_broken_portal_leaves_it_to_the_helpers() {
        let dialog = FileDialog::new().with_default_name("notes.txt");
        let (result, call) = answered(DialogKind::SaveFile, &dialog, 1, &[]);
        assert_eq!(result, Some(Ok(None)));
        assert_eq!(call.member.as_deref(), Some("SaveFile"));
        assert_eq!(call.body[1].as_str(), Some("Save File"));
        assert_eq!(answer(&[Value::U32(2)], false), None);
    }

    #[test]
    fn escape_in_gtks_dialog_cancels_and_never_says_that_there_is_no_dialog() {
        assert_eq!(answer(&[Value::U32(2)], true), Some(Ok(None)));
    }

    #[test]
    fn a_desktop_without_a_portal_leaves_it_to_the_helpers() {
        let bus = FakeBus::start().expect("bus");
        bus.set_handler(|call| match call.member.as_deref() {
            Some("OpenFile") => FakeReply::Error(
                "org.freedesktop.DBus.Error.ServiceUnknown".into(),
                "no such service".into(),
            ),
            _ => FakeReply::Return(vec![]),
        });
        let client = Connection::connect_address(&bus.address()).expect("client");
        assert_eq!(run(&client, DialogKind::OpenFile, &FileDialog::new()), None);
    }

    #[test]
    fn a_portal_that_stops_with_its_dialog_open_leaves_it_to_the_helpers() {
        let bus = FakeBus::start().expect("bus");
        bus.set_handler(|_| {
            FakeReply::Return(vec![Value::path(
                "/org/freedesktop/portal/desktop/request/old/1",
            )])
        });
        let portal = Connection::connect_address(&bus.address()).expect("portal");
        assert!(portal.request_name(SERVICE).expect("name"));
        let client = Connection::connect_address(&bus.address()).expect("client");
        std::thread::scope(|scope| {
            let running = scope.spawn(|| run(&client, DialogKind::OpenFile, &FileDialog::new()));
            bus.wait_for(
                |m| m.member.as_deref() == Some("GetNameOwner"),
                Duration::from_secs(20),
            )
            .expect("the dialog is open");
            drop(portal);
            assert_eq!(running.join().expect("no panic"), None);
        });
    }

    #[test]
    fn a_portal_that_stops_right_after_its_answer_leaves_it_to_the_helpers() {
        let bus = FakeBus::start().expect("bus");
        bus.set_handler(|_| {
            FakeReply::Return(vec![Value::path(
                "/org/freedesktop/portal/desktop/request/old/1",
            )])
        });
        let client = Connection::connect_address(&bus.address()).expect("client");
        assert_eq!(run(&client, DialogKind::OpenFile, &FileDialog::new()), None);
    }
}
