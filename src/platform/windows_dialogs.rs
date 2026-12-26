//! Blocking Win32 file and folder dialogs (comdlg32 / shell32). Safe to call from a worker
//! thread: COM is initialised for the calling thread. A dialog belongs to the window of this
//! program the person is in, so it stays in front of it and gives the keyboard back.

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header; handles are live or null, which it refuses with an error; out
// pointers and structures are live variables with their size set, and buffers are passed with their
// own length.

use crate::platform::dialogs::{DialogKind, DialogResult, FileDialog};
use crate::platform::pictures::com::{Com, Guid, Hresult, create};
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

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(info: *mut OpenFileName) -> i32;
    fn GetSaveFileNameW(info: *mut OpenFileName) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        context: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hresult;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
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

const CLSID_FILE_OPEN_DIALOG: Guid = Guid(
    0xdc1c_5a9c,
    0xe88a,
    0x4dde,
    [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
);
const IID_FILE_OPEN_DIALOG: Guid = Guid(
    0xd57c_7288,
    0xd4ad,
    0x4768,
    [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
);
const IID_SHELL_ITEM: Guid = Guid(
    0x4382_6d1e,
    0xe718,
    0x42ee,
    [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
);
const FOS_NOCHANGEDIR: u32 = 0x8;
const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_FORCEFILESYSTEM: u32 = 0x40;
const FOS_PATHMUSTEXIST: u32 = 0x800;
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`.
const CANCELLED: Hresult = 0x8007_04c7_u32 as Hresult;

/// The window in front when it is one of this program, else none.
fn owner() -> Handle {
    let mut process = 0;
    // SAFETY: both calls take any window and `process` is valid for the write.
    let front = unsafe {
        let front = GetForegroundWindow();
        GetWindowThreadProcessId(front as isize, &mut process);
        front
    };
    if process == std::process::id() {
        front
    } else {
        null_mut()
    }
}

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
        owner: owner(),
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
    // S_FALSE / RPC_E_CHANGED_MODE still leave COM usable; only balance real successes.
    // SAFETY: balanced below.
    let entered = unsafe { CoInitializeEx(null(), 0x2) } >= 0;
    let result = pick_folder(dialog);
    if entered {
        // SAFETY: once for the successful call above; `pick_folder` released all it had.
        unsafe { CoUninitialize() };
    }
    result.map_err(|code| format!("The folder dialog failed (0x{code:x})"))
}

/// `IFileOpenDialog` for one folder. The error is the `HRESULT` of the step that failed.
fn pick_folder(dialog: &FileDialog) -> Result<Option<Vec<PathBuf>>, Hresult> {
    type Text = unsafe extern "system" fn(*mut c_void, *const u16) -> Hresult;
    type Number = unsafe extern "system" fn(*mut c_void, u32) -> Hresult;
    type Pointer = unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult;
    type Out = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
    type Name = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> Hresult;
    let ok = |code: Hresult| if code < 0 { Err(code) } else { Ok(()) };
    const UNAVAILABLE: Hresult = 0x8000_4005_u32 as Hresult;
    // SAFETY: the thread is inside COM. Each function has the place and the signature that
    // `shobjidl_core.h` gives it, and every pointer outlives its call.
    unsafe {
        let window =
            create(&CLSID_FILE_OPEN_DIALOG, &IID_FILE_OPEN_DIALOG).map_err(|_| UNAVAILABLE)?;
        let set_options: Number = window.method(9);
        ok(set_options(
            window.0,
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
        ))?;
        if let Some(title) = dialog.title.as_deref().map(wide) {
            let set_title: Text = window.method(17);
            ok(set_title(window.0, title.as_ptr()))?;
        }
        if let Some(start) = &dialog.directory {
            // A folder that is gone only means the dialog opens where it was last.
            let start = wide(&start.to_string_lossy());
            let folder = Com::new(|out| {
                SHCreateItemFromParsingName(start.as_ptr(), null_mut(), &IID_SHELL_ITEM, out)
            });
            if let Ok(folder) = folder {
                let set_folder: Pointer = window.method(12);
                ok(set_folder(window.0, folder.0))?;
            }
        }
        let show: Pointer = window.method(3);
        match show(window.0, owner()) {
            CANCELLED => return Ok(None),
            code => ok(code)?,
        }
        let result: Out = window.method(20);
        let item = Com::new(|out| result(window.0, out)).map_err(|_| UNAVAILABLE)?;
        let name: Name = item.method(5);
        let mut path = null_mut();
        ok(name(item.0, SIGDN_FILESYSPATH, &mut path))?;
        let length = (0..).take_while(|&at| *path.add(at) != 0).count();
        let folder = OsString::from_wide(std::slice::from_raw_parts(path, length));
        CoTaskMemFree(path.cast());
        Ok(Some(vec![PathBuf::from(folder)]))
    }
}

/// Shows the native dialog for `kind` and blocks until it closes.
pub(in crate::platform) fn blocking_dialog(dialog: &FileDialog, kind: DialogKind) -> DialogResult {
    match kind {
        DialogKind::OpenFolder => folder_dialog(dialog),
        _ => file_dialog(dialog, kind),
    }
}
