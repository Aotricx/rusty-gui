//! Windows Credential Manager through `CredWriteW` / `CredReadW`.

use super::{KeyStore, KeyStoreError, check_key};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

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
/// machine. Values are stored as UTF-8 and limited to 2560 bytes by Windows.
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

    fn target(&self, key: &str) -> Vec<u16> {
        wide(&format!("{}/{key}", self.service))
    }
}

impl KeyStore for WindowsCredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        let target = self.target(key);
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
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| KeyStoreError::Corrupt("the stored secret is not UTF-8".into()))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        if value.len() > MAX_BLOB {
            return Err(KeyStoreError::Backend(format!(
                "Windows limits a credential to {MAX_BLOB} bytes"
            )));
        }
        let mut target = self.target(key);
        let mut user = wide("rusty-gui");
        let mut blob = value.as_bytes().to_vec();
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
        blob.fill(0);
        if ok == 0 {
            // SAFETY: no preconditions.
            Err(error(unsafe { GetLastError() }))
        } else {
            Ok(())
        }
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let target = self.target(key);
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

    fn describe(&self) -> String {
        "Windows Credential Manager".into()
    }
}
