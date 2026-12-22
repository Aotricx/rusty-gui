//! macOS TCC: CoreGraphics, ApplicationServices (AX and Apple events) and AVFoundation.
use super::{Permission, Status};
use std::ffi::{c_char, c_void};
use std::io;
use std::process::Command;
use std::time::Duration;

/// How long a permission prompt is waited for.
const PROMPT_WAIT: Duration = Duration::from_secs(60);

type Cf = *mut c_void;
type Id = *mut c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Cf;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreate(
        alloc: Cf,
        keys: *const Cf,
        values: *const Cf,
        count: isize,
        key_callbacks: *mut c_void,
        value_callbacks: *mut c_void,
    ) -> Cf;
    fn CFRelease(value: Cf);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: Cf;
    fn AXIsProcessTrustedWithOptions(options: Cf) -> bool;
    fn AECreateDesc(kind: u32, data: *const c_void, size: isize, desc: *mut AeDesc) -> i16;
    fn AEDisposeDesc(desc: *mut AeDesc) -> i16;
    fn AEDeterminePermissionToAutomateTarget(
        target: *const AeDesc,
        class: u32,
        id: u32,
        ask_user: bool,
    ) -> i32;
}

#[repr(C)]
struct AeDesc {
    kind: u32,
    data: *mut c_void,
}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: Id;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
}

const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

const TYPE_APPLICATION_BUNDLE_ID: u32 = four(b"bund");
const TYPE_WILDCARD: u32 = four(b"****");
const ERR_AE_WOULD_REQUIRE_CONSENT: i32 = -1744;
const ERR_AE_NOT_PERMITTED: i32 = -1743;
const PROC_NOT_FOUND: i32 = -600;

fn dictionary_prompt() -> Cf {
    // SAFETY: the key is a CoreFoundation constant, the callbacks are the standard type
    // callbacks, and the dictionary is released by the caller.
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        CFDictionaryCreate(
            std::ptr::null_mut(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast_mut().cast(),
            (&raw const kCFTypeDictionaryValueCallBacks)
                .cast_mut()
                .cast(),
        )
    }
}

fn accessibility(prompt: bool) -> bool {
    // SAFETY: a null options dictionary means "do not prompt".
    if !prompt {
        return unsafe { AXIsProcessTrustedWithOptions(std::ptr::null_mut()) };
    }
    let options = dictionary_prompt();
    // SAFETY: `options` is a live dictionary created above and released after the call.
    let trusted = unsafe { AXIsProcessTrustedWithOptions(options) };
    // SAFETY: created above.
    unsafe { CFRelease(options) };
    trusted
}

fn av_status() -> i64 {
    // SAFETY: `+[AVCaptureDevice authorizationStatusForMediaType:]` takes and returns the
    // types declared here; AVFoundation is linked above.
    unsafe {
        let class = objc_getClass(c"AVCaptureDevice".as_ptr());
        if class.is_null() {
            return 0;
        }
        let send: unsafe extern "C" fn(Id, Id, Id) -> i64 =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(
            class,
            sel_registerName(c"authorizationStatusForMediaType:".as_ptr()),
            AVMediaTypeAudio,
        )
    }
}

fn av_to_status(raw: i64) -> Status {
    match raw {
        3 => Status::Granted,
        2 => Status::Denied,
        1 => Status::Restricted,
        _ => Status::NotDetermined,
    }
}

fn automation(bundle_id: &str, ask: bool) -> Status {
    let mut desc = AeDesc {
        kind: 0,
        data: std::ptr::null_mut(),
    };
    // SAFETY: the bytes are a live buffer of the stated length; the descriptor is disposed
    // below on every path that created it.
    let status = unsafe {
        if AECreateDesc(
            TYPE_APPLICATION_BUNDLE_ID,
            bundle_id.as_ptr().cast(),
            bundle_id.len() as isize,
            &mut desc,
        ) != 0
        {
            return Status::NotApplicable;
        }
        let code = AEDeterminePermissionToAutomateTarget(&desc, TYPE_WILDCARD, TYPE_WILDCARD, ask);
        AEDisposeDesc(&mut desc);
        code
    };
    match status {
        0 => Status::Granted,
        ERR_AE_NOT_PERMITTED => Status::Denied,
        ERR_AE_WOULD_REQUIRE_CONSENT => Status::NotDetermined,
        PROC_NOT_FOUND => Status::NotApplicable,
        _ => Status::NotDetermined,
    }
}

/// True when this process can open a file only Full Disk Access unlocks. The system's
/// privacy database always exists; the per-user one is absent on some versions, so a
/// missing file is never read as a denial.
fn full_disk_access() -> bool {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let user = home.map(|h| h.join("Library/Application Support/com.apple.TCC/TCC.db"));
    let system = std::path::PathBuf::from("/Library/Application Support/com.apple.TCC/TCC.db");
    std::iter::once(system)
        .chain(user)
        .any(|path| std::fs::File::open(path).is_ok())
}

pub(super) fn status(permission: &Permission) -> Status {
    match permission {
        Permission::ScreenRecording => {
            // SAFETY: no arguments.
            grant(unsafe { CGPreflightScreenCaptureAccess() })
        }
        Permission::Accessibility => grant(accessibility(false)),
        Permission::Microphone => av_to_status(av_status()),
        Permission::Automation(bundle) => automation(bundle, false),
        Permission::FullDiskAccess => grant(full_disk_access()),
        Permission::Notifications => crate::platform::notify::macos::status(),
    }
}

/// Granted, or not yet: these probes cannot tell "denied" from "never asked".
fn grant(ok: bool) -> Status {
    if ok {
        Status::Granted
    } else {
        Status::NotDetermined
    }
}

pub(super) fn request(permission: &Permission) -> Status {
    match permission {
        Permission::ScreenRecording => {
            // SAFETY: no arguments; shows the system prompt once.
            grant(unsafe { CGRequestScreenCaptureAccess() })
        }
        Permission::Accessibility => grant(accessibility(true)),
        Permission::Microphone => {
            // The microphone module's request checks the usage description first (the
            // system kills a bundle that asks without one) and bounds the wait. Its error
            // means nothing was asked, which the status below reports.
            let _ = crate::platform::mic::request_microphone_permission(PROMPT_WAIT);
            av_to_status(av_status())
        }
        Permission::Automation(bundle) => automation(bundle, true),
        Permission::FullDiskAccess => status(permission),
        Permission::Notifications => crate::platform::notify::macos::request(),
    }
}

pub(super) fn settings_url(permission: &Permission) -> Option<&'static str> {
    Some(match permission {
        Permission::ScreenRecording => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        Permission::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        Permission::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        Permission::Automation(_) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation"
        }
        Permission::FullDiskAccess => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
        }
        Permission::Notifications => crate::platform::notify::macos::settings_url(),
    })
}

pub(super) fn open_url(url: &str) -> io::Result<()> {
    let status = Command::new("/usr/bin/open").arg(url).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("open exited with {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_for_the_microphone_without_a_usage_description_returns() {
        // A test binary has no Info.plist: asking the system would kill it.
        let after = request(&Permission::Microphone);
        assert_eq!(after, status(&Permission::Microphone));
    }
}
