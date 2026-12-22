//! Secrets that an app update never asks about again.

use super::file::wipe;
use super::{EncryptedFileStore, KeyStore, KeyStoreError, check_key};
use crate::crypto::{OsRandom, SecureRandom, hex_decode, hex_encode, sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

type Result<T> = std::result::Result<T, KeyStoreError>;

/// The reason in the [`KeyStoreError::Denied`] of [`EarlierItems::allow`] for a wrong password.
pub const WRONG_PASSWORD: &str = "the password is not right";
/// The account name of the app's key in the store that holds it.
const KEY_NAME: &str = "app-key";

/// The name of a secret that an earlier build saved as an item of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EarlierItem {
    /// The service it was saved for.
    pub service: String,
    /// Its key within the service.
    pub key: String,
}

/// Items that earlier builds of the app saved one by one in the OS store. No method may show
/// a prompt.
pub trait EarlierItems: Send + Sync {
    /// The names of all of them. Reads no secret.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be searched.
    fn list(&self) -> Result<Vec<EarlierItem>>;

    /// The secret of `item`, `None` when there is no such item.
    ///
    /// # Errors
    /// [`KeyStoreError::NeedsPermission`] when the OS would have to ask the person first.
    fn read(&self, item: &EarlierItem) -> Result<Option<String>>;

    /// When `item` was last saved, `None` when it is missing or the store cannot tell. An item
    /// that is newer than its copy was saved by an earlier build that came back after an update.
    fn saved_at(&self, item: &EarlierItem) -> Option<SystemTime> {
        let _ = item;
        None
    }

    /// Lets this build read `items`, on the authority of the person's `password`. The build that
    /// saved them may have to ask again afterwards.
    ///
    /// # Errors
    /// [`KeyStoreError::Denied`] with [`WRONG_PASSWORD`] when it is not the right one.
    fn allow(&self, items: &[EarlierItem], password: &str) -> Result<()>;

    /// Removes `item`; succeeds when there was none.
    ///
    /// # Errors
    /// [`KeyStoreError`] when it is still there.
    fn remove(&self, item: &EarlierItem) -> Result<()>;
}

/// What [`AppSecrets::move_earlier`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved {
    /// The items that are now in this store.
    pub moved: Vec<EarlierItem>,
    /// The items that stay where they were, because this build may not read them.
    pub left: Vec<EarlierItem>,
}

enum Key {
    Unread,
    Known([u8; 32]),
    Refused {
        why: String,
        /// Whether the store was locked then. Once it is open, asking again shows no prompt.
        locked: bool,
    },
}

struct Inner {
    dir: PathBuf,
    holder: Arc<dyn KeyStore>,
    earlier: Arc<dyn EarlierItems>,
    key: Mutex<Key>,
    locked: fn() -> bool,
    /// Held while a secret is copied, saved or deleted, so a copy cannot bring back what was
    /// deleted meanwhile.
    change: Mutex<()>,
}

