//! Windows Credential Manager through `CredWriteW` / `CredReadW`.

use super::parts::{self, Entries};
use super::{KeyStore, KeyStoreError, check_key};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Mutex, MutexGuard, PoisonError};

const CRED_TYPE_GENERIC: u32 = 1;
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
const ERROR_NOT_FOUND: u32 = 1168;
const ERROR_NO_SUCH_LOGON_SESSION: u32 = 1312;
const ERROR_BAD_USERNAME: u32 = 2202;
/// `CRED_MAX_CREDENTIAL_BLOB_SIZE`.
const MAX_BLOB: usize = 5 * 512;

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
struct Credential {
    flags: u32,
    kind: u32,
    target_name: *mut u16,
    comment: *mut u16,
    last_written: FileTime,
    blob_size: u32,
    blob: *mut u8,
    persist: u32,
    attribute_count: u32,
    attributes: *mut c_void,
    target_alias: *mut u16,
    user_name: *mut u16,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
    fn CredReadW(target: *const u16, kind: u32, flags: u32, out: *mut *mut Credential) -> i32;
    fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
    fn CredFree(buffer: *mut c_void);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn error(code: u32) -> KeyStoreError {
    let text = format!("Credential Manager error {code}");
    match code {
        ERROR_NO_SUCH_LOGON_SESSION => KeyStoreError::Unavailable(text),
        ERROR_BAD_USERNAME => KeyStoreError::InvalidKey,
        5 => KeyStoreError::Denied(text),
        _ => KeyStoreError::Backend(text),
    }
}

/// Secrets as generic credentials named `service/key`, persisted for this user on this
/// machine. Windows limits one of them to 2560 bytes, so a longer secret is kept in several, whose
/// names go on with `/rusty-gui-part-`.
pub struct WindowsCredentialStore {
    service: String,
}

impl WindowsCredentialStore {
    /// A Credential Manager view for `service`.
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
        }
    }

    fn target(&self, key: &str) -> String {
        format!("{}/{key}", self.service)
    }
}

/// The entries of this user in the Credential Manager, by their whole name.
struct Credentials;

impl Credentials {
    /// A secret in several entries is read and written by one thread at a time.
    fn turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Entries for Credentials {
    const MAX: usize = MAX_BLOB;

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, KeyStoreError> {
        let target = wide(name);
        let mut out: *mut Credential = std::ptr::null_mut();
        // SAFETY: NUL-terminated target and a valid out-pointer.
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut out) } == 0 {
            // SAFETY: no preconditions.
            let code = unsafe { GetLastError() };
            return if code == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(error(code))
            };
        }
        // SAFETY: a successful read returns a credential whose blob is `blob_size` bytes;
        // the bytes are copied before `CredFree`.
        let bytes = unsafe {
            let cred = &*out;
            let bytes = if cred.blob.is_null() || cred.blob_size == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(cred.blob, cred.blob_size as usize).to_vec()
            };
            CredFree(out.cast());
            bytes
        };
        Ok(Some(bytes))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), KeyStoreError> {
        let mut target = wide(name);
        let mut user = wide("rusty-gui");
        let mut blob = bytes.to_vec();
        let cred = Credential {
            flags: 0,
            kind: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written: FileTime { low: 0, high: 0 },
            blob_size: blob.len() as u32,
            blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        // SAFETY: all pointers refer to buffers alive for the call.
        let ok = unsafe { CredWriteW(&cred, 0) };
        // SAFETY: no preconditions. Asked before anything else can change it.
        let code = unsafe { GetLastError() };
        blob.fill(0);
        if ok == 0 { Err(error(code)) } else { Ok(()) }
    }

    fn remove(&self, name: &str) -> Result<(), KeyStoreError> {
        let target = wide(name);
        // SAFETY: NUL-terminated target.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            // SAFETY: no preconditions.
            let code = unsafe { GetLastError() };
            if code != ERROR_NOT_FOUND {
                return Err(error(code));
            }
        }
        Ok(())
    }
}

impl KeyStore for WindowsCredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        let _turn = Credentials::turn();
        parts::get(&Credentials, &self.target(key))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let _turn = Credentials::turn();
        parts::set(&Credentials, &self.target(key), value)
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let _turn = Credentials::turn();
        parts::delete(&Credentials, &self.target(key))
    }

    fn describe(&self) -> String {
        "Windows Credential Manager".into()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// As every version before this one saved it, and as a break leaves the parts of a new one.
    #[test]
    fn an_entry_of_an_earlier_version_is_read_until_a_long_secret_is_complete() {
        let service = format!("rusty-gui-test-earlier-{}", std::process::id());
        let store = WindowsCredentialStore::new(&service);
        let part = |at: usize| format!("{service}/token/rusty-gui-part-a-{at}");
        Credentials
            .write(&store.target("token"), b"from before")
            .unwrap();
        for at in 0..3 {
            Credentials.write(&part(at), b"not finished").unwrap();
        }
        let before = store.get("token");
        let long = "new ".repeat(1000);
        let saved = store.set("token", &long);
        let after = store.get("token");
        let third = Credentials.read(&part(2));
        let deleted = store.delete("token");
        let left = (0..3).any(|at| Credentials.read(&part(at)).unwrap().is_some());
        assert_eq!(before.unwrap().as_deref(), Some("from before"));
        saved.unwrap();
        assert!(after.unwrap() == Some(long));
        assert!(third.unwrap().is_none(), "two parts are enough");
        deleted.unwrap();
        assert!(!left);
    }
}
