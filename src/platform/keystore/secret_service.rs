//! The freedesktop Secret Service (GNOME Keyring, KWallet, KeePassXC) over D-Bus.
//!
//! Uses a `plain` transport session: secrets cross the local session bus unencrypted, which
//! the bus's own per-user socket permissions protect. Items are filed in the default
//! collection under the attributes `service` and `account`.

use super::{KeyStore, KeyStoreError, check_key};
use crate::platform::dbus::{Connection, DbusError, Message, Value};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

const DEST: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const PROMPT_IFACE: &str = "org.freedesktop.Secret.Prompt";
const CALL: Duration = Duration::from_secs(10);
/// Starting a keyring daemon on demand can take a while.
const ACTIVATE: Duration = Duration::from_secs(30);
/// How long a person gets to type their keyring password.
const PROMPT_WAIT: Duration = Duration::from_secs(120);

type Connector = Arc<dyn Fn() -> Result<Connection, DbusError> + Send + Sync>;

/// The stores that ask one person, one after the other. It holds when they last refused.
type Asking = Arc<Mutex<Option<Instant>>>;

/// Every store of this program on the session bus.
static PERSON: LazyLock<Asking> = LazyLock::new(Asking::default);

struct Session {
    conn: Connection,
    session: String,
    /// Empty while the keyring has none and the store may make one.
    collection: String,
}

/// Secrets in the Secret Service's default collection. See the
/// [module docs](super) for threading rules: every call blocks.
pub struct SecretServiceStore {
    service: String,
    connector: Connector,
    state: Mutex<Option<Session>>,
    creates: bool,
    asking: Asking,
}

fn unavailable(e: &DbusError) -> KeyStoreError {
    KeyStoreError::Unavailable(e.to_string())
}

fn map_err(e: DbusError) -> KeyStoreError {
    match &e {
        DbusError::NoBus(_) | DbusError::Auth(_) | DbusError::Io(_) | DbusError::Disconnected => {
            unavailable(&e)
        }
        DbusError::Remote { name, .. }
            if name.ends_with("ServiceUnknown")
                || name.ends_with("NameHasNoOwner")
                || name.ends_with("NotSupported")
                || name.ends_with("Spawn.ServiceNotFound") =>
        {
            unavailable(&e)
        }
        DbusError::Remote { name, .. }
            if name.ends_with("IsLocked") || name.ends_with("AccessDenied") =>
        {
            KeyStoreError::Denied(e.to_string())
        }
        _ => KeyStoreError::Backend(e.to_string()),
    }
}

/// Whether the cached session stopped working: the collection locked again, or the secret
/// daemon restarted and forgot the session.
fn is_stale(error: &KeyStoreError) -> bool {
    matches!(error, KeyStoreError::Denied(why) | KeyStoreError::Backend(why)
        if ["IsLocked", "NoSession", "UnknownObject"].iter().any(|name| why.contains(name)))
}

fn is_none_path(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_none_or(|p| p == "/")
}

impl SecretServiceStore {
    /// A store for `service` on the session bus. All of them unlock the keyring with one
    /// question: a store that waited while the person refused another one is refused too.
    pub fn new(service: &str) -> Self {
        let mut store = Self::with_connector(service, Arc::new(Connection::session));
        store.asking = Arc::clone(&PERSON);
        store
    }

    /// Shares the question for the password with `other`, as the stores of [`Self::new`] do.
    #[must_use]
    pub fn asking_with(mut self, other: &Self) -> Self {
        self.asking = Arc::clone(&other.asking);
        self
    }

    /// A store that obtains its bus connection from `connector` (for tests and custom buses).
    pub fn with_connector(service: &str, connector: Connector) -> Self {
        Self {
            service: service.to_string(),
            connector,
            state: Mutex::new(None),
            creates: false,
            asking: Asking::default(),
        }
    }

    /// Makes the default collection with the first secret when the keyring has none, as after a
    /// login that no keyring took part in. The keyring then asks the person for its password.
    /// Until then the store is empty. Without this such a keyring is
    /// [`KeyStoreError::Unavailable`].
    #[must_use]
    pub fn creating_collection(mut self) -> Self {
        self.creates = true;
        self
    }

    /// Opens a session and finds the default collection, without reading any secret.
    ///
    /// # Errors
    /// [`KeyStoreError::Unavailable`] when no Secret Service is reachable.
    pub fn probe(&self) -> Result<(), KeyStoreError> {
        self.with_session(false, |_, _, _| Ok(())).map(|_| ())
    }

