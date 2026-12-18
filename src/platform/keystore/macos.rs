//! Keychain generic passwords through Security.framework.

use super::{KeyStore, KeyStoreError, check_key};
use std::ffi::{c_char, c_void};
use std::ptr;

type CFTypeRef = *mut c_void;
type OSStatus = i32;

const UTF8: u32 = 0x0800_0100;
const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
const ERR_SEC_USER_CANCELED: OSStatus = -128;
const ERR_SEC_AUTH_FAILED: OSStatus = -25293;
const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
const ERR_SEC_NOT_AVAILABLE: OSStatus = -25291;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> CFTypeRef;
    fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: std::ffi::c_long) -> CFTypeRef;
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *mut c_void,
        value_callbacks: *mut c_void,
    ) -> CFTypeRef;
    fn CFDataGetLength(data: CFTypeRef) -> isize;
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFStringGetLength(s: CFTypeRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: u32) -> isize;
    fn CFStringGetCString(s: CFTypeRef, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFRelease(value: CFTypeRef);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: CFTypeRef;
    static kSecClassGenericPassword: CFTypeRef;
    static kSecAttrService: CFTypeRef;
    static kSecAttrAccount: CFTypeRef;
    static kSecValueData: CFTypeRef;
    static kSecReturnData: CFTypeRef;
    static kSecMatchLimit: CFTypeRef;
    static kSecMatchLimitOne: CFTypeRef;
    fn SecItemAdd(attributes: CFTypeRef, result: *mut CFTypeRef) -> OSStatus;
    fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> OSStatus;
    fn SecItemUpdate(query: CFTypeRef, attributes: CFTypeRef) -> OSStatus;
    fn SecItemDelete(query: CFTypeRef) -> OSStatus;
    fn SecCopyErrorMessageString(status: OSStatus, reserved: *const c_void) -> CFTypeRef;
}

/// An owned CoreFoundation object released on drop.
struct Cf(CFTypeRef);

impl Cf {
    fn string(s: &str) -> Self {
        // SAFETY: pointer and length describe a live UTF-8 buffer.
        Cf(unsafe {
            CFStringCreateWithBytes(ptr::null_mut(), s.as_ptr(), s.len() as isize, UTF8, 0)
        })
    }
    fn data(bytes: &[u8]) -> Self {
        // SAFETY: pointer and length describe a live buffer (a dangling-but-aligned
        // pointer is valid for length zero).
        Cf(unsafe {
            CFDataCreate(
                ptr::null_mut(),
                bytes.as_ptr(),
                bytes.len() as std::ffi::c_long,
            )
        })
    }
    fn dict(pairs: &[(CFTypeRef, CFTypeRef)]) -> Self {
        let keys: Vec<CFTypeRef> = pairs.iter().map(|p| p.0).collect();
        let values: Vec<CFTypeRef> = pairs.iter().map(|p| p.1).collect();
        // SAFETY: parallel arrays of valid CF objects; the callbacks retain them.
        Cf(unsafe {
            CFDictionaryCreate(
                ptr::null_mut(),
                keys.as_ptr(),
                values.as_ptr(),
                pairs.len() as isize,
                (&raw const kCFTypeDictionaryKeyCallBacks).cast_mut().cast(),
                (&raw const kCFTypeDictionaryValueCallBacks)
                    .cast_mut()
                    .cast(),
            )
        })
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned, non-null CF object released exactly once.
            unsafe { CFRelease(self.0) };
        }
    }
}

