//! Secrets longer than one entry of the system's store holds, such as sign-in tokens of 5 KB in the
//! Credential Manager of Windows.
//!
//! A short secret is one entry, as it always was. Of a long one that entry only says where its parts
//! are. New parts are written beside the old ones, then the one entry is replaced, which the system
//! does at once, and the old parts go last. So a break at any moment leaves the old secret or the new
//! one. What a break left over is removed by the next [`set`] or [`delete`].
//!
//! Two programs that save the same secret in the same moment can break it: it is then unreadable, and
//! never a mixture.

use super::KeyStoreError;
use crate::crypto::{hex_encode, sha256};

/// How the entry of a long secret begins. A short secret that begins like this is kept in parts too.
const MARK: &str = "\u{1}rusty-gui-parts:1:";
/// More than any sign-in needs.
pub(super) const MAX_PARTS: usize = 100;

/// The entries of the system's store. Each write replaces an entry at once.
pub(super) trait Entries {
    /// The most bytes in one entry.
    const MAX: usize;
    /// `None` when there is no such entry.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, KeyStoreError>;
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), KeyStoreError>;
    /// Succeeds when there is no such entry.
    fn remove(&self, name: &str) -> Result<(), KeyStoreError>;
}

/// The two places for parts. A new secret goes to the one that the present one does not use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    A,
    B,
}

impl Place {
    const fn part(self, name: &str, at: usize) -> PartName<'_> {
        PartName(name, self, at)
    }
}

struct PartName<'a>(&'a str, Place, usize);
impl std::fmt::Display for PartName<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self(name, place, at) = self;
        let place = if *place == Place::A { 'a' } else { 'b' };
        write!(f, "{name}/rusty-gui-part-{place}-{at}")
    }
}

/// What the entry of a long secret says.
struct Long {
    place: Place,
    parts: usize,
    /// SHA-256 of the whole secret.
    sum: String,
}

impl Long {
    fn write(&self) -> String {
        let place = if self.place == Place::A { 'a' } else { 'b' };
        format!("{MARK}{place}:{}:{}", self.parts, self.sum)
    }
    fn parse(entry: &str) -> Option<Self> {
        let mut words = entry.strip_prefix(MARK)?.split(':');
        let place = match words.next()? {
            "a" => Place::A,
            "b" => Place::B,
            _ => return None,
        };
        let parts = words.next()?.parse().ok().filter(|n| *n <= MAX_PARTS)?;
        let sum = words.next()?.to_owned();
        Some(Self { place, parts, sum })
    }
    /// The secret, or `None` when a part is missing or another one.
    fn read(&self, store: &impl Entries, name: &str) -> Result<Option<Vec<u8>>, KeyStoreError> {
        let mut all = Vec::new();
        for at in 0..self.parts {
            match store.read(&self.place.part(name, at).to_string())? {
                Some(part) => all.extend(part),
                None => return Ok(None),
            }
        }
        Ok((hex_encode(&sha256(&all)) == self.sum).then_some(all))
    }
}

fn text(bytes: Vec<u8>) -> Result<String, KeyStoreError> {
    String::from_utf8(bytes)
        .map_err(|_| KeyStoreError::Corrupt("the stored secret is not UTF-8".into()))
}

/// The secret called `name`.
pub(super) fn get(store: &impl Entries, name: &str) -> Result<Option<String>, KeyStoreError> {
    let mut before = None;
    loop {
        let Some(entry) = store.read(name)? else {
            return Ok(None);
        };
        let entry = text(entry)?;
        if !entry.starts_with(MARK) {
            return Ok(Some(entry));
        }
        if let Some(long) = Long::parse(&entry) {
            if let Some(all) = long.read(store, name)? {
                return text(all).map(Some);
            }
        }
        // Another program may have replaced it meanwhile. Then the entry is another one now.
        if before.as_ref() == Some(&entry) {
            return Err(KeyStoreError::Corrupt(
                "a part of the stored secret is missing".into(),
            ));
        }
        before = Some(entry);
    }
}

/// Saves `value` as the secret called `name`. After an error the old one is still there.
pub(super) fn set<E: Entries>(store: &E, name: &str, value: &str) -> Result<(), KeyStoreError> {
    let bytes = value.as_bytes();
    let most = E::MAX * MAX_PARTS;
    if bytes.len() > most {
        return Err(KeyStoreError::Backend(format!(
            "a secret can have {most} bytes at most"
        )));
    }
    if bytes.len() <= E::MAX && !value.starts_with(MARK) {
        store.write(name, bytes)?;
        // The secret is saved. What stays behind goes with the next change.
        let _ = clear(store, name, Place::A).and(clear(store, name, Place::B));
        return Ok(());
    }
    let present = store.read(name)?.and_then(|entry| text(entry).ok());
    let (place, old) = match present.as_deref().and_then(Long::parse) {
        Some(Long {
            place: Place::A, ..
        }) => (Place::B, Place::A),
        _ => (Place::A, Place::B),
    };
    clear(store, name, place)?;
    let write = || {
        let mut parts = 0;
        for part in bytes.chunks(E::MAX) {
            store.write(&place.part(name, parts).to_string(), part)?;
            parts += 1;
        }
        let sum = hex_encode(&sha256(bytes));
        store.write(name, Long { place, parts, sum }.write().as_bytes())
    };
    if let Err(error) = write() {
        let _ = clear(store, name, place);
        return Err(error);
    }
    let _ = clear(store, name, old);
    Ok(())
}

