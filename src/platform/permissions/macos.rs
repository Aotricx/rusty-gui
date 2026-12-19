//! macOS TCC: CoreGraphics, ApplicationServices (AX and Apple events) and AVFoundation.
use super::{Permission, Status};
use std::ffi::{c_char, c_int, c_ulong, c_void};
use std::io;
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};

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
    static _NSConcreteStackBlock: [*const c_void; 0];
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

#[repr(C)]
struct Descriptor {
    reserved: c_ulong,
    size: c_ulong,
}

static DESCRIPTOR: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Completion>() as c_ulong,
};

/// An Objective-C block `void (^)(BOOL)` capturing one pointer to the wait state.
#[repr(C)]
struct Completion {
    isa: *const c_void,
    flags: c_int,
    reserved: c_int,
    invoke: unsafe extern "C" fn(*const Completion, bool),
    descriptor: *const Descriptor,
    wait: *const (Mutex<bool>, Condvar),
}

unsafe extern "C" fn on_answer(block: *const Completion, _granted: bool) {
    // SAFETY: the block captured a pointer to a wait state the requesting thread keeps
    // alive until it observes this signal.
    let (done, cv) = unsafe { &*(*block).wait };
    if let Ok(mut done) = done.lock() {
        *done = true;
    }
    cv.notify_all();
}

fn request_microphone() {
    let wait = Arc::new((Mutex::new(false), Condvar::new()));
    let block = Completion {
        isa: (&raw const _NSConcreteStackBlock).cast(),
        flags: 0,
        reserved: 0,
        invoke: on_answer,
        descriptor: &DESCRIPTOR,
        wait: Arc::as_ptr(&wait),
    };
    // SAFETY: `+requestAccessForMediaType:completionHandler:` copies the plain-memory
    // block (no captured objects), and `wait` outlives the wait below.
    unsafe {
        let class = objc_getClass(c"AVCaptureDevice".as_ptr());
        if class.is_null() {
            return;
        }
        let send: unsafe extern "C" fn(Id, Id, Id, *const Completion) =
            std::mem::transmute(objc_msgSend as *const c_void);
        send(
            class,
            sel_registerName(c"requestAccessForMediaType:completionHandler:".as_ptr()),
            AVMediaTypeAudio,
            &block,
        );
    }
    let (done, cv) = &*wait;
    if let Ok(mut guard) = done.lock() {
        while !*guard {
            guard = match cv.wait(guard) {
                Ok(g) => g,
                Err(_) => return,
            };
        }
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
            if av_status() == 0 {
                request_microphone();
            }
            av_to_status(av_status())
        }
        Permission::Automation(bundle) => automation(bundle, true),
        Permission::FullDiskAccess => status(permission),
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
