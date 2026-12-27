//! Credential stores: memory, encrypted file, env override, Secret Service (fake bus) and
//! the live OS keychain (ignored; run by hand).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::keystore::{
    AppSecrets, EarlierItem, EarlierItems, EncryptedFileStore, EnvOverride, KeyStore,
    KeyStoreError, MemoryKeyStore,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-keystore-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn exercise(store: &dyn KeyStore) {
    assert_eq!(store.get("a").expect("get"), None);
    store.set("a", "one").expect("set");
    store.set("b", "two ✓ \n multi\nline").expect("set b");
    assert_eq!(store.get("a").expect("get").as_deref(), Some("one"));
    assert_eq!(
        store.get("b").expect("get b").as_deref(),
        Some("two ✓ \n multi\nline")
    );
    store.set("a", "uno").expect("overwrite");
    assert_eq!(store.get("a").expect("get").as_deref(), Some("uno"));
    store.set("empty", "").expect("empty value");
    assert_eq!(store.get("empty").expect("get").as_deref(), Some(""));
    store.delete("a").expect("delete");
    store.delete("a").expect("delete is idempotent");
    assert_eq!(store.get("a").expect("get"), None);
    assert_eq!(
        store.get("b").expect("get b").as_deref(),
        Some("two ✓ \n multi\nline")
    );
    assert!(matches!(store.set("", "x"), Err(KeyStoreError::InvalidKey)));
    assert!(matches!(store.get(""), Err(KeyStoreError::InvalidKey)));
    assert!(!store.describe().is_empty());
}

#[test]
fn memory_store_behaves() {
    exercise(&MemoryKeyStore::default());
}

