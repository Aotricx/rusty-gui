//! AES-256-GCM encrypted file store.

use super::{KeyStore, KeyStoreError, check_key};
use crate::crypto::{
    Aes256Gcm, CryptoError, GCM_NONCE_LEN, OsRandom, SecureRandom, hex_decode, hex_encode,
};
use crate::ipc::json::{JsonValue, parse_json, to_json_string};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8; 4] = b"RGKS";
const VERSION: u8 = 1;
const HEADER: usize = 5;

enum KeySource {
    Fixed([u8; 32]),
    Store(std::sync::Arc<dyn KeyStore>, String),
    File(PathBuf),
}

/// Secrets in one AES-256-GCM encrypted file.
///
/// Layout: `"RGKS"`, version byte, 12-byte random nonce, then `ciphertext || tag` of a JSON
/// object of every secret (names included); the header is authenticated as AAD and every
/// write uses a fresh nonce and replaces the file atomically (`0600` on Unix).
///
/// Where the 32-byte key lives is the weak point, so choose deliberately:
/// [`with_store_key`](Self::with_store_key) keeps it in another [`KeyStore`] (the OS store),
/// [`with_key_file`](Self::with_key_file) in a `0600` file next to the data, and
/// [`with_key`](Self::with_key) is caller-managed. A missing key for existing data is an
/// error, never a silently regenerated key. Writes within one process are serialised;
/// concurrent processes get last-writer-wins.
pub struct EncryptedFileStore {
    path: PathBuf,
    source: KeySource,
    lock: Mutex<()>,
}

static TMP: AtomicU64 = AtomicU64::new(0);

fn random32() -> Result<[u8; 32], KeyStoreError> {
    OsRandom
        .bytes::<32>()
        .map_err(|e| KeyStoreError::Unavailable(e.to_string()))
}

pub(super) fn wipe(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        // SAFETY: valid exclusive reference; volatile so the store is not elided.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
}

fn parse_key_hex(text: &str, what: &str) -> Result<[u8; 32], KeyStoreError> {
    let bytes = hex_decode(text.trim())
        .map_err(|_| KeyStoreError::Corrupt(format!("{what} is not valid hex")))?;
    <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| KeyStoreError::Corrupt(format!("{what} is not 32 bytes")))
}

fn write_private(path: &Path, bytes: &[u8], create_new: bool) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if create_new {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Publishes a fresh key at `path` only once it is complete on disk. A key another thread or
/// process published first wins.
fn create_key(path: &Path) -> Result<[u8; 32], KeyStoreError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let key = random32()?;
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        TMP.fetch_add(1, Ordering::Relaxed)
    ));
    write_private(&temp, hex_encode(&key).as_bytes(), true)?;
    // Linking never replaces an existing file; renaming is for file systems without links.
    let published = std::fs::hard_link(&temp, path).or_else(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => Err(e),
        _ => std::fs::rename(&temp, path),
    });
    let _ = std::fs::remove_file(&temp);
    match published {
        Ok(()) => Ok(key),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            parse_key_hex(&std::fs::read_to_string(path)?, "the key file")
        }
        Err(e) => Err(e.into()),
    }
}

impl EncryptedFileStore {
    fn new(path: impl Into<PathBuf>, source: KeySource) -> Self {
        Self {
            path: path.into(),
            source,
            lock: Mutex::new(()),
        }
    }

    /// A store at `path` with a caller-supplied 32-byte key.
    pub fn with_key(path: impl Into<PathBuf>, key: [u8; 32]) -> Self {
        Self::new(path, KeySource::Fixed(key))
    }

    /// A store at `path` whose random key is held in `store` under `key_name` (hex). The
    /// key is created in `store` on the first write; if `store` fails, so does this.
    pub fn with_store_key(
        path: impl Into<PathBuf>,
        store: std::sync::Arc<dyn KeyStore>,
        key_name: &str,
    ) -> Self {
        Self::new(path, KeySource::Store(store, key_name.to_string()))
    }

    /// A store at `path` whose random key lives in the `0600` file `key_path` (hex).
    pub fn with_key_file(path: impl Into<PathBuf>, key_path: impl Into<PathBuf>) -> Self {
        Self::new(path, KeySource::File(key_path.into()))
    }

