//! `org.freedesktop.Notifications` over the in-crate D-Bus client.
//!
//! One connection serves every notification: `Notify` returns the server's id, and a single
//! signal handler maps `ActionInvoked` / `NotificationClosed` ids back to tokens.

use super::{
    Backend, CloseReason, DEFAULT_ACTION, Notification, NotificationEvent, NotifyError, Slot,
    Urgency, escape_markup,
};
use crate::platform::dbus::{Connection, DbusError, Message, Value};
use crate::platform::events::EventSink;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const DEST: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// A tracked notification nobody ever reports on is forgotten after this long.
const EXPIRY: Duration = Duration::from_secs(600);

struct Live {
    token: String,
    since: Instant,
    _slot: Slot,
}

type LiveMap = Arc<Mutex<HashMap<u32, Live>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

struct Fdo {
    app: String,
    conn: Connection,
    live: LiveMap,
}

pub(super) fn create(
    app_name: &str,
    sink: EventSink<NotificationEvent>,
    conn: Connection,
) -> Result<Box<dyn Backend>, NotifyError> {
    let live: LiveMap = Arc::new(Mutex::new(HashMap::new()));
    let handler_live = live.clone();
    conn.on_signal(Arc::new(move |m: &Message| {
        if m.interface.as_deref() != Some(DEST) {
            return;
        }
        let id = m.body.first().and_then(Value::as_u32);
        let Some(id) = id else { return };
        match m.member.as_deref() {
            Some("ActionInvoked") => {
                let action = m
                    .body
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or(DEFAULT_ACTION);
                if let Some(l) = lock(&handler_live).remove(&id) {
                    sink(NotificationEvent::Activated {
                        token: l.token.clone(),
                        action: action.to_string(),
                    });
                }
            }
            Some("NotificationClosed") => {
                let reason =
                    CloseReason::from_fdo(m.body.get(1).and_then(Value::as_u32).unwrap_or(4));
                if let Some(l) = lock(&handler_live).remove(&id) {
                    sink(NotificationEvent::Closed {
                        token: l.token.clone(),
                        reason,
                    });
                }
            }
            _ => {}
        }
    }));
    for member in ["ActionInvoked", "NotificationClosed"] {
        conn.add_match(&format!(
            "type='signal',interface='{DEST}',member='{member}'"
        ))
        .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    }
    Ok(Box::new(Fdo {
        app: app_name.to_string(),
        conn,
        live,
    }))
}

impl Backend for Fdo {
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError> {
        let mut actions = vec![Value::str(DEFAULT_ACTION), Value::str("Open")];
        for a in &n.actions {
            actions.push(Value::str(a.id.clone()));
            actions.push(Value::str(a.label.clone()));
        }
        let mut hints: Vec<(&str, Value)> = vec![(
            "urgency",
            Value::Byte(match n.urgency {
                Urgency::Low => 0,
                Urgency::Normal => 1,
                Urgency::Critical => 2,
            }),
        )];
        if let Some(c) = &n.category {
            hints.push(("category", Value::str(c.clone())));
        }
        if let Some(d) = &n.desktop_entry {
            hints.push(("desktop-entry", Value::str(d.clone())));
        }
        if !n.sound {
            hints.push(("suppress-sound", Value::Bool(true)));
        }
        let timeout = n
            .timeout
            .map_or(-1, |t| i32::try_from(t.as_millis()).unwrap_or(i32::MAX));
        let call = Message::method_call(DEST, PATH, DEST, "Notify").with_body(vec![
            Value::str(self.app.clone()),
            Value::U32(0),
            Value::str(n.icon.clone().unwrap_or_default()),
            Value::str(n.title.clone()),
            Value::str(escape_markup(&n.body)),
            Value::array("s", actions),
            Value::props(hints),
            Value::I32(timeout),
        ]);
        let reply = self
            .conn
            .call(call, Duration::from_secs(5))
            .map_err(|e| match e {
                DbusError::Remote { ref name, .. }
                    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") =>
                {
                    NotifyError::Unavailable("no notification server is running".into())
                }
                other => NotifyError::Failed(format!("the notification server: {other}")),
            })?;
        let id =
            reply.body.first().and_then(Value::as_u32).ok_or_else(|| {
                NotifyError::Failed("the notification server returned no id".into())
            })?;
        if let Some(slot) = slot {
            let mut live = lock(&self.live);
            live.retain(|_, l| l.since.elapsed() < EXPIRY);
            live.insert(
                id,
                Live {
                    token: n.token.clone(),
                    since: Instant::now(),
                    _slot: slot,
                },
            );
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "freedesktop"
    }
}