#[test]
fn encrypted_file_store_behaves_and_never_writes_plaintext() {
    let dir = scratch("file");
    let path = dir.join("secrets.bin");
    let store = EncryptedFileStore::with_key(&path, [7u8; 32]);
    exercise(&store);
    store.set("token", "sk-very-secret-value-123").expect("set");
    let raw = std::fs::read(&path).expect("read file");
    let hay = String::from_utf8_lossy(&raw);
    assert!(!hay.contains("sk-very-secret-value-123"));
    assert!(!hay.contains("token"), "key names are encrypted too");
    assert!(raw.starts_with(b"RGKS"), "versioned header");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Reopen with the same key; persisted.
    let again = EncryptedFileStore::with_key(&path, [7u8; 32]);
    assert_eq!(
        again.get("token").expect("get").as_deref(),
        Some("sk-very-secret-value-123")
    );
    // No temp files left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["secrets.bin".to_string()]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fresh_nonce_every_write_and_tampering_is_detected() {
    let dir = scratch("tamper");
    let path = dir.join("s.bin");
    let store = EncryptedFileStore::with_key(&path, [1u8; 32]);
    store.set("k", "v").expect("set");
    let first = std::fs::read(&path).expect("read");
    store.set("k", "v").expect("set again");
    let second = std::fs::read(&path).expect("read");
    assert_ne!(first, second, "same content must encrypt differently");

    // Wrong key.
    let wrong = EncryptedFileStore::with_key(&path, [2u8; 32]);
    assert!(matches!(wrong.get("k"), Err(KeyStoreError::Corrupt(_))));
    // Flip every byte in turn: always Corrupt, never a wrong value or a panic.
    for i in 0..second.len() {
        let mut bad = second.clone();
        bad[i] ^= 0x01;
        std::fs::write(&path, &bad).expect("write");
        let r = store.get("k");
        assert!(
            matches!(r, Err(KeyStoreError::Corrupt(_))),
            "byte {i}: {r:?}"
        );
    }
    // Truncation.
    std::fs::write(&path, &second[..10]).expect("write");
    assert!(matches!(store.get("k"), Err(KeyStoreError::Corrupt(_))));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn file_key_can_live_in_another_store_and_is_created_once() {
    let dir = scratch("oskey");
    let path = dir.join("s.bin");
    let os: Arc<dyn KeyStore> = Arc::new(MemoryKeyStore::default());
    let a = EncryptedFileStore::with_store_key(&path, os.clone(), "file-key");
    a.set("k", "v").expect("set");
    let key = os.get("file-key").expect("os").expect("key was stored");
    assert_eq!(key.len(), 64, "32 bytes as hex");
    assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    // A second instance finds the same key and reads the data.
    let b = EncryptedFileStore::with_store_key(&path, os.clone(), "file-key");
    assert_eq!(b.get("k").expect("get").as_deref(), Some("v"));
    assert_eq!(
        os.get("file-key").expect("os").as_deref(),
        Some(key.as_str())
    );
    // The key file never touches the disk in this mode.
    assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn key_file_fallback_is_private_and_stable() {
    let dir = scratch("keyfile");
    let path = dir.join("s.bin");
    let a = EncryptedFileStore::with_key_file(&path, dir.join("s.key"));
    a.set("k", "v").expect("set");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("s.key"))
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let b = EncryptedFileStore::with_key_file(&path, dir.join("s.key"));
    assert_eq!(b.get("k").expect("get").as_deref(), Some("v"));
    // A garbage key file is an error, not a silently regenerated key (which would orphan data).
    std::fs::write(dir.join("s.key"), "nope").expect("write");
    let c = EncryptedFileStore::with_key_file(&path, dir.join("s.key"));
    assert!(matches!(c.get("k"), Err(KeyStoreError::Corrupt(_))));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unavailable_os_store_surfaces_as_unavailable_not_a_silent_new_key() {
    struct Broken;
    impl KeyStore for Broken {
        fn get(&self, _: &str) -> Result<Option<String>, KeyStoreError> {
            Err(KeyStoreError::Unavailable("locked".into()))
        }
        fn set(&self, _: &str, _: &str) -> Result<(), KeyStoreError> {
            Err(KeyStoreError::Unavailable("locked".into()))
        }
        fn delete(&self, _: &str) -> Result<(), KeyStoreError> {
            Ok(())
        }
        fn describe(&self) -> String {
            "broken".into()
        }
    }
    let dir = scratch("broken");
    let s = EncryptedFileStore::with_store_key(dir.join("s.bin"), Arc::new(Broken), "k");
    assert!(matches!(
        s.set("a", "b"),
        Err(KeyStoreError::Unavailable(_))
    ));
    assert!(!dir.join("s.bin").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn env_override_wins_and_is_never_persisted() {
    let inner = Arc::new(MemoryKeyStore::default());
    inner.set("api", "stored-key").expect("seed");
    let env = EnvOverride::new(inner.clone())
        .with_var("api", "MY_API_KEY")
        .with_lookup(|name| match name {
            "MY_API_KEY" => Some("  env-key \n".into()),
            "EMPTY_VAR" => Some("   ".into()),
            _ => None,
        });
    assert_eq!(env.get("api").expect("get").as_deref(), Some("env-key"));
    assert!(env.is_overridden("api"));
    // Reads, even repeated, write nothing through.
    for _ in 0..3 {
        env.get("api").expect("get");
    }
    assert_eq!(
        inner.get("api").expect("inner").as_deref(),
        Some("stored-key")
    );
    // Explicit writes go to the store with the value given, never the environment's.
    env.set("api", "typed-key").expect("set");
    assert_eq!(
        inner.get("api").expect("inner").as_deref(),
        Some("typed-key")
    );
    assert_eq!(env.get("api").expect("get").as_deref(), Some("env-key"));
    env.delete("api").expect("delete");
    assert_eq!(inner.get("api").expect("inner"), None);
    assert_eq!(env.get("api").expect("get").as_deref(), Some("env-key"));
    // Unmapped keys, or a blank variable, fall through to the store.
    inner.set("other", "x").expect("set");
    assert_eq!(env.get("other").expect("get").as_deref(), Some("x"));
    assert!(!env.is_overridden("other"));
    let blank = EnvOverride::new(inner.clone())
        .with_var("other", "EMPTY_VAR")
        .with_lookup(|n| (n == "EMPTY_VAR").then(|| "   ".to_string()));
    assert_eq!(blank.get("other").expect("get").as_deref(), Some("x"));
    assert!(!blank.is_overridden("other"));
    assert!(env.describe().contains("environment"));
}

// ------------------------------------------------------------------ Secret Service

#[cfg(unix)]
mod secret_service {
    use super::*;
    use rusty_gui::platform::dbus::fake::{FakeBus, FakeReply};
    use rusty_gui::platform::dbus::{Connection, Message, Value};
    use rusty_gui::platform::keystore::SecretServiceStore;
    use std::collections::HashMap;
    use std::sync::Mutex;

    const COLLECTION: &str = "/org/freedesktop/secrets/collection/login";

    type StoredItem = (HashMap<String, String>, Vec<u8>);

    #[derive(Default)]
    struct Service {
        items: Mutex<HashMap<String, StoredItem>>,
        locked: Mutex<bool>,
        prompt_dismissed: bool,
        /// The person answers a prompt once this many stores found the keyring locked.
        prompt_after: usize,
        /// Searches that still answer `IsLocked`, as after the keyring locks again.
        locked_searches: Mutex<u32>,
        /// The keyring has no collection until a prompt made one.
        bare: Mutex<bool>,
    }

    fn attrs_of(v: &Value) -> HashMap<String, String> {
        v.as_dict()
            .map(|d| {
                d.iter()
                    .filter_map(|(k, v)| Some((k.as_str()?.to_string(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A tiny in-memory org.freedesktop.secrets.
    fn install(bus: &Arc<FakeBus>, svc: Arc<Service>) {
        let bus2 = bus.clone();
        bus.set_handler(move |m: &Message| {
            let member = m.member.as_deref().unwrap_or_default();
            let iface = m.interface.as_deref().unwrap_or_default();
            let path = m.path.as_deref().unwrap_or_default();
            match (iface, member) {
                ("org.freedesktop.Secret.Service", "OpenSession") => FakeReply::Return(vec![
                    Value::variant(Value::str("")),
                    Value::path("/org/freedesktop/secrets/session/s1"),
                ]),
                ("org.freedesktop.Secret.Service", "ReadAlias") => {
                    let bare = *svc.bare.lock().expect("lock");
                    let path = if bare { "/" } else { COLLECTION };
                    FakeReply::Return(vec![Value::path(path)])
                }
                ("org.freedesktop.Secret.Service", "CreateCollection") => {
                    assert_eq!(m.body[1].as_str(), Some("default"));
                    FakeReply::Return(vec![
                        Value::path("/"),
                        Value::path("/org/freedesktop/secrets/prompt/p1"),
                    ])
                }
                ("org.freedesktop.Secret.Service", "Unlock") => {
                    // The collection unlocks when the prompt completes (see `Prompt`).
                    let prompt = if *svc.locked.lock().expect("lock") {
                        "/org/freedesktop/secrets/prompt/p1"
                    } else {
                        "/"
                    };
                    FakeReply::Return(vec![Value::array("o", vec![]), Value::path(prompt)])
                }
                ("org.freedesktop.Secret.Prompt", "Prompt") => {
                    let bus3 = bus2.clone();
                    let svc = svc.clone();
                    let dismissed = svc.prompt_dismissed;
                    let made = std::mem::take(&mut *svc.bare.lock().expect("lock"));
                    let result = if made {
                        Value::path(COLLECTION)
                    } else {
                        Value::array("o", vec![])
                    };
                    std::thread::spawn(move || {
                        let waiting = || {
                            let all = bus3.received();
                            let looked = all.iter().filter(|m| {
                                m.body.get(1).and_then(Value::as_str) == Some("Locked")
                            });
                            looked.count()
                        };
                        while waiting() < svc.prompt_after {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        if !dismissed {
                            *svc.locked.lock().expect("lock") = false;
                        }
                        bus3.emit(
                            Message::signal(
                                "/org/freedesktop/secrets/prompt/p1",
                                "org.freedesktop.Secret.Prompt",
                                "Completed",
                            )
                            .with_body(vec![Value::Bool(dismissed), Value::variant(result)]),
                        );
                    });
                    FakeReply::Return(vec![])
                }
                ("org.freedesktop.DBus.Properties", "Get") => {
                    let prop = m.body.get(1).and_then(Value::as_str).unwrap_or_default();
                    if prop == "Locked" && path == COLLECTION {
                        FakeReply::Return(vec![Value::variant(Value::Bool(
                            *svc.locked.lock().expect("lock"),
                        ))])
                    } else {
                        FakeReply::Error(
                            "org.freedesktop.DBus.Error.UnknownProperty".into(),
                            prop.into(),
                        )
                    }
                }
                ("org.freedesktop.Secret.Collection", "SearchItems") => {
                    let mut locked = svc.locked_searches.lock().expect("lock");
                    if *locked > 0 {
                        *locked -= 1;
                        return FakeReply::Error(
                            "org.freedesktop.Secret.Error.IsLocked".into(),
                            "locked".into(),
                        );
                    }
                    let want = attrs_of(&m.body[0]);
                    let items = svc.items.lock().expect("lock");
                    let hits: Vec<Value> = items
                        .iter()
                        .filter(|(_, (attrs, _))| want.iter().all(|(k, v)| attrs.get(k) == Some(v)))
                        .map(|(p, _)| Value::path(p.clone()))
                        .collect();
                    FakeReply::Return(vec![Value::array("o", hits)])
                }
                ("org.freedesktop.Secret.Collection", "CreateItem") => {
                    let props = &m.body[0];
                    let attrs = props
                        .get("org.freedesktop.Secret.Item.Attributes")
                        .map(attrs_of)
                        .unwrap_or_default();
                    let secret = m.body[1].as_struct().expect("secret struct");
                    assert_eq!(
                        secret[0].as_str(),
                        Some("/org/freedesktop/secrets/session/s1")
                    );
                    assert_eq!(secret[3].as_str(), Some("text/plain"));
                    let value = secret[2].as_bytes().expect("bytes");
                    let mut items = svc.items.lock().expect("lock");
                    let existing = items
                        .iter()
                        .find(|(_, (a, _))| *a == attrs)
                        .map(|(p, _)| p.clone());
                    let path =
                        existing.unwrap_or_else(|| format!("{COLLECTION}/{}", items.len() + 1));
                    items.insert(path.clone(), (attrs, value));
                    FakeReply::Return(vec![Value::path(path), Value::path("/")])
                }
                ("org.freedesktop.Secret.Item", "GetSecret") => {
                    let items = svc.items.lock().expect("lock");
                    match items.get(path) {
                        Some((_, value)) => FakeReply::Return(vec![Value::Struct(vec![
                            Value::path("/org/freedesktop/secrets/session/s1"),
                            Value::byte_array(&[]),
                            Value::byte_array(value),
                            Value::str("text/plain"),
                        ])]),
                        None => FakeReply::Error(
                            "org.freedesktop.Secret.Error.NoSuchObject".into(),
                            "gone".into(),
                        ),
                    }
                }
                ("org.freedesktop.Secret.Item", "Delete") => {
                    svc.items.lock().expect("lock").remove(path);
                    FakeReply::Return(vec![Value::path("/")])
                }
                _ => FakeReply::Error(
                    "org.freedesktop.DBus.Error.UnknownMethod".into(),
                    format!("{iface}.{member}"),
                ),
            }
        });
    }

    fn store_for(bus: &FakeBus) -> SecretServiceStore {
        let address = bus.address();
        SecretServiceStore::with_connector(
            "rusty-gui-test",
            Arc::new(move || Connection::connect_address(&address)),
        )
    }

    #[test]
    fn secret_service_round_trip() {
        let bus = Arc::new(FakeBus::start().expect("bus"));
        let svc = Arc::new(Service::default());
        install(&bus, svc.clone());
        let store = store_for(&bus);
        exercise(&store);
        // Items are filed under the service and account attributes.
        store.set("token", "abc").expect("set");
        let items = svc.items.lock().expect("lock");
        let (attrs, value) = items
            .values()
            .find(|(a, _)| a.get("account").map(String::as_str) == Some("token"))
            .expect("the token item");
        assert_eq!(
            attrs.get("service").map(String::as_str),
            Some("rusty-gui-test")
        );
        assert_eq!(attrs.get("account").map(String::as_str), Some("token"));
        assert_eq!(value, b"abc");
    }

    #[test]
    fn a_locked_collection_is_unlocked_through_its_prompt() {
        let bus = Arc::new(FakeBus::start().expect("bus"));
        let svc = Arc::new(Service::default());
        *svc.locked.lock().expect("lock") = true;
        install(&bus, svc.clone());
        let store = store_for(&bus);
        store.set("k", "v").expect("set after unlock");
        assert!(!*svc.locked.lock().expect("lock"));
        assert_eq!(store.get("k").expect("get").as_deref(), Some("v"));
    }

    #[test]
    fn a_keyring_without_a_collection_gets_one_with_the_first_secret() {
        let bus = Arc::new(FakeBus::start().expect("bus"));
        let svc = Arc::new(Service::default());
        *svc.bare.lock().expect("lock") = true;
        install(&bus, svc);
        // A store with another place to fall back to is told.
        assert!(matches!(
            store_for(&bus).get("k"),
            Err(KeyStoreError::Unavailable(_))
        ));
        let store = store_for(&bus).creating_collection();
        store.probe().expect("the keyring is there");
        assert_eq!(store.get("k").expect("empty"), None);
        store.delete("k").expect("nothing to delete");
        let asked = |m: &Message| m.member.as_deref() == Some("CreateCollection");
        assert!(!bus.received().iter().any(asked), "only a secret asks");
        store.set("k", "v").expect("set");
        assert_eq!(store.get("k").expect("get").as_deref(), Some("v"));
    }

    #[test]
    fn a_dismissed_unlock_prompt_is_denied() {
        let bus = Arc::new(FakeBus::start().expect("bus"));
        let svc = Arc::new(Service {
            prompt_dismissed: true,
            ..Service::default()
        });
        *svc.locked.lock().expect("lock") = true;
        install(&bus, svc);
        let store = store_for(&bus);
        assert!(matches!(store.get("k"), Err(KeyStoreError::Denied(_))));
    }

    #[test]
    fn one_answer_counts_for_every_store_that_waits() {
        // Programs read several secrets when they start, each through a store of its own.
        for prompt_dismissed in [true, false] {
            let bus = Arc::new(FakeBus::start().expect("bus"));
            let svc = Arc::new(Service {
                prompt_dismissed,
                prompt_after: 4,
                ..Service::default()
            });
            *svc.locked.lock().expect("lock") = true;
            install(&bus, svc);
            let first = store_for(&bus);
            let others: Vec<_> = (0..3)
                .map(|_| store_for(&bus).asking_with(&first))
                .collect();
            let refused = std::thread::scope(|scope| {
                let all = others.iter().chain([&first]);
                let asked: Vec<_> = all.map(|s| scope.spawn(|| s.get("k").is_err())).collect();
                asked
                    .into_iter()
                    .map(|t| t.join().expect("read"))
                    .filter(|refused| *refused)
                    .count()
            });
            assert_eq!(refused, if prompt_dismissed { 4 } else { 0 });
            let prompts = bus.received();
            let prompts = prompts
                .iter()
                .filter(|m| m.member.as_deref() == Some("Prompt"));
            assert_eq!(prompts.count(), 1);
        }
    }

    #[test]
    fn a_session_that_locked_again_is_reopened() {
        let bus = Arc::new(FakeBus::start().expect("bus"));
        let svc = Arc::new(Service::default());
        install(&bus, svc.clone());
        let store = store_for(&bus);
        store.set("k", "v").expect("set");
        *svc.locked_searches.lock().expect("lock") = 1;
        assert_eq!(store.get("k").expect("get").as_deref(), Some("v"));
    }

    #[test]
    fn no_secret_service_is_unavailable() {
        let bus = Arc::new(FakeBus::start().expect("bus")); // answers ServiceUnknown
        let store = store_for(&bus);
        assert!(matches!(store.get("k"), Err(KeyStoreError::Unavailable(_))));
        let dead = SecretServiceStore::with_connector(
            "x",
            Arc::new(|| Connection::connect_address("unix:path=/nonexistent/bus")),
        );
        assert!(matches!(dead.get("k"), Err(KeyStoreError::Unavailable(_))));
    }
}

#[test]
fn an_empty_key_file_with_no_data_is_replaced() {
    let dir = scratch("empty-key");
    let key = dir.join("k.key");
    std::fs::write(&key, "").expect("write");
    let store = EncryptedFileStore::with_key_file(dir.join("k.store"), &key);
    assert_eq!(store.get("a").expect("get"), None);
    store.set("a", "one").expect("set");
    assert_eq!(store.get("a").expect("get").as_deref(), Some("one"));
    assert_eq!(
        std::fs::read_dir(&dir).expect("dir").count(),
        2,
        "no temp file"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ live OS stores

/// Items of an earlier build: each with whether this build may read it.
#[derive(Default)]
struct Earlier(Mutex<Vec<(EarlierItem, String, bool)>>);

impl Earlier {
    fn with(rows: &[(&str, &str, &str, bool)]) -> Arc<Self> {
        let rows = rows.iter().map(|(service, key, value, open)| {
            let (service, key) = (service.to_string(), key.to_string());
            (EarlierItem { service, key }, value.to_string(), *open)
        });
        Arc::new(Self(Mutex::new(rows.collect())))
    }
    fn left(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl EarlierItems for Earlier {
    fn list(&self) -> Result<Vec<EarlierItem>, KeyStoreError> {
        Ok(self.0.lock().unwrap().iter().map(|r| r.0.clone()).collect())
    }
    fn read(&self, item: &EarlierItem) -> Result<Option<String>, KeyStoreError> {
        match self.0.lock().unwrap().iter().find(|r| r.0 == *item) {
            Some((_, value, true)) => Ok(Some(value.clone())),
            Some(_) => Err(KeyStoreError::NeedsPermission),
            None => Ok(None),
        }
    }
    fn allow(&self, items: &[EarlierItem], password: &str) -> Result<(), KeyStoreError> {
        if password != "right" {
            return Err(KeyStoreError::Denied("wrong".into()));
        }
        for row in self.0.lock().unwrap().iter_mut() {
            row.2 |= items.contains(&row.0);
        }
        Ok(())
    }
    fn remove(&self, item: &EarlierItem) -> Result<(), KeyStoreError> {
        self.0.lock().unwrap().retain(|r| r.0 != *item);
        Ok(())
    }
}

/// Holds the key like the login Keychain: an existing one stays, and it can refuse.
#[derive(Default)]
struct Holder {
    keys: MemoryKeyStore,
    refuses: AtomicBool,
    asked: AtomicUsize,
}

impl KeyStore for Holder {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.refuses.load(Ordering::SeqCst) {
            return Err(KeyStoreError::Denied("dismissed".into()));
        }
        self.keys.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        match self.keys.get(key)? {
            Some(_) => Ok(()),
            None => self.keys.set(key, value),
        }
    }
    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        self.keys.delete(key)
    }
    fn describe(&self) -> String {
        "a test".into()
    }
}

#[test]
fn app_secrets_hold_what_any_store_holds_and_keep_services_apart() {
    let dir = scratch("app").join("secrets");
    let app = AppSecrets::with_parts(&dir, Arc::<Holder>::default(), Arc::<Earlier>::default());
    exercise(app.store("mail").as_ref());
    app.store("mail").set("same", "of mail").unwrap();
    app.store("vault").set("same", "of the vault").unwrap();
    let read = |service: &str| app.store(service).get("same").unwrap().unwrap();
    assert_eq!(
        (&*read("mail"), &*read("vault")),
        ("of mail", "of the vault")
    );
    let folder = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "one key");
    for file in std::fs::read_dir(folder.path()).unwrap() {
        let path = file.unwrap().path();
        assert_eq!(path.extension().unwrap(), "secret", "no scratch file stays");
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"of mail" || w == b"of the "));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| p.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&path), mode(&dir)), (0o600, 0o700));
        }
    }
}

#[test]
fn the_next_build_reads_everything_with_the_same_key() {
    let dir = scratch("app-next");
    let holder = Arc::<Holder>::default();
    let build = || AppSecrets::with_parts(&dir, holder.clone(), Arc::<Earlier>::default());
    build().store("mail").set("a", "one").unwrap();
    let next = build().store("mail");
    assert_eq!(next.get("a").unwrap().as_deref(), Some("one"));
    // Two builds that start on an empty Keychain at once agree on one key.
    let (first, second) = (build(), build());
    first.store("mail").set("b", "two").unwrap();
    second.store("mail").set("c", "three").unwrap();
    assert_eq!(
        second.store("mail").get("b").unwrap().as_deref(),
        Some("two")
    );
}

#[test]
fn one_password_brings_over_every_earlier_item() {
    let dir = scratch("app-earlier");
    let earlier = Earlier::with(&[
        ("mail", "a", "one", false),
        ("vault", "b", "two", false),
        ("cli", "c", "three", true),
    ]);
    let app = AppSecrets::with_parts(&dir, Arc::<Holder>::default(), earlier.clone());
    let mail = app.store("mail");
    assert!(matches!(mail.get("a"), Err(KeyStoreError::NeedsPermission)));
    let first = app.move_earlier(None).unwrap();
    assert_eq!((first.moved.len(), first.left.len()), (1, 2));
    assert!(matches!(
        app.move_earlier(Some("wrong")),
        Err(KeyStoreError::Denied(_))
    ));
    assert_eq!(
        app.waiting().unwrap().len(),
        2,
        "a wrong password loses nothing"
    );
    let all = app.move_earlier(Some("right")).unwrap();
    assert_eq!((all.moved.len(), all.left.len()), (2, 0));
    assert!(app.waiting().unwrap().is_empty());
    assert_eq!(earlier.left(), 3, "copied, not taken");
    assert_eq!(mail.get("a").unwrap().as_deref(), Some("one"));
    // Saving or deleting retires the original, so nothing old can come back.
    mail.set("a", "newer").unwrap();
    app.store("vault").delete("b").unwrap();
    assert_eq!(earlier.left(), 1);
    assert_eq!(mail.get("a").unwrap().as_deref(), Some("newer"));
    assert_eq!(app.store("vault").get("b").unwrap(), None);
}

#[test]
fn an_earlier_item_never_replaces_a_newer_secret() {
    let earlier = Earlier::with(&[("mail", "a", "old", false)]);
    let app = AppSecrets::with_parts(scratch("app-newer"), Arc::<Holder>::default(), earlier);
    // The person typed the password again instead of allowing the old item.
    app.store("mail").set("a", "new").unwrap();
    app.move_earlier(Some("right")).unwrap();
    assert_eq!(app.store("mail").get("a").unwrap().as_deref(), Some("new"));
}

#[test]
fn a_refused_key_is_not_asked_for_again_until_the_person_tries_again() {
    let holder = Arc::<Holder>::default();
    let app = AppSecrets::with_parts(scratch("app-no"), holder.clone(), Arc::<Earlier>::default());
    holder.refuses.store(true, Ordering::SeqCst);
    let mail = app.store("mail");
    for _ in 0..5 {
        assert!(matches!(mail.set("a", "x"), Err(KeyStoreError::Denied(_))));
    }
    assert_eq!(
        holder.asked.load(Ordering::SeqCst),
        1,
        "one question, not five"
    );
    holder.refuses.store(false, Ordering::SeqCst);
    assert!(mail.set("a", "x").is_err(), "only the person can ask again");
    app.try_again();
    mail.set("a", "x").unwrap();
    assert_eq!(mail.get("a").unwrap().as_deref(), Some("x"));
}

#[test]
fn a_lost_key_is_reported_and_the_secret_can_be_entered_again() {
    let dir = scratch("app-lost");
    let open = |holder: Arc<Holder>| {
        AppSecrets::with_parts(&dir, holder, Arc::<Earlier>::default()).store("mail")
    };
    open(Arc::default()).set("a", "one").unwrap();
    let reset = open(Arc::default());
    assert!(matches!(reset.get("a"), Err(KeyStoreError::Corrupt(_))));
    reset.set("a", "again").unwrap();
    assert_eq!(reset.get("a").unwrap().as_deref(), Some("again"));
}

/// The login Keychain can be missing for a while: another one is the default, or it was reset and
/// is put back. The security tool answers "not found" in each case.
#[test]
fn a_second_key_never_costs_what_the_first_one_sealed() {
    let dir = scratch("app-second-key");
    let first = Arc::<Holder>::default();
    let open = |holder: &Arc<Holder>| {
        AppSecrets::with_parts(&dir, holder.clone(), Arc::<Earlier>::default()).store("mail")
    };
    open(&first).set("a", "one").unwrap();
    open(&first).set("b", "two").unwrap();
    let second = Arc::<Holder>::default();
    let away = open(&second);
    away.set("a", "while away").unwrap();
    assert_eq!(away.get("a").unwrap().as_deref(), Some("while away"));
    assert!(
        matches!(away.get("b"), Err(KeyStoreError::Corrupt(_))),
        "unreadable is not the same as never saved"
    );
    let back = open(&first);
    assert_eq!(back.get("a").unwrap().as_deref(), Some("one"));
    assert_eq!(back.get("b").unwrap().as_deref(), Some("two"));
    // Deleting leaves no copy under any key.
    back.delete("a").unwrap();
    assert_eq!(back.get("a").unwrap(), None);
    assert_eq!(open(&second).get("a").unwrap(), None);
}

#[test]
fn the_original_still_helps_when_the_key_is_lost() {
    let dir = scratch("app-lost-original");
    let earlier = Earlier::with(&[("mail", "a", "one", true)]);
    let open = || AppSecrets::with_parts(&dir, Arc::<Holder>::default(), earlier.clone());
    assert_eq!(open().move_earlier(None).unwrap().moved.len(), 1);
    let reset = open();
    assert_eq!(
        reset.store("mail").get("a").unwrap().as_deref(),
        Some("one")
    );
}

#[test]
fn a_file_in_the_place_of_another_is_refused() {
    let dir = scratch("app-swap");
    let app = AppSecrets::with_parts(&dir, Arc::<Holder>::default(), Arc::<Earlier>::default());
    let files = || {
        let mut found = Vec::new();
        let mut folders = vec![dir.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        found
    };
    app.store("mail").set("a", "of mail").unwrap();
    let mail = files().pop().unwrap();
    app.store("vault").set("a", "of the vault").unwrap();
    let vault = files().into_iter().find(|p| *p != mail).unwrap();
    std::fs::copy(&mail, &vault).unwrap();
    let read = app.store("vault").get("a");
    assert!(matches!(read, Err(KeyStoreError::Corrupt(_))), "{read:?}");
}

/// An update that is taken back lets the earlier build save again. The next update has to notice.
#[test]
fn what_an_earlier_build_saved_after_the_copy_counts() {
    struct Dated(Arc<Earlier>, Mutex<std::time::SystemTime>);
    impl EarlierItems for Dated {
        fn list(&self) -> Result<Vec<EarlierItem>, KeyStoreError> {
            self.0.list()
        }
        fn read(&self, item: &EarlierItem) -> Result<Option<String>, KeyStoreError> {
            self.0.read(item)
        }
        fn saved_at(&self, _: &EarlierItem) -> Option<std::time::SystemTime> {
            Some(*self.1.lock().unwrap())
        }
        fn allow(&self, items: &[EarlierItem], password: &str) -> Result<(), KeyStoreError> {
            self.0.allow(items, password)
        }
        fn remove(&self, item: &EarlierItem) -> Result<(), KeyStoreError> {
            self.0.remove(item)
        }
    }
    let hour = std::time::Duration::from_secs(3600);
    let now = std::time::SystemTime::now();
    let earlier = Earlier::with(&[("mail", "a", "old", true)]);
    let dated = Arc::new(Dated(earlier.clone(), Mutex::new(now - hour)));
    let app = AppSecrets::with_parts(scratch("app-back"), Arc::<Holder>::default(), dated.clone());
    let mail = app.store("mail");
    assert_eq!(mail.get("a").unwrap().as_deref(), Some("old"));
    assert!(app.waiting().unwrap().is_empty());
    {
        let mut rows = earlier.0.lock().unwrap();
        (rows[0].1, rows[0].2) = ("newest".into(), false);
        *dated.1.lock().unwrap() = now + hour;
    }
    assert!(matches!(mail.get("a"), Err(KeyStoreError::NeedsPermission)));
    assert_eq!(app.waiting().unwrap().len(), 1);
    assert_eq!(app.move_earlier(Some("right")).unwrap().moved.len(), 1);
    *dated.1.lock().unwrap() = now;
    assert_eq!(mail.get("a").unwrap().as_deref(), Some("newest"));
    assert!(app.waiting().unwrap().is_empty());
}

/// Answers a read slowly enough for a sign-out on another thread to overtake it.
struct Slow {
    items: Arc<Earlier>,
    reading: AtomicBool,
    gone: AtomicBool,
}

impl EarlierItems for Slow {
    fn list(&self) -> Result<Vec<EarlierItem>, KeyStoreError> {
        self.items.list()
    }
    fn read(&self, item: &EarlierItem) -> Result<Option<String>, KeyStoreError> {
        let value = self.items.read(item);
        self.reading.store(true, Ordering::SeqCst);
        for _ in 0..60 {
            if self.gone.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        value
    }
    fn allow(&self, items: &[EarlierItem], password: &str) -> Result<(), KeyStoreError> {
        self.items.allow(items, password)
    }
    fn remove(&self, item: &EarlierItem) -> Result<(), KeyStoreError> {
        self.items.remove(item)
    }
}

#[test]
fn a_secret_deleted_while_it_is_copied_does_not_come_back() {
    let slow = Arc::new(Slow {
        items: Earlier::with(&[("mail", "a", "one", true)]),
        reading: AtomicBool::new(false),
        gone: AtomicBool::new(false),
    });
    let app = AppSecrets::with_parts(scratch("app-race"), Arc::<Holder>::default(), slow.clone());
    let reader = app.store("mail");
    let reading = std::thread::spawn(move || reader.get("a").map(|_| ()));
    while !slow.reading.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    app.store("mail").delete("a").unwrap();
    slow.gone.store(true, Ordering::SeqCst);
    reading.join().unwrap().unwrap();
    assert_eq!(app.store("mail").get("a").unwrap(), None);
}

/// Touches the real OS credential store with a throw-away service name and removes
/// everything it created. Windows asks nobody for it, so there it always runs. Elsewhere run it by
/// hand: `cargo test --test keystore -- --ignored`.
#[test]
#[cfg_attr(not(windows), ignore = "touches the real OS credential store")]
fn live_os_keystore_round_trip() {
    use rusty_gui::platform::keystore::os_keystore;
    let service = format!("rusty-gui-test-{}", std::process::id());
    let store = match os_keystore(&service) {
        Ok(s) => s,
        Err(e) => {
            if cfg!(windows) {
                panic!("Windows always has one: {e}");
            }
            eprintln!("no OS keystore here: {e}");
            return;
        }
    };
    struct Cleanup<'a>(&'a dyn KeyStore);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            for k in ["live-a", "live-b"] {
                let _ = self.0.delete(k);
            }
        }
    }
    let _cleanup = Cleanup(&*store);
    println!("using: {}", store.describe());
    exercise_live(&*store);
}

fn exercise_live(store: &dyn KeyStore) {
    assert_eq!(store.get("live-a").expect("get"), None);
    store.set("live-a", "first ✓").expect("set");
    assert_eq!(
        store.get("live-a").expect("get").as_deref(),
        Some("first ✓")
    );
    store.set("live-a", "second").expect("overwrite");
    assert_eq!(store.get("live-a").expect("get").as_deref(), Some("second"));
    store.set("live-b", "").expect("empty");
    assert_eq!(store.get("live-b").expect("get").as_deref(), Some(""));
    store.delete("live-a").expect("delete");
    store.delete("live-a").expect("delete twice");
    store.delete("live-b").expect("delete b");
    assert_eq!(store.get("live-a").expect("get"), None);
}

/// Windows takes 2560 bytes in one entry, and sign-ins of large services are longer.
#[cfg(windows)]
#[test]
fn a_long_secret_is_kept_in_several_entries_of_windows() {
    use rusty_gui::platform::keystore::os_keystore;
    let service = format!("rusty-gui-test-long-{}", std::process::id());
    let store = os_keystore(&service).expect("store");
    // How many entries the person sees under this name in the Credential Manager.
    let entries = || {
        let out = std::process::Command::new("cmdkey.exe")
            .arg("/list")
            .output();
        let text = String::from_utf8_lossy(&out.expect("cmdkey").stdout).into_owned();
        text.matches(&format!("{service}/token")).count()
    };
    // Bytes count, not letters, and a letter of two bytes lies across the end of the first part.
    let whole = "ü".repeat(1280);
    let long = format!("x{}", "ü".repeat(8_000));
    let longest = "k".repeat(256_000);
    let mut seen = Vec::new();
    for value in [&whole, &long, &longest, &whole, &long] {
        let saved = store.set("token", value);
        // As the next start of the program.
        let back = os_keystore(&service).expect("store").get("token");
        seen.push((
            saved,
            back.is_ok_and(|b| b.as_ref() == Some(value)),
            entries(),
        ));
    }
    let refused = store.set("token", &format!("{longest}k"));
    let kept = store.get("token");
    let deleted = store.delete("token");
    let left = entries();
    for (at, (saved, same, _)) in seen.iter().enumerate() {
        assert!(saved.is_ok(), "{at}: {saved:?}");
        assert!(same, "{at} came back changed");
    }
    let counts: Vec<usize> = seen.iter().map(|(_, _, entries)| *entries).collect();
    assert_eq!(counts, [1, 1 + 7, 1 + 100, 1, 1 + 7]);
    assert!(refused.is_err(), "more than 100 parts");
    assert!(kept.expect("get") == Some(long), "the old one stays");
    deleted.expect("delete");
    assert_eq!(left, 0);
    assert_eq!(store.get("token").expect("get"), None);
}
