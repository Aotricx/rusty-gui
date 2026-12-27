//! Secure credential storage.
//!
//! [`KeyStore`] is a small string-keyed secret store with these backends:
//!
//! | Backend | Where the secret lives |
//! |---|---|
//! | `MacKeychain` (macOS) | Keychain generic passwords via Security.framework `SecItem*` |
//! | `WindowsCredentialStore` (Windows) | Credential Manager via `CredWriteW` / `CredReadW`; a secret beyond 2560 bytes in several entries |
//! | `SecretServiceStore` (Unix) | The freedesktop Secret Service over D-Bus (GNOME Keyring, KWallet) |
//! | [`EncryptedFileStore`] | An AES-256-GCM file; its key is held in another store (usually the OS one) or in a `0600` key file |
//! | [`AppSecrets`] | Encrypted files whose one key every build of the app can read, so an update never asks again |
//! | [`EnvOverride`] | Wraps any store; named environment variables win and are **never** written back |
//! | [`MemoryKeyStore`] | Process memory, for tests |
//!
//! [`os_keystore`] picks the OS backend; [`default_keystore`] falls back to an encrypted
//! file when the OS has none (a headless Linux box without a Secret Service).
//!
//! On macOS a Keychain item belongs to the program that saved it. An app without an Apple team
//! identifier is a new program after every update, and the system then asks for the password
//! again for each item. Ship such an app with [`AppSecrets`].
//!
//! # Threading
//!
//! **Every call may block** — the OS can show an unlock prompt, a D-Bus service can be
//! activated on demand, a disk can be slow. Call stores from a worker thread, never from
//! the UI thread (for example inside [`Task::blocking`](crate::runtime::Task)).
//!
//! # Secrets in memory
//!
//! Values are returned as ordinary `String`s and are not zeroed after use; the encryption
//! key of [`EncryptedFileStore`] is wiped on drop of its temporary copies, best effort.

mod app;
mod file;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod parts;
#[cfg(unix)]
mod secret_service;
#[cfg(target_os = "macos")]
mod security_tool;
#[cfg(windows)]
mod windows;

pub use app::{AppSecrets, EarlierItem, EarlierItems, Moved, WRONG_PASSWORD};
pub use file::EncryptedFileStore;
#[cfg(unix)]
pub use secret_service::SecretServiceStore;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Why a credential operation failed. Variants never carry secret values.
#[derive(Debug)]
pub enum KeyStoreError {
    /// The key name was empty or contained a NUL byte.
    InvalidKey,
    /// There is no usable store (no Secret Service, no keychain, no session bus).
    Unavailable(String),
    /// The person or the OS refused access (cancelled unlock prompt, locked keychain).
    Denied(String),
    /// An earlier build of the app saved this secret, and the OS would have to ask the person
    /// before this build may read it. See [`AppSecrets::move_earlier`].
    NeedsPermission,
    /// Stored data failed authentication or could not be parsed.
    Corrupt(String),
    /// The store reported some other failure.
    Backend(String),
    /// A file operation failed.
    Io(io::Error),
}

impl fmt::Display for KeyStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => f.write_str("invalid credential name"),
            Self::Unavailable(why) => write!(f, "no credential store available: {why}"),
            Self::Denied(why) => write!(f, "access to the credential store was denied: {why}"),
            Self::NeedsPermission => f.write_str(
                "an earlier version of this app saved it, and reading it needs your permission",
            ),
            Self::Corrupt(why) => write!(f, "stored credentials are unreadable: {why}"),
            Self::Backend(why) => write!(f, "credential store error: {why}"),
            Self::Io(e) => write!(f, "credential file error: {e}"),
        }
    }
}

impl std::error::Error for KeyStoreError {}

impl From<io::Error> for KeyStoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// A store of named secrets. All methods may block; see the [module docs](self).
pub trait KeyStore: Send + Sync {
    /// The secret saved under `key`, `None` when there is none.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be read.
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError>;

    /// Saves (or replaces) the secret under `key`.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be written.
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError>;

    /// Removes the secret under `key`; succeeds when there was none.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be written.
    fn delete(&self, key: &str) -> Result<(), KeyStoreError>;

    /// Where secrets are kept, for a Settings screen ("your Keychain").
    fn describe(&self) -> String;
}

impl<T: KeyStore + ?Sized> KeyStore for Arc<T> {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        (**self).get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        (**self).set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        (**self).delete(key)
    }
    fn describe(&self) -> String {
        (**self).describe()
    }
}

impl<T: KeyStore + ?Sized> KeyStore for Box<T> {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        (**self).get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        (**self).set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        (**self).delete(key)
    }
    fn describe(&self) -> String {
        (**self).describe()
    }
}

pub(crate) fn check_key(key: &str) -> Result<(), KeyStoreError> {
    if key.is_empty() || key.contains('\0') {
        Err(KeyStoreError::InvalidKey)
    } else {
        Ok(())
    }
}

/// A store kept in process memory: for tests and headless fakes.
#[derive(Default)]
pub struct MemoryKeyStore {
    map: Mutex<HashMap<String, String>>,
}

impl KeyStore for MemoryKeyStore {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        Ok(self.lock().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        self.lock().insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        self.lock().remove(key);
        Ok(())
    }
    fn describe(&self) -> String {
        "memory".into()
    }
}

