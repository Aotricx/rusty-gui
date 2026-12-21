//! Blocking Win32 file and folder dialogs (comdlg32 / shell32). Safe to call from a worker
//! thread: no owner window is used and COM is initialised for the calling thread.

use crate::platform::dialogs::{DialogKind, DialogResult, FileDialog};
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[repr(C)]
struct OpenFileName {
    size: u32,
    owner: Handle,
    instance: Handle,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_ext: *const u16,
    custom_data: isize,
    hook: *const c_void,
    template_name: *const u16,
    reserved_ptr: *mut c_void,
    reserved_dw: u32,
    flags_ex: u32,
}

#[repr(C)]
struct BrowseInfo {
    owner: Handle,
    root: *const c_void,
    display_name: *mut u16,
    title: *const u16,
    flags: u32,
    callback: *const c_void,
    param: isize,
    image: i32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(info: *mut OpenFileName) -> i32;
    fn GetSaveFileNameW(info: *mut OpenFileName) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHBrowseForFolderW(info: *mut BrowseInfo) -> *mut c_void;
    fn SHGetPathFromIDListW(pidl: *const c_void, path: *mut u16) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *const c_void, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoTaskMemFree(ptr: *mut c_void);
}

const OFN_OVERWRITEPROMPT: u32 = 0x2;
const OFN_NOCHANGEDIR: u32 = 0x8;
const OFN_PATHMUSTEXIST: u32 = 0x800;
const OFN_FILEMUSTEXIST: u32 = 0x1000;
const OFN_ALLOWMULTISELECT: u32 = 0x200;
const OFN_EXPLORER: u32 = 0x80000;
const MAX_PATH_BUFFER: usize = 32 * 1024;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|u| *u != 0).chain([0]).collect()
}

/// `Name\0*.png;*.jpg\0...\0\0`, or `None` when no filter has extensions.
fn filter_string(dialog: &FileDialog) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    for filter in &dialog.filters {
        let patterns: Vec<String> = filter
            .extensions
            .iter()
            .map(|e| e.trim_start_matches('.'))
            .filter(|e| !e.is_empty())
            .map(|e| format!("*.{e}"))
            .collect();
        if patterns.is_empty() {
            continue;
        }
        out.extend(wide(&filter.name));
        out.extend(wide(&patterns.join(";")));
    }
    (!out.is_empty()).then(|| {
        out.push(0);
        out
    })
}

fn file_dialog(dialog: &FileDialog, kind: DialogKind) -> DialogResult {
    let mut buffer = vec![0u16; MAX_PATH_BUFFER];
    if let Some(name) = dialog.safe_default_name() {
        for (slot, unit) in buffer.iter_mut().zip(name.encode_utf16().take(260)) {
            *slot = unit;
        }
    }
    let filter = filter_string(dialog);
    let title = dialog.title.as_deref().map(wide);
    let directory = dialog
        .directory
        .as_ref()
        .map(|d| wide(&d.to_string_lossy()));
    let save = kind == DialogKind::SaveFile;
    let mut flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    if save {
        flags |= OFN_OVERWRITEPROMPT;
    } else {
        flags |= OFN_FILEMUSTEXIST;
    }
    if kind == DialogKind::OpenFiles {
        flags |= OFN_ALLOWMULTISELECT;
    }
    let mut info = OpenFileName {
        size: size_of::<OpenFileName>() as u32,
        owner: null_mut(),
        instance: null_mut(),
        filter: filter.as_ref().map_or(null(), |f| f.as_ptr()),
        custom_filter: null_mut(),
        max_custom: 0,
        filter_index: 1,
        file: buffer.as_mut_ptr(),
        max_file: buffer.len() as u32,
        file_title: null_mut(),
        max_file_title: 0,
        initial_dir: directory.as_ref().map_or(null(), |d| d.as_ptr()),
        title: title.as_ref().map_or(null(), |t| t.as_ptr()),
        flags,
        file_offset: 0,
        file_extension: 0,
        default_ext: null(),
        custom_data: 0,
        hook: null(),
        template_name: null(),
        reserved_ptr: null_mut(),
        reserved_dw: 0,
        flags_ex: 0,
    };
    // `info` points into buffers that outlive the call.
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut info)
        } else {
            GetOpenFileNameW(&mut info)
        }
    };
    if ok == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            code => Err(format!("Win32 file dialog failed (0x{code:x})")),
        };
    }
    // Entries are NUL-separated and the list ends with an empty entry.
    let parts: Vec<PathBuf> = buffer
        .split(|u| *u == 0)
        .take_while(|s| !s.is_empty())
        .map(|s| PathBuf::from(OsString::from_wide(s)))
        .collect();
    Ok(match parts.as_slice() {
        [] => None,
        [single] => Some(vec![single.clone()]),
        [dir, names @ ..] => Some(names.iter().map(|n| dir.join(n)).collect()),
    })
}

fn folder_dialog(dialog: &FileDialog) -> DialogResult {
    let title = dialog.title.as_deref().map(wide);
    let mut display = vec![0u16; 260];
    let mut path = vec![0u16; MAX_PATH_BUFFER];
    unsafe {
        // S_FALSE / RPC_E_CHANGED_MODE still leave COM usable; only balance real successes.
        let hr = CoInitializeEx(null(), 0x2);
        let mut info = BrowseInfo {
            owner: null_mut(),
            root: null(),
            display_name: display.as_mut_ptr(),
            title: title.as_ref().map_or(null(), |t| t.as_ptr()),
            flags: 0x1 | 0x40, // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
            callback: null(),
            param: 0,
            image: 0,
        };
        let pidl = SHBrowseForFolderW(&mut info);
        let result = if pidl.is_null() {
            Ok(None)
        } else if SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0 {
            let end = path.iter().position(|u| *u == 0).unwrap_or(path.len());
            Ok(Some(vec![PathBuf::from(OsString::from_wide(&path[..end]))]))
        } else {
            Err("Selected folder has no filesystem path".to_string())
        };
        if !pidl.is_null() {
            CoTaskMemFree(pidl);
        }
        if hr >= 0 {
            CoUninitialize();
        }
        result
    }
}

/// Shows the native dialog for `kind` and blocks until it closes.
pub(in crate::platform) fn blocking_dialog(dialog: &FileDialog, kind: DialogKind) -> DialogResult {
    match kind {
        DialogKind::OpenFolder => folder_dialog(dialog),
        _ => file_dialog(dialog, kind),
    }
}