/// Removes the secret called `name` with all its parts.
pub(super) fn delete(store: &impl Entries, name: &str) -> Result<(), KeyStoreError> {
    store.remove(name)?;
    clear(store, name, Place::A)?;
    clear(store, name, Place::B)
}

/// Removes the parts in `place`, the last one first: what a break leaves is again a row without a
/// gap from the first one on, which the next time finds.
fn clear(store: &impl Entries, name: &str, place: Place) -> Result<(), KeyStoreError> {
    let mut parts = 0;
    while parts < MAX_PARTS && store.read(&place.part(name, parts).to_string())?.is_some() {
        parts += 1;
    }
    for at in (0..parts).rev() {
        store.remove(&place.part(name, at).to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    /// Entries of eight bytes, for as many changes as `left` says. Then the computer is off.
    struct Small {
        entries: RefCell<BTreeMap<String, Vec<u8>>>,
        left: Cell<usize>,
    }

    impl Small {
        fn new() -> Self {
            Self {
                entries: RefCell::default(),
                left: Cell::new(usize::MAX),
            }
        }
        fn change(&self) -> Result<(), KeyStoreError> {
            let left = self.left.get().checked_sub(1);
            self.left.set(left.unwrap_or(0));
            left.map(drop)
                .ok_or_else(|| KeyStoreError::Backend("off".into()))
        }
        fn count(&self) -> usize {
            self.entries.borrow().len()
        }
    }

    impl Entries for Small {
        // The entry that names the parts is longer, so only secrets are held to it.
        const MAX: usize = 8;
        fn read(&self, name: &str) -> Result<Option<Vec<u8>>, KeyStoreError> {
            Ok(self.entries.borrow().get(name).cloned())
        }
        fn write(&self, name: &str, bytes: &[u8]) -> Result<(), KeyStoreError> {
            self.change()?;
            self.entries
                .borrow_mut()
                .insert(name.to_owned(), bytes.to_vec());
            Ok(())
        }
        fn remove(&self, name: &str) -> Result<(), KeyStoreError> {
            self.change()?;
            self.entries.borrow_mut().remove(name);
            Ok(())
        }
    }

    const SHORT: &str = "short";
    const LONG: &str = "a long secret, ü and all";
    const LONGER: &str = "another one that takes more parts than the first";

    #[test]
    fn long_secrets_come_back_and_leave_nothing_behind() {
        let marked = format!("{MARK}a:1:");
        let store = Small::new();
        for value in [
            SHORT,
            LONG,
            "",
            LONGER,
            "8 bytes!",
            "9 bytes!!",
            LONG,
            &marked,
        ] {
            set(&store, "key", value).unwrap();
            assert_eq!(get(&store, "key").unwrap().as_deref(), Some(value));
            let short = value.len() <= 8;
            let parts = if short { 0 } else { value.len().div_ceil(8) };
            assert_eq!(store.count(), 1 + parts, "{value:?}");
        }
        delete(&store, "key").unwrap();
        delete(&store, "key").unwrap();
        assert_eq!(get(&store, "key").unwrap(), None);
        assert_eq!(store.count(), 0);
    }

    #[test]
    fn a_break_at_any_moment_leaves_the_old_secret_or_the_new_one() {
        for old in [None, Some(SHORT), Some(LONG), Some(LONGER)] {
            for new in [SHORT, LONG, LONGER, "ünother"] {
                for changes in 0..40 {
                    let store = Small::new();
                    if let Some(old) = old {
                        set(&store, "key", old).unwrap();
                    }
                    store.left.set(changes);
                    let saved = set(&store, "key", new).is_ok();
                    store.left.set(usize::MAX);
                    let now = get(&store, "key").unwrap();
                    assert!(now.as_deref() == Some(new) || (!saved && now.as_deref() == old));
                    // The next change also removes what the break left.
                    set(&store, "key", LONG).unwrap();
                    assert_eq!(get(&store, "key").unwrap().as_deref(), Some(LONG));
                    assert_eq!(store.count(), 1 + LONG.len().div_ceil(8));
                }
            }
        }
    }

    #[test]
    fn a_break_while_deleting_never_leaves_half_a_secret() {
        for changes in 0..12 {
            let store = Small::new();
            set(&store, "key", LONGER).unwrap();
            store.left.set(changes);
            let deleted = delete(&store, "key").is_ok();
            store.left.set(usize::MAX);
            let now = get(&store, "key").unwrap();
            assert!(now.is_none() || (changes == 0 && now.as_deref() == Some(LONGER)));
            assert!(!deleted || store.count() == 0);
            delete(&store, "key").unwrap();
            assert_eq!(store.count(), 0);
        }
    }

    #[test]
    fn a_missing_or_foreign_part_is_an_error_and_too_long_a_secret_too() {
        let store = Small::new();
        set(&store, "key", LONG).unwrap();
        let part = Place::A.part("key", 1).to_string();
        store.write(&part, b"foreign").unwrap();
        assert!(matches!(get(&store, "key"), Err(KeyStoreError::Corrupt(_))));
        store.remove(&part).unwrap();
        assert!(matches!(get(&store, "key"), Err(KeyStoreError::Corrupt(_))));
        set(&store, "key", SHORT).unwrap();
        assert!(set(&store, "key", &"x".repeat(8 * MAX_PARTS + 1)).is_err());
        assert_eq!(get(&store, "key").unwrap().as_deref(), Some(SHORT));
        set(&store, "key", &"x".repeat(8 * MAX_PARTS)).unwrap();
        assert_eq!(store.count(), 1 + MAX_PARTS);
    }
}