impl MemoryKeyStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }
}

type Lookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Wraps a store so named environment variables take precedence on reads.
///
/// The environment's value is **never persisted**: `get` does not write through, and
/// `set` / `delete` act on the wrapped store with exactly the value the caller passes.
/// Use [`EnvOverride::is_overridden`] to tell the person "set by environment" and disable
/// editing in a Settings screen.
pub struct EnvOverride<S: KeyStore> {
    inner: S,
    vars: HashMap<String, String>,
    lookup: Lookup,
}

impl<S: KeyStore> EnvOverride<S> {
    /// Wraps `inner`, reading the real process environment.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            vars: HashMap::new(),
            lookup: Arc::new(|name| std::env::var(name).ok()),
        }
    }

    /// Lets the environment variable `var` override the secret named `key`.
    #[must_use]
    pub fn with_var(mut self, key: &str, var: &str) -> Self {
        self.vars.insert(key.to_string(), var.to_string());
        self
    }

    /// Replaces how variables are read (for tests; the default is `std::env::var`).
    #[must_use]
    pub fn with_lookup(
        mut self,
        lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.lookup = Arc::new(lookup);
        self
    }

    /// The wrapped store.
    pub fn inner(&self) -> &S {
        &self.inner
    }

    fn override_for(&self, key: &str) -> Option<String> {
        let var = self.vars.get(key)?;
        let value = (self.lookup)(var)?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    }

    /// Whether the environment currently overrides `key`.
    pub fn is_overridden(&self, key: &str) -> bool {
        self.override_for(key).is_some()
    }
}

impl<S: KeyStore> KeyStore for EnvOverride<S> {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        match self.override_for(key) {
            Some(v) => Ok(Some(v)),
            None => self.inner.get(key),
        }
    }
    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        self.inner.set(key, value)
    }
    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        self.inner.delete(key)
    }
    fn describe(&self) -> String {
        format!(
            "{} (environment variables take precedence)",
            self.inner.describe()
        )
    }
}

/// The operating system's credential store for `service`: Keychain on macOS, Credential
/// Manager on Windows, the Secret Service elsewhere on Unix.
///
/// # Errors
/// [`KeyStoreError::Unavailable`] when this platform or session has none.
pub fn os_keystore(service: &str) -> Result<Box<dyn KeyStore>, KeyStoreError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacKeychain::new(service)))
    }
    #[cfg(windows)]
    {
        Ok(Box::new(windows::WindowsCredentialStore::new(service)))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let store = SecretServiceStore::new(service).creating_collection();
        store.probe()?;
        Ok(Box::new(store))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = service;
        Err(KeyStoreError::Unavailable("unsupported platform".into()))
    }
}

/// The OS store when there is one, otherwise an [`EncryptedFileStore`] in `fallback_dir`
/// whose key sits in a `0600` file beside it (weaker: anyone who can read the directory can
/// decrypt; [`describe`](KeyStore::describe) says so).
///
/// Only a missing store falls back. A dismissed unlock prompt or a slow service returns the
/// OS store, whose calls report the error, so secrets are never silently downgraded.
pub fn default_keystore(service: &str, fallback_dir: &Path) -> Box<dyn KeyStore> {
    // Not `os_keystore`: its probe fails for a refusal as well as for a missing store.
    #[cfg(all(unix, not(target_os = "macos")))]
    let os: Result<Box<dyn KeyStore>, KeyStoreError> =
        Ok(Box::new(SecretServiceStore::new(service)));
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let os = os_keystore(service);
    with_fallback(os, service, fallback_dir)
}

fn with_fallback(
    os: Result<Box<dyn KeyStore>, KeyStoreError>,
    service: &str,
    fallback_dir: &Path,
) -> Box<dyn KeyStore> {
    match os {
        Ok(store)
            if !matches!(
                store.get("rusty-gui-probe"),
                Err(KeyStoreError::Unavailable(_))
            ) =>
        {
            store
        }
        _ => {
            let file = fallback_dir.join(format!("{service}.keystore"));
            let key = fallback_dir.join(format!("{service}.keystore.key"));
            Box::new(EncryptedFileStore::with_key_file(file, key))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Refusing;

    impl KeyStore for Refusing {
        fn get(&self, _: &str) -> Result<Option<String>, KeyStoreError> {
            Err(KeyStoreError::Denied("dismissed".into()))
        }
        fn set(&self, _: &str, _: &str) -> Result<(), KeyStoreError> {
            Err(KeyStoreError::Denied("dismissed".into()))
        }
        fn delete(&self, _: &str) -> Result<(), KeyStoreError> {
            Ok(())
        }
        fn describe(&self) -> String {
            "refusing".into()
        }
    }

    #[test]
    fn a_refused_os_store_is_not_replaced_by_a_file() {
        let dir = std::env::temp_dir().join(format!("rg-refused-{}", std::process::id()));
        let store = with_fallback(Ok(Box::new(Refusing)), "svc", &dir);
        assert!(matches!(store.set("a", "b"), Err(KeyStoreError::Denied(_))));
        assert!(!dir.exists(), "no key file may be created");
    }
}