/// All secrets of one app, for any number of services, in a form every later build can read.
///
/// macOS ties a Keychain item to the program that saved it. Without an Apple team identifier
/// that means one exact build, so after each update the system asks for the password again,
/// once for every item. Here each secret is an AES-256-GCM file of its own, and the one key to
/// them is held where the build does not matter (on macOS a login Keychain item that belongs to
/// the system's own `security` tool).
///
/// Items of earlier builds are copied when this build can read them silently. For the others
/// [`KeyStore::get`] returns [`KeyStoreError::NeedsPermission`], and one call of
/// [`move_earlier`](Self::move_earlier) with the person's password brings over all of them. The
/// originals are removed when their secret is next saved or deleted, not before.
///
/// The files of one key are in a folder named after a hash of it, and each file holds the name of
/// its secret. The login Keychain can be missing for a while or be reset. Saving then makes
/// another key with a folder of its own, and what the first one sealed is there again when the
/// first one is.
///
/// Nothing is retried by itself: after the key was refused, every call fails at once until
/// [`try_again`](Self::try_again) or until the Keychain that was locked then is open.
///
/// Every call may block. See the [module docs](super).
#[derive(Clone)]
pub struct AppSecrets(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder for the files of `key`. It tells nothing about the key.
fn folder(key: &[u8; 32]) -> String {
    let mut text = b"rusty-gui app secrets folder\0".to_vec();
    text.extend_from_slice(key);
    let name = hex_encode(&sha256(&text)[..8]);
    wipe(&mut text);
    name
}

/// The name of `item`: of its file, and inside it.
fn name(item: &EarlierItem) -> String {
    hex_encode(&sha256(
        format!("{}\0{}", item.service, item.key).as_bytes(),
    ))
}

/// Reads the secret `name` in the file at `path`, `None` when the file is gone.
fn open(path: &Path, key: [u8; 32], name: &str) -> Result<Option<String>> {
    match EncryptedFileStore::with_key(path, key).get(name)? {
        None if path.try_exists()? => Err(KeyStoreError::Corrupt(
            "the file belongs to another secret".into(),
        )),
        found => Ok(found),
    }
}

fn private_dir(dir: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    Ok(builder.create(dir)?)
}

impl AppSecrets {
    /// The secrets of `app` in the directory `dir`, with the key in the login Keychain under the
    /// name `app`. `owns` tells which services' Keychain items earlier builds of this app saved.
    #[cfg(target_os = "macos")]
    pub fn system(
        app: &str,
        dir: impl Into<PathBuf>,
        owns: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self::build(
            dir.into(),
            Arc::new(super::security_tool::SecurityTool::new(app)),
            Arc::new(super::macos::EarlierKeychainItems::new(owns)),
            super::macos::is_locked,
        )
    }

    /// Secrets in `dir` with the key in `holder`, for other systems and for tests. When `holder`
    /// already has a key, its `set` must keep that one and may still succeed.
    pub fn with_parts(
        dir: impl Into<PathBuf>,
        holder: Arc<dyn KeyStore>,
        earlier: Arc<dyn EarlierItems>,
    ) -> Self {
        Self::build(dir.into(), holder, earlier, || false)
    }

    fn build(
        dir: PathBuf,
        holder: Arc<dyn KeyStore>,
        earlier: Arc<dyn EarlierItems>,
        locked: fn() -> bool,
    ) -> Self {
        Self(Arc::new(Inner {
            dir,
            holder,
            earlier,
            key: Mutex::new(Key::Unread),
            locked,
            change: Mutex::new(()),
        }))
    }

    /// The secrets of `service`. Opening it reads nothing.
    pub fn store(&self, service: &str) -> Box<dyn KeyStore> {
        Box::new(Service {
            app: self.clone(),
            service: service.to_owned(),
        })
    }

    /// The items of earlier builds that are not in this store yet, or newer than here. Shows no
    /// secret.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the OS store or the files cannot be searched.
    pub fn waiting(&self) -> Result<Vec<EarlierItem>> {
        let mut items = Vec::new();
        for item in self.0.earlier.list()? {
            match self.find(&item) {
                // There is a copy. Which one counts shows once the key can be read.
                Ok(Found::Here { newer: false, .. }) | Err(KeyStoreError::Denied(_)) => {}
                Ok(_) => items.push(item),
                Err(e) => return Err(e),
            }
        }
        items.sort();
        items.dedup();
        Ok(items)
    }

    /// Copies everything that is [`waiting`](Self::waiting). Without a `password` only what the
    /// OS hands over silently; with it, this build is first allowed to read the rest.
    ///
    /// # Errors
    /// [`KeyStoreError::Denied`] with [`WRONG_PASSWORD`] for a wrong password. What was copied before stays copied, and
    /// no original is removed.
    pub fn move_earlier(&self, password: Option<&str>) -> Result<Moved> {
        let mut done = Moved::default();
        self.copy(self.waiting()?, &mut done)?;
        if let (Some(password), false) = (password, done.left.is_empty()) {
            self.0.earlier.allow(&done.left, password)?;
            let again = std::mem::take(&mut done.left);
            self.copy(again, &mut done)?;
        }
        Ok(done)
    }

    /// Forgets that the key was refused, because the person asked to try again.
    pub fn try_again(&self) {
        let mut key = lock(&self.0.key);
        if matches!(*key, Key::Refused { .. }) {
            *key = Key::Unread;
        }
    }

    fn copy(&self, items: Vec<EarlierItem>, done: &mut Moved) -> Result<()> {
        for item in items {
            let _change = lock(&self.0.change);
            match self.0.earlier.read(&item) {
                Ok(Some(value)) => {
                    self.keep(&item, &value)?;
                    done.moved.push(item);
                }
                Ok(None) => {}
                Err(_) => done.left.push(item),
            }
        }
        Ok(())
    }

    /// The files of `item`, one for each key that ever sealed it.
    fn files(&self, item: &EarlierItem) -> Result<Vec<PathBuf>> {
        let folders = match std::fs::read_dir(&self.0.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other?,
        };
        let file = format!("{}.secret", name(item));
        let mut found = Vec::new();
        for entry in folders {
            let entry = entry?;
            let path = entry.path().join(&file);
            if entry.file_type()?.is_dir() && path.try_exists()? {
                found.push(path);
            }
        }
        Ok(found)
    }

    fn path(&self, item: &EarlierItem, key: &[u8; 32]) -> PathBuf {
        let file = format!("{}.secret", name(item));
        self.0.dir.join(folder(key)).join(file)
    }

    /// Whether an earlier build saved `item` after the file at `path` was written.
    fn newer(&self, item: &EarlierItem, path: &Path) -> bool {
        let Some(saved) = self.0.earlier.saved_at(item) else {
            return false;
        };
        let copied = path.metadata().and_then(|m| m.modified());
        copied.is_ok_and(|copied| saved > copied)
    }

    fn find(&self, item: &EarlierItem) -> Result<Found> {
        let files = self.files(item)?;
        if files.is_empty() {
            return Ok(Found::Nowhere);
        }
        let Some(key) = self.key(false)? else {
            return Ok(Found::Sealed);
        };
        let path = self.path(item, &key);
        if !files.contains(&path) {
            return Ok(Found::Sealed);
        }
        let newer = self.newer(item, &path);
        Ok(Found::Here { path, key, newer })
    }

    /// The app's key; `create` makes one when there is none.
    fn key(&self, create: bool) -> Result<Option<[u8; 32]>> {
        let mut state = lock(&self.0.key);
        match &*state {
            Key::Known(key) => return Ok(Some(*key)),
            Key::Refused { why, locked } if !*locked || (self.0.locked)() => {
                return Err(KeyStoreError::Denied(why.clone()));
            }
            Key::Refused { .. } | Key::Unread => {}
        }
        let mut found = self.0.holder.get(KEY_NAME);
        if create && matches!(found, Ok(None)) {
            let fresh: [u8; 32] = OsRandom
                .bytes()
                .map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
            // Another process may have been faster: what is stored now counts.
            found = self
                .0
                .holder
                .set(KEY_NAME, &hex_encode(&fresh))
                .and_then(|()| self.0.holder.get(KEY_NAME))
                .and_then(|now| match now {
                    Some(_) => Ok(now),
                    None => Err(KeyStoreError::Unavailable("the key was not saved".into())),
                });
        }
        match found {
            Ok(Some(text)) => {
                let key = hex_decode(text.trim())
                    .ok()
                    .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                    .ok_or_else(|| KeyStoreError::Corrupt("the app's key is damaged".into()))?;
                *state = Key::Known(key);
                Ok(Some(key))
            }
            Ok(None) => Ok(None),
            Err(KeyStoreError::Denied(why)) => {
                *state = Key::Refused {
                    why: why.clone(),
                    locked: (self.0.locked)(),
                };
                Err(KeyStoreError::Denied(why))
            }
            Err(e) => Err(e),
        }
    }

    fn new_key(&self) -> Result<[u8; 32]> {
        self.key(true)?
            .ok_or_else(|| KeyStoreError::Unavailable("no encryption key".into()))
    }

    /// Copies an earlier secret, unless this store has a newer one, and reads it back. The caller
    /// holds the `change` lock.
    fn keep(&self, item: &EarlierItem, value: &str) -> Result<()> {
        let key = self.new_key()?;
        let path = self.path(item, &key);
        private_dir(&self.0.dir.join(folder(&key)))?;
        let nonce: [u8; 8] = OsRandom
            .bytes()
            .map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
        let temp = path.with_extension(format!("new-{}", hex_encode(&nonce)));
        let result = seal(&temp, key, &name(item), value).and_then(|()| {
            if self.newer(item, &path) {
                return Ok(std::fs::rename(&temp, &path)?);
            }
            // Linking never replaces a file, so a secret saved in the meantime wins.
            match std::fs::hard_link(&temp, &path) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e.into()),
                _ => Ok(()),
            }
        });
        let _ = std::fs::remove_file(&temp);
        result
    }
}

