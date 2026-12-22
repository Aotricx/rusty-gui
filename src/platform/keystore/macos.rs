//! Keychain generic passwords through Security.framework.

use super::security_tool::{self, Wiped, quoted, run_lines};
use super::{EarlierItem, EarlierItems, KeyStore, KeyStoreError, WRONG_PASSWORD, check_key};
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

type CFTypeRef = *mut c_void;
type OSStatus = i32;

const UTF8: u32 = 0x0800_0100;
const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
const ERR_SEC_USER_CANCELED: OSStatus = -128;
const ERR_SEC_AUTH_FAILED: OSStatus = -25293;
const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
const ERR_SEC_NO_DEFAULT_KEYCHAIN: OSStatus = -25307;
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
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFGetTypeID(value: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDateGetTypeID() -> usize;
    fn CFDateGetAbsoluteTime(date: CFTypeRef) -> f64;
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
    static kSecReturnAttributes: CFTypeRef;
    static kSecAttrModificationDate: CFTypeRef;
    static kSecMatchLimitAll: CFTypeRef;
    static kSecCodeInfoUnique: CFTypeRef;
    static kSecCodeInfoTeamIdentifier: CFTypeRef;
    fn SecKeychainGetUserInteractionAllowed(state: *mut u8) -> OSStatus;
    fn SecKeychainSetUserInteractionAllowed(state: u8) -> OSStatus;
    fn SecKeychainGetStatus(keychain: CFTypeRef, status: *mut u32) -> OSStatus;
    fn SecCodeCopySelf(flags: u32, code: *mut CFTypeRef) -> OSStatus;
    fn SecCodeCopySigningInformation(
        code: CFTypeRef,
        flags: u32,
        information: *mut CFTypeRef,
    ) -> OSStatus;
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

/// The text of a CFString, `None` for anything else.
fn text(value: CFTypeRef) -> Option<String> {
    // SAFETY: only a non-null CFString is read, into a buffer sized for its UTF-8 form + NUL.
    unsafe {
        if value.is_null() || CFGetTypeID(value) != CFStringGetTypeID() {
            return None;
        }
        let cap = CFStringGetMaximumSizeForEncoding(CFStringGetLength(value), UTF8) + 1;
        let mut buf = vec![0u8; cap.max(1) as usize];
        if CFStringGetCString(value, buf.as_mut_ptr().cast(), cap, UTF8) == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        buf.truncate(end);
        String::from_utf8(buf).ok()
    }
}

fn describe_status(status: OSStatus) -> String {
    // SAFETY: returns a new CFString (or null) that `Cf` releases.
    let message = Cf(unsafe { SecCopyErrorMessageString(status, ptr::null()) });
    match text(message.0) {
        Some(message) => format!("{message} ({status})"),
        None => format!("OSStatus {status}"),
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

    /// Whether there is an item for `key`. Reads no secret, so it asks nothing.
    fn has(&self, key: &str) -> Result<bool, KeyStoreError> {
        // SAFETY: reading framework constants.
        let (query, _keep) = unsafe { self.query(key, &[(kSecMatchLimit, kSecMatchLimitOne)]) };
        // SAFETY: valid query dictionary; no result requested.
        match silently(|| unsafe { SecItemCopyMatching(query.0, ptr::null_mut()) }) {
            0 => Ok(true),
            ERR_SEC_ITEM_NOT_FOUND | ERR_SEC_NO_DEFAULT_KEYCHAIN => Ok(false),
            other => Err(error(other)),
        }
    }

    /// When the item for `key` was last saved. Reads no secret, so it asks nothing.
    fn saved_at(&self, key: &str) -> Option<SystemTime> {
        /// From 1970 to 2001, where the dates of CoreFoundation start.
        const START: f64 = 978_307_200.;
        // SAFETY: reading framework constants.
        let (query, _keep) = unsafe {
            self.query(
                key,
                &[
                    (kSecReturnAttributes, kCFBooleanTrue),
                    (kSecMatchLimit, kSecMatchLimitOne),
                ],
            )
        };
        let mut result: CFTypeRef = ptr::null_mut();
        // SAFETY: valid query dictionary and out-pointer.
        let status = silently(|| unsafe { SecItemCopyMatching(query.0, &mut result) });
        let found = Cf(result);
        if status != 0 || found.0.is_null() {
            return None;
        }
        // SAFETY: a borrowed value of a live dictionary, read only when it is a date.
        let seconds = unsafe {
            let date = CFDictionaryGetValue(found.0, kSecAttrModificationDate);
            if date.is_null() || CFGetTypeID(date) != CFDateGetTypeID() {
                return None;
            }
            CFDateGetAbsoluteTime(date) + START
        };
        let since = Duration::try_from_secs_f64(seconds).ok()?;
        SystemTime::UNIX_EPOCH.checked_add(since)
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

/// Runs `work` while the Security framework may not ask the person anything: what needs a
/// prompt fails instead. The switch belongs to the whole process, so one runs at a time. A
/// prompt that another thread asks for at that moment fails too, and none appears unasked.
fn silently<T>(work: impl FnOnce() -> T) -> T {
    static ONE: Mutex<()> = Mutex::new(());
    struct Restore(u8);
    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: a plain process-wide flag.
            unsafe { SecKeychainSetUserInteractionAllowed(self.0) };
        }
    }
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut before = 1u8;
    // SAFETY: valid out-pointer, then a plain process-wide flag.
    unsafe {
        SecKeychainGetUserInteractionAllowed(&mut before);
        SecKeychainSetUserInteractionAllowed(0);
    }
    let _restore = Restore(before);
    work()
}

pub(super) fn is_locked() -> bool {
    const UNLOCKED: u32 = 1;
    let mut status = 0u32;
    // SAFETY: null selects the default keychain; valid out-pointer.
    let result = unsafe { SecKeychainGetStatus(ptr::null_mut(), &mut status) };
    result == 0 && status & UNLOCKED == 0
}

/// The partitions macOS may count this program to. The list of an item has to name one.
fn own_partitions() -> Vec<String> {
    let mut code: CFTypeRef = ptr::null_mut();
    let mut info: CFTypeRef = ptr::null_mut();
    // SAFETY: valid out-pointers; both results are owned by `Cf` from here on.
    let (_code, info) = unsafe {
        SecCodeCopySelf(0, &mut code);
        let code = Cf(code);
        if !code.0.is_null() {
            SecCodeCopySigningInformation(code.0, 0, &mut info);
        }
        (code, Cf(info))
    };
    let mut found = Vec::new();
    if !info.0.is_null() {
        // SAFETY: borrowed values of a live dictionary; the data is copied.
        unsafe {
            if let Some(team) = text(CFDictionaryGetValue(info.0, kSecCodeInfoTeamIdentifier)) {
                found.push(format!("teamid:{team}"));
            }
            let unique = CFDictionaryGetValue(info.0, kSecCodeInfoUnique);
            if !unique.is_null() && CFDataGetLength(unique) > 0 {
                let len = CFDataGetLength(unique) as usize;
                let hash = std::slice::from_raw_parts(CFDataGetBytePtr(unique), len);
                found.push(format!("cdhash:{}", crate::crypto::hex_encode(hash)));
            }
        }
    }
    if found.is_empty() {
        found.push("unsigned:".into());
    }
    found
}

/// The generic passwords that earlier builds of this app saved in the login Keychain.
pub(super) struct EarlierKeychainItems {
    owns: Box<dyn Fn(&str) -> bool + Send + Sync>,
}

impl EarlierKeychainItems {
    pub(super) fn new(owns: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        Self {
            owns: Box::new(owns),
        }
    }
}

impl EarlierItems for EarlierKeychainItems {
    fn list(&self) -> Result<Vec<EarlierItem>, KeyStoreError> {
        // SAFETY: reading framework constants.
        let query = unsafe {
            Cf::dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecReturnAttributes, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitAll),
            ])
        };
        let mut result: CFTypeRef = ptr::null_mut();
        // SAFETY: valid query dictionary and out-pointer. Names need no permission.
        let status = silently(|| unsafe { SecItemCopyMatching(query.0, &mut result) });
        let found = Cf(result);
        match status {
            0 if !found.0.is_null() => {}
            0 | ERR_SEC_ITEM_NOT_FOUND | ERR_SEC_NO_DEFAULT_KEYCHAIN => return Ok(Vec::new()),
            other => return Err(error(other)),
        }
        let mut items = Vec::new();
        // SAFETY: an array of dictionaries, alive in `found`; the strings are copied.
        unsafe {
            for index in 0..CFArrayGetCount(found.0) {
                let item = CFArrayGetValueAtIndex(found.0, index);
                let service = text(CFDictionaryGetValue(item, kSecAttrService));
                let key = text(CFDictionaryGetValue(item, kSecAttrAccount));
                if let (Some(service), Some(key)) = (service, key) {
                    if !key.is_empty() && (self.owns)(&service) {
                        items.push(EarlierItem { service, key });
                    }
                }
            }
        }
        Ok(items)
    }

    fn read(&self, item: &EarlierItem) -> Result<Option<String>, KeyStoreError> {
        if !(self.owns)(&item.service) {
            return Ok(None);
        }
        match silently(|| MacKeychain::new(&item.service).get(&item.key)) {
            Err(KeyStoreError::Denied(_)) if !is_locked() => Err(KeyStoreError::NeedsPermission),
            other => other,
        }
    }

    fn saved_at(&self, item: &EarlierItem) -> Option<SystemTime> {
        if !(self.owns)(&item.service) {
            return None;
        }
        MacKeychain::new(&item.service).saved_at(&item.key)
    }

    fn allow(&self, items: &[EarlierItem], password: &str) -> Result<(), KeyStoreError> {
        let partitions = quoted(&own_partitions().join(","))?;
        let mut forms = security_tool::password_forms(password)
            .map_err(|_| KeyStoreError::Denied(WRONG_PASSWORD.into()))?;
        for item in items {
            let (Ok(service), Ok(key)) = (quoted(&item.service), quoted(&item.key)) else {
                continue;
            };
            while let Some(password) = forms.first() {
                let line = Wiped(format!(
                    "set-generic-password-partition-list -s {service} -a {key} \
                     -S {partitions} -k {}\n",
                    password.0
                ));
                let output = run_lines(&line.0)?;
                // The tool checks the password first and names that step when it fails.
                if !String::from_utf8_lossy(&output.stderr).contains("SecKeychainUnlock") {
                    break;
                }
                forms.remove(0);
            }
            if forms.is_empty() {
                return Err(KeyStoreError::Denied(WRONG_PASSWORD.into()));
            }
        }
        Ok(())
    }

    fn remove(&self, item: &EarlierItem) -> Result<(), KeyStoreError> {
        if !(self.owns)(&item.service) || !MacKeychain::new(&item.service).has(&item.key)? {
            return Ok(());
        }
        // This build may not remove what another one saved. The system's tool may.
        security_tool::remove(&item.service, &item.key)
    }
}
