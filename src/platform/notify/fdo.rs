//! `org.freedesktop.Notifications` over the in-crate D-Bus client.
//!
//! One connection serves every notification: `Notify` returns the server's id, and a single
//! signal handler maps `ActionInvoked` / `NotificationClosed` ids back to tokens.

use super::{
    ActivationContext, Backend, CloseReason, DEFAULT_ACTION, Notification, NotificationEvent,
    NotifyError, Slot, Urgency, escape_markup,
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

pub(super) fn quiet_state(conn: &Connection) -> super::QuietState {
    use super::QuietState;
    let mut get = Message::method_call(DEST, PATH, "org.freedesktop.DBus.Properties", "Get")
        .with_body(vec![Value::str(DEST), Value::str("Inhibited")]);
    get.flags |= 2; // NO_AUTO_START
    let reply = conn.call(get, Duration::from_millis(500)).ok();
    match reply
        .as_ref()
        .and_then(|m| m.body.first())
        .and_then(Value::as_variant)
        .and_then(Value::as_bool)
    {
        Some(true) => QuietState::Active,
        Some(false) => QuietState::Inactive,
        None => QuietState::Unknown,
    }
}

struct Live {
    token: String,
    since: Instant,
    sender: String,
    context: Option<(Instant, ActivationContext)>,
    _slot: Slot,
}

/// Events remembered for ids that are not tracked yet: a server can report on a
/// notification before the `Notify` reply that names it has been handled.
const MAX_EARLY: usize = 32;

/// How many shown notifications are remembered so that they can be replaced or withdrawn.
const MAX_SHOWN: usize = 64;

struct Shown {
    id: u32,
    sender: String,
    token: String,
    tag: Option<String>,
}

#[derive(Default)]
struct State {
    shown: VecDeque<Shown>,
    live: HashMap<u32, Live>,
    early: VecDeque<(String, u32, Signal)>,
    ready: VecDeque<(String, Instant, ActivationContext)>,
    owner: Option<String>,
    /// Tracked `Notify` calls still waiting for their id.
    pending: usize,
}

// The startup token is useful only immediately around the click.
const CONTEXT_LIFETIME: Duration = Duration::from_secs(10);

enum Signal {
    Context(Instant, ActivationContext),
    Outcome(Outcome),
}

impl State {
    fn receive(&mut self, sender: &str, id: u32, signal: Signal) -> Option<NotificationEvent> {
        let Some(live) = self.live.get_mut(&id) else {
            if matches!(signal, Signal::Outcome(_)) {
                self.shown
                    .retain(|shown| shown.id != id || shown.sender != sender);
            }
            if self.pending > 0 {
                if self.early.len() == MAX_EARLY {
                    self.early.pop_front();
                }
                self.early.push_back((sender.to_owned(), id, signal));
            }
            return None;
        };
        if live.sender != sender {
            return None;
        }
        match signal {
            Signal::Context(at, context) => {
                live.context = Some((at, context));
                None
            }
            Signal::Outcome(outcome) => {
                let live = self.live.remove(&id)?;
                self.shown.retain(|shown| shown.id != id);
                self.ready.retain(|(route, _, _)| *route != live.token);
                if matches!(outcome, Outcome::Activated(_)) && !live.token.is_empty() {
                    if let Some((at, context)) = live.context {
                        if self.ready.len() == MAX_SHOWN {
                            self.ready.pop_front();
                        }
                        self.ready.push_back((live.token.clone(), at, context));
                    }
                }
                Some(outcome.event(live.token))
            }
        }
    }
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
    let signal_clock = clock.clone();
    conn.on_signal(Arc::new(move |m: &Message| {
        let Some(sender) = m.sender.as_deref() else {
            return;
        };
        if sender == "org.freedesktop.DBus"
            && m.interface.as_deref() == Some("org.freedesktop.DBus")
            && m.member.as_deref() == Some("NameOwnerChanged")
            && m.body.first().and_then(Value::as_str) == Some(DEST)
        {
            let Some(owner) = m.body.get(2).and_then(Value::as_str) else {
                return;
            };
            let mut state = lock(&handler_state);
            state.shown.clear();
            state.live.clear();
            state.early.clear();
            state.ready.clear();
            state.owner = Some(owner.to_owned());
            return;
        }
        if m.interface.as_deref() != Some(DEST) || m.path.as_deref() != Some(PATH) {
            return;
        }
        let Some(id) = m.body.first().and_then(Value::as_u32) else {
            return;
        };
        let signal = match m.member.as_deref() {
            Some("ActivationToken") => {
                let Some(token) = m
                    .body
                    .get(1)
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty() && v.len() <= 4096)
                else {
                    return;
                };
                Signal::Context(signal_clock(), ActivationContext(token.to_owned()))
            }
            Some("ActionInvoked") => Signal::Outcome(Outcome::Activated(
                m.body
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or(DEFAULT_ACTION)
                    .to_owned(),
            )),
            Some("NotificationClosed") => Signal::Outcome(Outcome::Closed(CloseReason::from_fdo(
                m.body.get(1).and_then(Value::as_u32).unwrap_or(4),
            ))),
            _ => return,
        };
        let event = lock(&handler_state).receive(sender, id, signal);
        if let Some(event) = event {
            handler_sink(event);
        }
    }));
    for member in ["ActionInvoked", "NotificationClosed", "ActivationToken"] {
        conn.add_match(&format!(
            "type='signal',sender='{DEST}',interface='{DEST}',member='{member}'"
        ))
        .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    }
    conn.add_match(&format!("type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{DEST}'"))
        .map_err(|e|NotifyError::Unavailable(e.to_string()))?;
    Ok(Box::new(Fdo {
        app: app_name.to_string(),
        conn,
        state,
        sink,
        clock,
    }))
}