    /// Runs `f` with an open session. `None` when there is no collection yet and `make` is false.
    fn with_session<R>(
        &self,
        make: bool,
        f: impl Fn(&Connection, &str, &str) -> Result<R, KeyStoreError>,
    ) -> Result<Option<R>, KeyStoreError> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut retried = false;
        loop {
            if state.as_ref().is_none_or(|s| !s.conn.is_connected()) {
                *state = Some(self.open(make)?);
            }
            let Some(session) = state.as_ref() else {
                return Err(KeyStoreError::Unavailable("no session".into()));
            };
            if session.collection.is_empty() && !make {
                // Another program may make it, so it is looked for again the next time.
                *state = None;
                return Ok(None);
            }
            let result = f(&session.conn, &session.session, &session.collection);
            let stale = matches!(&result, Err(e) if is_stale(e));
            if stale || !session.conn.is_connected() {
                *state = None;
            }
            if stale && !retried {
                retried = true;
                continue;
            }
            return result.map(Some);
        }
    }

    fn open(&self, make: bool) -> Result<Session, KeyStoreError> {
        let since = Instant::now();
        let conn = (self.connector)().map_err(|e| unavailable(&e))?;
        let reply = conn
            .call_method(
                DEST,
                SERVICE_PATH,
                SERVICE_IFACE,
                "OpenSession",
                vec![Value::str("plain"), Value::variant(Value::str(""))],
                ACTIVATE,
            )
            .map_err(map_err)?;
        let session = reply
            .body
            .get(1)
            .and_then(Value::as_str)
            .ok_or_else(|| KeyStoreError::Backend("OpenSession returned no session".into()))?
            .to_string();
        let alias = conn
            .call_method(
                DEST,
                SERVICE_PATH,
                SERVICE_IFACE,
                "ReadAlias",
                vec![Value::str("default")],
                CALL,
            )
            .map_err(map_err)?;
        if is_none_path(alias.body.first()) && self.creates {
            let collection = if make {
                create_collection(&conn)?
            } else {
                String::new()
            };
            return Ok(Session {
                conn,
                session,
                collection,
            });
        }
        if is_none_path(alias.body.first()) {
            return Err(KeyStoreError::Unavailable(
                "the Secret Service has no default collection".into(),
            ));
        }
        let collection = alias.body[0].as_str().unwrap_or_default().to_string();
        let locked = conn
            .call_method(
                DEST,
                &collection,
                "org.freedesktop.DBus.Properties",
                "Get",
                vec![Value::str(COLLECTION_IFACE), Value::str("Locked")],
                CALL,
            )
            .map_err(map_err)?;
        let is_locked = locked
            .body
            .first()
            .and_then(Value::as_variant)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if is_locked {
            self.unlock(&conn, &collection, since)?;
        }
        Ok(Session {
            conn,
            session,
            collection,
        })
    }

    /// Unlocks `collection`, which can ask the person for its password. Whoever refused somebody
    /// else after `since` is not asked again.
    fn unlock(
        &self,
        conn: &Connection,
        collection: &str,
        since: Instant,
    ) -> Result<(), KeyStoreError> {
        let mut refused = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        if refused.is_some_and(|at| at >= since) {
            return Err(KeyStoreError::Denied(
                "the unlock prompt was dismissed".into(),
            ));
        }
        // Unlocked meanwhile, it answers without a prompt.
        let unlock = conn
            .call_method(
                DEST,
                SERVICE_PATH,
                SERVICE_IFACE,
                "Unlock",
                vec![Value::array("o", vec![Value::path(collection)])],
                CALL,
            )
            .map_err(map_err)?;
        let Some(prompt) = unlock.body.get(1).and_then(Value::as_str) else {
            return Ok(());
        };
        let answer = run_prompt(conn, prompt);
        if matches!(answer, Err(KeyStoreError::Denied(_))) {
            *refused = Some(Instant::now());
        }
        answer.map(drop)
    }

    fn attributes(&self, key: &str) -> Value {
        Value::dict(
            "s",
            "s",
            vec![
                (Value::str("service"), Value::str(self.service.clone())),
                (Value::str("account"), Value::str(key)),
            ],
        )
    }

    fn find(
        &self,
        conn: &Connection,
        collection: &str,
        key: &str,
    ) -> Result<Option<String>, KeyStoreError> {
        let found = conn
            .call_method(
                DEST,
                collection,
                COLLECTION_IFACE,
                "SearchItems",
                vec![self.attributes(key)],
                CALL,
            )
            .map_err(map_err)?;
        Ok(found
            .body
            .first()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(str::to_string))
    }
}

