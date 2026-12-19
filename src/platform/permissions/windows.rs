//! Windows: the microphone privacy switch, read from the capability consent store.
use super::{Permission, Status};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::process::Command;

const HKCU: isize = 0x8000_0001u32 as i32 as isize;
const HKLM: isize = 0x8000_0002u32 as i32 as isize;
const RRF_RT_REG_SZ: u32 = 0x0000_0002;
const KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub_key: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut std::ffi::c_void,
        len: *mut u32,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

fn consent(root: isize) -> Option<String> {
    let (key, value) = (wide(KEY), wide("Value"));
    let mut buf = [0u16; 32];
    let mut len = size_of_val(&buf) as u32;
    // SAFETY: all pointers are valid for the lengths given; `len` is in bytes.
    let code = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    (code == 0).then(|| {
        let chars = (len as usize / 2).saturating_sub(1).min(buf.len());
        String::from_utf16_lossy(&buf[..chars])
    })
}

pub(super) fn status(permission: &Permission) -> Status {
    if *permission != Permission::Microphone {
        return Status::NotApplicable;
    }
    // The machine-wide switch overrides the user's: "Deny" there blocks everyone.
    match (consent(HKLM).as_deref(), consent(HKCU).as_deref()) {
        (Some("Deny"), _) => Status::Restricted,
        (_, Some("Deny")) => Status::Denied,
        (_, Some("Allow")) => Status::Granted,
        _ => Status::NotDetermined,
    }
}

pub(super) fn request(permission: &Permission) -> Status {
    // Windows has no programmatic prompt for desktop apps; the user flips the switch.
    status(permission)
}

pub(super) fn settings_url(permission: &Permission) -> Option<&'static str> {
    (*permission == Permission::Microphone).then_some("ms-settings:privacy-microphone")
}

pub(super) fn open_url(url: &str) -> io::Result<()> {
    Command::new("explorer.exe").arg(url).spawn().map(|_| ())
}