impl Backend for Fdo {
    fn take_activation_context(&self, route: &str) -> Option<ActivationContext> {
        let now = (self.clock)();
        let mut state = lock(&self.state);
        state
            .ready
            .retain(|(_, at, _)| now.saturating_duration_since(*at) < CONTEXT_LIFETIME);
        let pos = state
            .ready
            .iter()
            .position(|(token, _, _)| token == route)?;
        state.ready.remove(pos).map(|(_, _, context)| context)
    }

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
                let sender = reply
                    .sender
                    .ok_or_else(|| NotifyError::Failed("Missing notification sender".into()))?;
                reply
                    .body
                    .first()
                    .and_then(Value::as_u32)
                    .map(|id| (id, sender))
                    .ok_or_else(|| {
                        NotifyError::Failed("the notification server returned no id".into())
                    })
            });
        let early = {
            let mut state = lock(&self.state);
            let tracked = slot.is_some();
            state.pending -= usize::from(tracked);
            let mut event = None;
            if let Ok((id, sender)) = &id {
                // A restart can race the call. Keep the reply from the new owner,
                // even when the change signal arrived while waiting for it.
                if state.owner.as_ref().is_none_or(|owner| owner == sender) {
                    state.live.remove(id);
                    state.shown.retain(|shown| shown.id != *id);
                    if state.shown.len() == MAX_SHOWN {
                        state.shown.pop_front();
                    }
                    state.shown.push_back(Shown {
                        id: *id,
                        sender: sender.clone(),
                        token: n.token.clone(),
                        tag: n.tag.clone(),
                    });
                    if let Some(slot) = slot {
                        state.live.insert(
                            *id,
                            Live {
                                token: n.token.clone(),
                                sender: sender.clone(),
                                since: (self.clock)(),
                                _slot: slot,
                                context: None,
                            },
                        );
                        // A token and its action may both have arrived before this reply.
                        let pending = std::mem::take(&mut state.early);
                        for (origin, seen, signal) in pending {
                            if seen == *id && origin == *sender {
                                if event.is_none() {
                                    event = state.receive(sender, seen, signal);
                                }
                            } else {
                                state.early.push_back((origin, seen, signal));
                            }
                        }
                    }
                }
            }
            if state.pending == 0 {
                state.early.clear();
            }
            event
        };
        id?;
        if let Some(event) = early {
            (self.sink)(event);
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

#[cfg(test)]
mod activation_tests {
    use super::*;
    use crate::platform::notify::Limiter;

    #[test]
    fn another_sender_cannot_set_context_or_consume_a_click() {
        let mut state = State::default();
        let slots = Limiter::new(1);
        let Some(slot) = slots.try_acquire() else {
            panic!("first slot")
        };
        state.live.insert(
            7,
            Live {
                token: "route".into(),
                sender: ":1.7".into(),
                since: Instant::now(),
                context: None,
                _slot: slot,
            },
        );
        state.receive(
            ":1.8",
            7,
            Signal::Context(Instant::now(), ActivationContext("wrong".into())),
        );
        let click = || Signal::Outcome(Outcome::Activated("default".into()));
        assert!(state.receive(":1.8", 7, click()).is_none());
        assert!(state.receive(":1.7", 7, click()).is_some());
        assert!(state.ready.is_empty());
    }
}
