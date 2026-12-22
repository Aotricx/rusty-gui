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
use std::collections::{HashMap, VecDeque};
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

/// Events remembered for ids that are not tracked yet: a server can report on a
/// notification before the `Notify` reply that names it has been handled.
const MAX_EARLY: usize = 32;

/// How many shown notifications are remembered so that they can be replaced or withdrawn.
const MAX_SHOWN: usize = 64;

struct Shown {
    id: u32,
    token: String,
    tag: Option<String>,
}

#[derive(Default)]
struct State {
    shown: VecDeque<Shown>,
    live: HashMap<u32, Live>,
    early: VecDeque<(u32, Outcome)>,
    /// Tracked `Notify` calls still waiting for their id.
    pending: usize,
}

enum Outcome {
    Activated(String),
    Closed(CloseReason),
}

impl Outcome {
    fn event(self, token: String) -> NotificationEvent {
        match self {
            Self::Activated(action) => NotificationEvent::Activated { token, action },
            Self::Closed(reason) => NotificationEvent::Closed { token, reason },
        }
    }
}

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

struct Fdo {
    app: String,
    conn: Connection,
    state: Arc<Mutex<State>>,
    sink: EventSink<NotificationEvent>,
    clock: Clock,
}

pub(super) fn create(
    app_name: &str,
    sink: EventSink<NotificationEvent>,
    conn: Connection,
) -> Result<Box<dyn Backend>, NotifyError> {
    create_with_clock(app_name, sink, conn, Arc::new(Instant::now))
}

fn create_with_clock(
    app_name: &str,
    sink: EventSink<NotificationEvent>,
    conn: Connection,
    clock: Clock,
) -> Result<Box<dyn Backend>, NotifyError> {
    let state = Arc::new(Mutex::new(State::default()));
    let handler_state = state.clone();
    let handler_sink = sink.clone();
    conn.on_signal(Arc::new(move |m: &Message| {
        if m.interface.as_deref() != Some(DEST) {
            return;
        }
        let id = m.body.first().and_then(Value::as_u32);
        let Some(id) = id else { return };
        let outcome = match m.member.as_deref() {
            Some("ActionInvoked") => Outcome::Activated(
                m.body
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or(DEFAULT_ACTION)
                    .to_string(),
            ),
            Some("NotificationClosed") => Outcome::Closed(CloseReason::from_fdo(
                m.body.get(1).and_then(Value::as_u32).unwrap_or(4),
            )),
            _ => return,
        };
        let token = {
            let mut state = lock(&handler_state);
            state.shown.retain(|shown| shown.id != id);
            match state.live.remove(&id) {
                Some(live) => live.token,
                None => {
                    if state.pending > 0 {
                        if state.early.len() == MAX_EARLY {
                            state.early.pop_front();
                        }
                        state.early.push_back((id, outcome));
                    }
                    return;
                }
            }
        };
        handler_sink(outcome.event(token));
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
        state,
        sink,
        clock,
    }))
}