fn describe_status(status: OSStatus) -> String {
    // SAFETY: returns a new CFString (or null) that `Cf` releases.
    let message = Cf(unsafe { SecCopyErrorMessageString(status, ptr::null()) });
    if message.0.is_null() {
        return format!("OSStatus {status}");
    }
    // SAFETY: `message.0` is a valid CFString; the buffer is sized for the UTF-8 form + NUL.
    unsafe {
        let cap = CFStringGetMaximumSizeForEncoding(CFStringGetLength(message.0), UTF8) + 1;
        let mut buf = vec![0u8; cap.max(1) as usize];
        if CFStringGetCString(message.0, buf.as_mut_ptr().cast(), cap, UTF8) == 0 {
            return format!("OSStatus {status}");
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        format!("{} ({status})", String::from_utf8_lossy(&buf[..end]))
    }
}

fn error(status: OSStatus) -> KeyStoreError {
    let text = describe_status(status);
    match status {
        ERR_SEC_USER_CANCELED | ERR_SEC_AUTH_FAILED | ERR_SEC_INTERACTION_NOT_ALLOWED => {
            KeyStoreError::Denied(text)
        }
        ERR_SEC_NOT_AVAILABLE => KeyStoreError::Unavailable(text),
        _ => KeyStoreError::Backend(text),
    }
}

/// Secrets as Keychain generic passwords (`kSecClassGenericPassword`), with the service
/// name as `kSecAttrService` and the key as `kSecAttrAccount`, in the default (login)
/// keychain. Every call may block on an unlock prompt: keep it off the UI thread.
pub struct MacKeychain {
    service: String,
}

impl MacKeychain {
    /// A keychain view for `service`.
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
        }
    }

    fn query(&self, key: &str, extra: &[(CFTypeRef, CFTypeRef)]) -> (Cf, Vec<Cf>) {
        let service = Cf::string(&self.service);
        let account = Cf::string(key);
        // SAFETY: reading framework constants.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
            ]
        };
        pairs.extend_from_slice(extra);
        (Cf::dict(&pairs), vec![service, account])
    }
}

impl KeyStore for MacKeychain {
    fn get(&self, key: &str) -> Result<Option<String>, KeyStoreError> {
        check_key(key)?;
        // SAFETY: reading framework constants.
        let (query, _keep) = unsafe {
            self.query(
                key,
                &[
                    (kSecReturnData, kCFBooleanTrue),
                    (kSecMatchLimit, kSecMatchLimitOne),
                ],
            )
        };
        let mut result: CFTypeRef = ptr::null_mut();
        // SAFETY: valid query dictionary and out-pointer.
        let status = unsafe { SecItemCopyMatching(query.0, &mut result) };
        match status {
            0 => {
                let data = Cf(result);
                if data.0.is_null() {
                    return Ok(Some(String::new()));
                }
                // SAFETY: `data` is a CFData; the slice is copied before it is released.
                let bytes = unsafe {
                    let len = CFDataGetLength(data.0) as usize;
                    if len == 0 {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts(CFDataGetBytePtr(data.0), len).to_vec()
                    }
                };
                String::from_utf8(bytes)
                    .map(Some)
                    .map_err(|_| KeyStoreError::Corrupt("the stored secret is not UTF-8".into()))
            }
            ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            other => Err(error(other)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let data = Cf::data(value.as_bytes());
        // SAFETY: reading framework constants.
        let (add, _keep) = unsafe { self.query(key, &[(kSecValueData, data.0)]) };
        // SAFETY: valid dictionary; no result requested.
        let status = unsafe { SecItemAdd(add.0, ptr::null_mut()) };
        match status {
            0 => Ok(()),
            ERR_SEC_DUPLICATE_ITEM => {
                let (query, _keep) = self.query(key, &[]);
                // SAFETY: reading a framework constant.
                let update = Cf::dict(&[(unsafe { kSecValueData }, data.0)]);
                // SAFETY: valid query and attribute dictionaries.
                match unsafe { SecItemUpdate(query.0, update.0) } {
                    0 => Ok(()),
                    other => Err(error(other)),
                }
            }
            other => Err(error(other)),
        }
    }

    fn delete(&self, key: &str) -> Result<(), KeyStoreError> {
        check_key(key)?;
        let (query, _keep) = self.query(key, &[]);
        // SAFETY: valid query dictionary.
        match unsafe { SecItemDelete(query.0) } {
            0 | ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            other => Err(error(other)),
        }
    }

    fn describe(&self) -> String {
        "your Keychain".into()
    }
}