/// Makes the default collection. The keyring asks for the password it is to have.
fn create_collection(conn: &Connection) -> Result<String, KeyStoreError> {
    let label = "org.freedesktop.Secret.Collection.Label";
    let reply = conn
        .call_method(
            DEST,
            SERVICE_PATH,
            SERVICE_IFACE,
            "CreateCollection",
            vec![
                Value::props(vec![(label, Value::str("Default keyring"))]),
                Value::str("default"),
            ],
            CALL,
        )
        .map_err(map_err)?;
    let made = |v: Option<&Value>| {
        let path = v.and_then(Value::as_str).filter(|p| *p != "/");
        path.map(str::to_string)
    };
    if let Some(path) = made(reply.body.first()) {
        return Ok(path);
    }
    let prompt = reply.body.get(1).and_then(Value::as_str).unwrap_or("/");
    let result = run_prompt(conn, prompt)?;
    made(result.as_ref().map(|v| v.as_variant().unwrap_or(v)))
        .ok_or_else(|| KeyStoreError::Backend("CreateCollection made no collection".into()))
}

/// Runs a Secret Service prompt and gives the result of its `Completed` signal.
fn run_prompt(conn: &Connection, prompt: &str) -> Result<Option<Value>, KeyStoreError> {
    if prompt == "/" {
        return Ok(None);
    }
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let want = prompt.to_string();
    let handler = conn.on_signal(Arc::new(move |m: &Message| {
        if m.member.as_deref() == Some("Completed") && m.path.as_deref() == Some(want.as_str()) {
            let dismissed = m.body.first().and_then(Value::as_bool).unwrap_or(true);
            if let Ok(tx) = tx.lock() {
                let _ = tx.send((!dismissed).then(|| m.body.get(1).cloned()));
            }
        }
    }));
    let outcome = (|| {
        conn.add_match(&format!(
            "type='signal',interface='{PROMPT_IFACE}',member='Completed',path='{prompt}'"
        ))
        .map_err(map_err)?;
        conn.call_method(
            DEST,
            prompt,
            PROMPT_IFACE,
            "Prompt",
            vec![Value::str("")],
            CALL,
        )
        .map_err(map_err)?;
        match rx.recv_timeout(PROMPT_WAIT) {
            Ok(Some(result)) => Ok(result),
            Ok(None) => Err(KeyStoreError::Denied(
                "the unlock prompt was dismissed".into(),
            )),
            Err(_) => Err(KeyStoreError::Denied("the unlock prompt timed out".into())),
        }
    })();
    conn.remove_signal_handler(handler);
    outcome
}

impl KeyStore for SecretServiceStore {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        self.with_session(false, |conn, session, collection| {
            let Some(item) = self.find(conn, collection, key)? else {
                return Ok(None);
            };
            let reply = conn
                .call_method(
                    DEST,
                    &item,
                    ITEM_IFACE,
                    "GetSecret",
                    vec![Value::path(session)],
                    CALL,
                )
                .map_err(map_err)?;
            let secret = reply
                .body
                .first()
                .and_then(Value::as_struct)
                .and_then(|s| s.get(2))
                .and_then(Value::as_bytes)
                .ok_or_else(|| KeyStoreError::Backend("GetSecret returned no value".into()))?;
            String::from_utf8(secret)
                .map(Some)
                .map_err(|_| KeyStoreError::Corrupt("the stored secret is not UTF-8".into()))
        })
        .map(Option::flatten)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        self.with_session(true, |conn, session, collection| {
            let props = Value::props(vec![
                (
                    "org.freedesktop.Secret.Item.Label",
                    Value::str(format!("{} {key}", self.service)),
                ),
                (
                    "org.freedesktop.Secret.Item.Attributes",
                    self.attributes(key),
                ),
            ]);
            let secret = Value::Struct(vec![
                Value::path(session),
                Value::byte_array(&[]),
                Value::byte_array(value.as_bytes()),
                Value::str("text/plain"),
            ]);
            let reply = conn
                .call_method(
                    DEST,
                    collection,
                    COLLECTION_IFACE,
                    "CreateItem",
                    vec![props, secret, Value::Bool(true)],
                    CALL,
                )
                .map_err(map_err)?;
            if let Some(prompt) = reply.body.get(1).and_then(Value::as_str) {
                run_prompt(conn, prompt)?;
            }
            Ok(())
        })
        .map(|_| ())
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        self.with_session(false, |conn, _, collection| {
            let Some(item) = self.find(conn, collection, key)? else {
                return Ok(());
            };
            let reply = conn
                .call_method(DEST, &item, ITEM_IFACE, "Delete", vec![], CALL)
                .map_err(map_err)?;
            if let Some(prompt) = reply.body.first().and_then(Value::as_str) {
                run_prompt(conn, prompt)?;
            }
            Ok(())
        })
        .map(|_| ())
    }

    fn describe(&self) -> String {
        "your system keyring (Secret Service)".into()
    }
}