    fn key(&self, create: bool) -> Result<Option<[u8; 32]>, KeyStoreError> {
        match &self.source {
            KeySource::Fixed(k) => Ok(Some(*k)),
            KeySource::Store(store, name) => match store.get(name)? {
                Some(hex) => parse_key_hex(&hex, "the stored encryption key").map(Some),
                None if create => {
                    let key = random32()?;
                    store.set(name, &hex_encode(&key))?;
                    Ok(Some(key))
                }
                None => Ok(None),
            },
            KeySource::File(path) => match std::fs::read_to_string(path) {
                // A crash can leave the first key empty; with no data yet nothing is lost.
                Ok(text) if text.trim().is_empty() && !self.path.exists() => {
                    if !create {
                        return Ok(None);
                    }
                    std::fs::remove_file(path)?;
                    create_key(path).map(Some)
                }
                Ok(text) => parse_key_hex(&text, "the key file").map(Some),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if !create {
                        return Ok(None);
                    }
                    create_key(path).map(Some)
                }
                Err(e) => Err(e.into()),
            },
        }
    }

    fn load(&self) -> Result<BTreeMap<String, String>, KeyStoreError> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(e) => return Err(e.into()),
        };
        if raw.len() < HEADER + GCM_NONCE_LEN + 16 || &raw[..4] != MAGIC || raw[4] != VERSION {
            return Err(KeyStoreError::Corrupt("not a credential file".into()));
        }
        let Some(mut key) = self.key(false)? else {
            return Err(KeyStoreError::Corrupt(
                "the encryption key for this file is missing".into(),
            ));
        };
        let mut nonce = [0u8; GCM_NONCE_LEN];
        nonce.copy_from_slice(&raw[HEADER..HEADER + GCM_NONCE_LEN]);
        let opened =
            Aes256Gcm::new(&key).open(&nonce, &raw[..HEADER], &raw[HEADER + GCM_NONCE_LEN..]);
        wipe(&mut key);
        let plain = opened.map_err(|e| match e {
            CryptoError::AuthenticationFailed => {
                KeyStoreError::Corrupt("wrong key or the file was modified".into())
            }
            other => KeyStoreError::Corrupt(other.to_string()),
        })?;
        let text = std::str::from_utf8(&plain)
            .map_err(|_| KeyStoreError::Corrupt("contents are not UTF-8".into()))?;
        let JsonValue::Object(entries) =
            parse_json(text).map_err(|e| KeyStoreError::Corrupt(e.to_string()))?
        else {
            return Err(KeyStoreError::Corrupt("contents are not an object".into()));
        };
        entries
            .into_iter()
            .map(|(k, v)| match v {
                JsonValue::String(s) => Ok((k, s)),
                _ => Err(KeyStoreError::Corrupt("a value is not a string".into())),
            })
            .collect()
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<(), KeyStoreError> {
        let Some(mut key) = self.key(true)? else {
            return Err(KeyStoreError::Unavailable("no encryption key".into()));
        };
        let object = JsonValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), JsonValue::String(v.clone())))
                .collect(),
        );
        let mut plain = to_json_string(&object).into_bytes();
        let nonce = OsRandom
            .bytes::<GCM_NONCE_LEN>()
            .map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
        let mut header = Vec::with_capacity(HEADER + GCM_NONCE_LEN);
        header.extend_from_slice(MAGIC);
        header.push(VERSION);
        let sealed = Aes256Gcm::new(&key).seal(&nonce, &header, &plain);
        wipe(&mut key);
        wipe(&mut plain);
        let sealed = sealed.map_err(|e| KeyStoreError::Backend(e.to_string()))?;
        header.extend_from_slice(&nonce);
        header.extend_from_slice(&sealed);

        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = self.path.with_file_name(format!(
            ".{name}.tmp{}-{}",
            std::process::id(),
            TMP.fetch_add(1, Ordering::Relaxed)
        ));
        let result =
            write_private(&tmp, &header, true).and_then(|()| std::fs::rename(&tmp, &self.path));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(Into::into)
    }

    /// Makes `value` the only secret in the file, whatever the file held before.
    pub(super) fn replace(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        let _g = self.guard();
        self.save(&BTreeMap::from([(key.to_string(), value.to_string())]))
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl KeyStore for EncryptedFileStore {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        let _g = self.guard();
        Ok(self.load()?.remove(key))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let _g = self.guard();
        let mut map = self.load()?;
        map.insert(key.to_string(), value.to_string());
        self.save(&map)
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let _g = self.guard();
        let mut map = self.load()?;
        if map.remove(key).is_some() {
            self.save(&map)?;
        }
        Ok(())
    }

    fn describe(&self) -> String {
        let key = match &self.source {
            KeySource::Fixed(_) => "a caller-supplied key",
            KeySource::Store(store, _) => {
                return format!(
                    "an encrypted file (AES-256-GCM), key held in {}",
                    store.describe()
                );
            }
            KeySource::File(_) => "a key file next to it, so only file permissions protect it",
        };
        format!("an encrypted file (AES-256-GCM) with {key}")
    }
}
