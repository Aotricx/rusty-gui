//! Credential stores: memory, encrypted file, env override, Secret Service (fake bus) and
//! the live OS keychain (ignored; run by hand).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::keystore::{
    EncryptedFileStore, EnvOverride, KeyStore, KeyStoreError, MemoryKeyStore,
};
use std::path::PathBuf;
use std::sync::Arc;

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
        /// Searches that still answer `IsLocked`, as after the keyring locks again.
        locked_searches: Mutex<u32>,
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
                    FakeReply::Return(vec![Value::path(COLLECTION)])
                }
                ("org.freedesktop.Secret.Service", "Unlock") => {
                    // The collection unlocks when the prompt completes (see `Prompt`).
                    FakeReply::Return(vec![
                        Value::array("o", vec![]),
                        Value::path("/org/freedesktop/secrets/prompt/p1"),
                    ])
                }
                ("org.freedesktop.Secret.Prompt", "Prompt") => {
                    let bus3 = bus2.clone();
                    let dismissed = svc.prompt_dismissed;
                    if !dismissed {
                        *svc.locked.lock().expect("lock") = false;
                    }
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        bus3.emit(
                            Message::signal(
                                "/org/freedesktop/secrets/prompt/p1",
                                "org.freedesktop.Secret.Prompt",
                                "Completed",
                            )
                            .with_body(vec![
                                Value::Bool(dismissed),
                                Value::variant(Value::array("o", vec![])),
                            ]),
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

/// Touches the real OS credential store with a throw-away service name and removes
/// everything it created. Run by hand: `cargo test --test keystore -- --ignored`.
#[test]
#[ignore = "touches the real OS credential store"]
fn live_os_keystore_round_trip() {
    use rusty_gui::platform::keystore::os_keystore;
    let service = format!("rusty-gui-test-{}", std::process::id());
    let store = match os_keystore(&service) {
        Ok(s) => s,
        Err(e) => {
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