/// Writes the secret `name` to `path` and reads it back.
fn seal(path: &Path, key: [u8; 32], name: &str, value: &str) -> Result<()> {
    EncryptedFileStore::with_key(path, key).replace(name, value)?;
    if open(path, key, name)?.as_deref() != Some(value) {
        return Err(KeyStoreError::Corrupt("the copy does not match".into()));
    }
    Ok(())
}

/// Where the secret of an item is.
enum Found {
    /// In a file of the current key. `newer`: an earlier build saved it again after that.
    Here {
        path: PathBuf,
        key: [u8; 32],
        newer: bool,
    },
    /// Only in files whose key is not the current one, or is missing.
    Sealed,
    Nowhere,
}

struct Service {
    app: AppSecrets,
    service: String,
}

impl Service {
    fn item(&self, key: &str) -> Result<EarlierItem> {
        check_key(key)?;
        Ok(EarlierItem {
            service: self.service.clone(),
            key: key.to_owned(),
        })
    }
}

impl KeyStore for Service {
    fn get(&self, key: &str) -> Result<Option<String>> {
        let item = self.item(key)?;
        if let Found::Here {
            path,
            key,
            newer: false,
        } = self.app.find(&item)?
        {
            if let Some(value) = open(&path, key, &name(&item))? {
                return Ok(Some(value));
            }
        }
        let _change = lock(&self.app.0.change);
        // Another thread may have saved, copied or deleted it before the lock.
        let found = self.app.find(&item)?;
        if let Found::Here {
            path,
            key,
            newer: false,
        } = &found
        {
            return open(path, *key, &name(&item));
        }
        match (self.app.0.earlier.read(&item)?, found) {
            (Some(value), _) => {
                // The original stays, so a copy that fails now is made next time.
                let _ = self.app.keep(&item, &value);
                Ok(Some(value))
            }
            (None, Found::Here { path, key, .. }) => open(&path, key, &name(&item)),
            (None, Found::Sealed) => Err(KeyStoreError::Corrupt(
                "the key it was saved with is missing".into(),
            )),
            (None, Found::Nowhere) => Ok(None),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        let item = self.item(key)?;
        let _change = lock(&self.app.0.change);
        let key = self.app.new_key()?;
        let folder = self.app.0.dir.join(folder(&key));
        private_dir(&folder)?;
        seal(&self.app.path(&item, &key), key, &name(&item), value)?;
        // The new name must be on the disk before the original goes. Not every system can do it.
        #[cfg(unix)]
        let _ = std::fs::File::open(&folder).and_then(|folder| folder.sync_all());
        // The new file counts from here on, with or without the old item.
        let _ = self.app.0.earlier.remove(&item);
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<()> {
        let item = self.item(key)?;
        let _change = lock(&self.app.0.change);
        // First, or a failure here would bring the old secret back.
        self.app.0.earlier.remove(&item)?;
        for file in self.app.files(&item)? {
            match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    fn describe(&self) -> String {
        format!(
            "encrypted files (AES-256-GCM), key held in {}",
            self.app.0.holder.describe()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static LOCKED: AtomicBool = AtomicBool::new(true);

    struct Locked;
    impl KeyStore for Locked {
        fn get(&self, _: &str) -> Result<Option<String>> {
            if LOCKED.load(Ordering::SeqCst) {
                return Err(KeyStoreError::Denied("dismissed".into()));
            }
            Ok(Some(hex_encode(&[7; 32])))
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn describe(&self) -> String {
            "a test".into()
        }
    }
    struct Empty;
    impl EarlierItems for Empty {
        fn list(&self) -> Result<Vec<EarlierItem>> {
            Ok(Vec::new())
        }
        fn read(&self, _: &EarlierItem) -> Result<Option<String>> {
            Ok(None)
        }
        fn allow(&self, _: &[EarlierItem], _: &str) -> Result<()> {
            Ok(())
        }
        fn remove(&self, _: &EarlierItem) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_keychain_that_is_unlocked_later_needs_no_restart() {
        let locked = || LOCKED.load(Ordering::SeqCst);
        let app = AppSecrets::build("unused".into(), Arc::new(Locked), Arc::new(Empty), locked);
        assert!(matches!(app.key(false), Err(KeyStoreError::Denied(_))));
        assert!(matches!(app.key(false), Err(KeyStoreError::Denied(_))));
        LOCKED.store(false, Ordering::SeqCst);
        assert_eq!(app.key(false).unwrap(), Some([7; 32]));
    }
}