impl Backend for Fdo {
    fn expire(&self) {
        let now = (self.clock)();
        lock(&self.state)
            .live
            .retain(|_, l| now.saturating_duration_since(l.since) < EXPIRY);
    }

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
        let replaces = n.tag.as_ref().and_then(|tag| {
            let state = lock(&self.state);
            let same = |shown: &&Shown| shown.tag.as_ref() == Some(tag);
            state.shown.iter().rev().find(same).map(|shown| shown.id)
        });
        let call = Message::method_call(DEST, PATH, DEST, "Notify").with_body(vec![
            Value::str(self.app.clone()),
            Value::U32(replaces.unwrap_or(0)),
            Value::str(n.icon.clone().unwrap_or_default()),
            Value::str(n.title.clone()),
            Value::str(escape_markup(&n.body)),
            Value::array("s", actions),
            Value::props(hints),
            Value::I32(timeout),
        ]);
        if slot.is_some() {
            lock(&self.state).pending += 1;
        }
        let reply = self.conn.call(call, Duration::from_secs(5));
        let id = reply
            .map_err(|e| match e {
                DbusError::Remote { ref name, .. }
                    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") =>
                {
                    NotifyError::Unavailable("no notification server is running".into())
                }
                other => NotifyError::Failed(format!("the notification server: {other}")),
            })
            .and_then(|reply| {
                reply.body.first().and_then(Value::as_u32).ok_or_else(|| {
                    NotifyError::Failed("the notification server returned no id".into())
                })
            });
        let early = {
            let mut state = lock(&self.state);
            let tracked = slot.is_some();
            if tracked {
                state.pending -= 1;
            }
            let early = id.as_ref().ok().filter(|_| tracked).and_then(|&id| {
                let at = state.early.iter().position(|(seen, _)| *seen == id)?;
                state.early.remove(at)
            });
            if state.pending == 0 {
                state.early.clear();
            }
            if let (Ok(id), None) = (&id, &early) {
                // A replaced notification keeps its id, which now answers for this one.
                state.live.remove(id);
                state.shown.retain(|shown| shown.id != *id);
                if state.shown.len() == MAX_SHOWN {
                    state.shown.pop_front();
                }
                state.shown.push_back(Shown {
                    id: *id,
                    token: n.token.clone(),
                    tag: n.tag.clone(),
                });
                if let Some(slot) = slot {
                    state.live.insert(
                        *id,
                        Live {
                            token: n.token.clone(),
                            since: (self.clock)(),
                            _slot: slot,
                        },
                    );
                }
            }
            early
        };
        id?;
        if let Some((_, outcome)) = early {
            (self.sink)(outcome.event(n.token.clone()));
        }
        Ok(())
    }

    fn withdraw(&self, token: &str) -> Result<bool, NotifyError> {
        let ids: Vec<u32> = {
            let mut state = lock(&self.state);
            let (gone, kept) = std::mem::take(&mut state.shown)
                .into_iter()
                .partition(|shown| shown.token == token);
            state.shown = kept;
            let gone: VecDeque<Shown> = gone;
            gone.iter().map(|shown| shown.id).collect()
        };
        let mut any = false;
        for id in ids {
            // The `NotificationClosed` signal that follows reports it and frees its slot.
            let call = Message::method_call(DEST, PATH, DEST, "CloseNotification")
                .with_body(vec![Value::U32(id)]);
            match self.conn.call(call, Duration::from_secs(5)) {
                Ok(_) => any = true,
                // Servers answer so for a notification that is no longer there.
                Err(DbusError::Remote { .. }) => {}
                Err(e) => return Err(NotifyError::Failed(format!("the notification server: {e}"))),
            }
        }
        Ok(any)
    }

    fn name(&self) -> &'static str {
        "freedesktop"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dbus::fake::{FakeBus, FakeReply};
    use crate::platform::notify::{Delivery, Limiter, Notifier};
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    #[test]
    fn expired_notifications_free_their_slots_before_the_next_one() {
        let bus = FakeBus::start().unwrap();
        let next = AtomicU32::new(1);
        bus.set_handler(move |m| {
            if m.member.as_deref() == Some("Notify") {
                FakeReply::Return(vec![Value::U32(next.fetch_add(1, Ordering::SeqCst))])
            } else {
                FakeReply::Ignore
            }
        });
        let offset = Arc::new(AtomicU64::new(0));
        let (start, seconds) = (Instant::now(), offset.clone());
        let clock: Clock =
            Arc::new(move || start + Duration::from_secs(seconds.load(Ordering::SeqCst)));
        let conn = Connection::connect_address(&bus.address()).unwrap();
        let backend = create_with_clock("App", Arc::new(|_| {}), conn, clock).unwrap();
        let notifier = Notifier {
            backend,
            limiter: Limiter::new(8),
        };
        let n = Notification::new("a", "b");
        for _ in 0..8 {
            assert_eq!(notifier.notify(&n).unwrap(), Delivery::Tracked);
        }
        assert_eq!(notifier.notify(&n).unwrap(), Delivery::Untracked);
        offset.store(EXPIRY.as_secs() + 1, Ordering::SeqCst);
        assert_eq!(notifier.notify(&n).unwrap(), Delivery::Tracked);
    }
}
