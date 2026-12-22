//! Secrets that an app update never asks about again.

use super::{EncryptedFileStore, KeyStore, KeyStoreError, check_key};
use crate::crypto::{OsRandom, SecureRandom, hex_decode, hex_encode, sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Result<T> = std::result::Result<T, KeyStoreError>;

/// The reason in the [`KeyStoreError::Denied`] of [`EarlierItems::allow`] for a wrong password.
pub const WRONG_PASSWORD: &str = "the password is not right";
/// The one name inside each secret's file.
const VALUE: &str = "value";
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

    /// Lets this build read `items`, on the authority of the person's `password`.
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
    Refused(String),
}

struct Inner {
    dir: PathBuf,
    holder: Arc<dyn KeyStore>,
    earlier: Arc<dyn EarlierItems>,
    key: Mutex<Key>,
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
/// Nothing is retried by itself: after the key was refused, every call fails at once until
/// [`try_again`](Self::try_again).
///
/// Every call may block. See the [module docs](super).
#[derive(Clone)]
pub struct AppSecrets(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
        Self::with_parts(
            dir,
            Arc::new(super::security_tool::SecurityTool::new(app)),
            Arc::new(super::macos::EarlierKeychainItems::new(owns)),
        )
    }

    /// Secrets in `dir` with the key in `holder`, for other systems and for tests. When `holder`
    /// already has a key, its `set` must keep that one and may still succeed.
    pub fn with_parts(
        dir: impl Into<PathBuf>,
        holder: Arc<dyn KeyStore>,
        earlier: Arc<dyn EarlierItems>,
    ) -> Self {
        Self(Arc::new(Inner {
            dir: dir.into(),
            holder,
            earlier,
            key: Mutex::new(Key::Unread),
        }))
    }

    /// The secrets of `service`. Opening it reads nothing.
    pub fn store(&self, service: &str) -> Box<dyn KeyStore> {
        Box::new(Service {
            app: self.clone(),
            service: service.to_owned(),
        })
    }

    /// The items of earlier builds that are not in this store yet. Reads no secret.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the OS store cannot be searched.
    pub fn waiting(&self) -> Result<Vec<EarlierItem>> {
        let mut items = self.0.earlier.list()?;
        let mut failed = None;
        items.retain(|item| match self.path(item).try_exists() {
            Ok(there) => !there,
            Err(e) => {
                failed = Some(e);
                true
            }
        });
        items.sort();
        items.dedup();
        failed.map_or(Ok(items), |e| Err(e.into()))
    }

    /// Copies everything that is [`waiting`](Self::waiting). Without a `password` only what the
    /// OS hands over silently; with it, this build is first allowed to read the rest.
    ///
    /// # Errors
    /// [`KeyStoreError::Denied`] with [`WRONG_PASSWORD`] for a wrong password. What was copied before stays copied, and
    /// no original is changed or removed.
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
        if matches!(*key, Key::Refused(_)) {
            *key = Key::Unread;
        }
    }

    fn copy(&self, items: Vec<EarlierItem>, done: &mut Moved) -> Result<()> {
        for item in items {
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

    fn path(&self, item: &EarlierItem) -> PathBuf {
        let name = format!("{}\0{}", item.service, item.key);
        self.0
            .dir
            .join(format!("{}.secret", hex_encode(&sha256(name.as_bytes()))))
    }

    /// The app's key; `create` makes one when there is none.
    fn key(&self, create: bool) -> Result<Option<[u8; 32]>> {
        let mut state = lock(&self.0.key);
        match &*state {
            Key::Known(key) => return Ok(Some(*key)),
            Key::Refused(why) => return Err(KeyStoreError::Denied(why.clone())),
            Key::Unread => {}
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
                *state = Key::Refused(why.clone());
                Err(KeyStoreError::Denied(why))
            }
            Err(e) => Err(e),
        }
    }

    fn new_key(&self) -> Result<[u8; 32]> {
        self.key(true)?
            .ok_or_else(|| KeyStoreError::Unavailable("no encryption key".into()))
    }

    /// Copies an earlier secret, unless this store has a newer one, and reads it back.
    fn keep(&self, item: &EarlierItem, value: &str) -> Result<()> {
        let key = self.new_key()?;
        private_dir(&self.0.dir)?;
        let path = self.path(item);
        let nonce: [u8; 8] = OsRandom
            .bytes()
            .map_err(|e| KeyStoreError::Unavailable(e.to_string()))?;
        let temp = path.with_extension(format!("new-{}", hex_encode(&nonce)));
        let copy = EncryptedFileStore::with_key(&temp, key);
        let result = copy.replace(VALUE, value).and_then(|()| {
            if copy.get(VALUE)?.as_deref() != Some(value) {
                return Err(KeyStoreError::Corrupt("the copy does not match".into()));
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
        let path = self.app.path(&item);
        if path.try_exists()? {
            let key = self
                .app
                .key(false)?
                .ok_or_else(|| KeyStoreError::Corrupt("the app's key is missing".into()))?;
            return EncryptedFileStore::with_key(path, key).get(VALUE);
        }
        let found = self.app.0.earlier.read(&item)?;
        if let Some(value) = &found {
            // The original stays, so a copy that fails now is made next time.
            let _ = self.app.keep(&item, value);
        }
        Ok(found)
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        let item = self.item(key)?;
        let key = self.app.new_key()?;
        private_dir(&self.app.0.dir)?;
        EncryptedFileStore::with_key(self.app.path(&item), key).replace(VALUE, value)?;
        // The new file counts from here on, with or without the old item.
        let _ = self.app.0.earlier.remove(&item);
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<()> {
        let item = self.item(key)?;
        // First, or a failure here would bring the old secret back.
        self.app.0.earlier.remove(&item)?;
        match std::fs::remove_file(self.app.path(&item)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn describe(&self) -> String {
        format!(
            "encrypted files (AES-256-GCM), key held in {}",
            self.app.0.holder.describe()
        )
    }
}
