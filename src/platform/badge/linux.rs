//! The count in a launcher that listens to `com.canonical.Unity.LauncherEntry`.
use super::Backend;
use crate::platform::dbus::{Connection, Message, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

struct State {
    uri: String,
    /// The launcher takes the number away when this connection ends.
    conn: Mutex<Option<Connection>>,
    count: AtomicUsize,
}

pub(super) struct Launcher(Arc<State>);

impl Launcher {
    pub fn new(desktop_id: &str, conn: Option<Connection>) -> Self {
        Self(Arc::new(State {
            uri: format!("application://{desktop_id}.desktop"),
            conn: Mutex::new(conn),
            count: AtomicUsize::new(0),
        }))
    }
}

impl State {
    /// Tells the newest count. A desktop without a session bus has no such launcher either.
    fn tell(&self) {
        let mut conn = self.conn.lock().unwrap_or_else(PoisonError::into_inner);
        if conn.as_ref().is_none_or(|c| !c.is_connected()) {
            *conn = Connection::session().ok();
        }
        let Some(conn) = conn.as_ref() else { return };
        let count = self.count.load(Ordering::Acquire);
        let entry = Value::props(vec![
            ("count", Value::I64(count.try_into().unwrap_or(i64::MAX))),
            ("count-visible", Value::Bool(count > 0)),
        ]);
        let update = Message::signal(
            "/com/canonical/unity/launcherentry/1",
            "com.canonical.Unity.LauncherEntry",
            "Update",
        );
        let _ = conn.send(update.with_body(vec![Value::Str(self.uri.clone()), entry]));
    }
}

impl Backend for Launcher {
    fn show(&self, count: usize) {
        self.0.count.store(count, Ordering::Release);
        let state = self.0.clone();
        let _ = std::thread::Builder::new()
            .name("app-badge".into())
            .spawn(move || state.tell());
    }
}
