//! Files, pictures and text dragged onto a window from another program (OLE `IDropTarget`).
//!
//! Explorer hands over paths. Browsers and mail programs drag things that are no files yet: they
//! describe them and give their contents when asked, so those are written to a folder of their own
//! first.
#![allow(clashing_extern_declarations)]

use crate::clipboard::windows::{copy_block, files_of, named_format, picture, text_of};
use crate::{DragPhase, DropPayload};
use std::cell::Cell;
use std::ffi::c_void;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::rc::Rc;

type Handle = *mut c_void;
type Hresult = i32;

const S_OK: Hresult = 0;
const E_NOINTERFACE: Hresult = 0x8000_4002_u32 as i32;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const TYMED_HGLOBAL: u32 = 1;
const TYMED_ISTREAM: u32 = 4;
const DROPEFFECT_NONE: u32 = 0;
const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_LINK: u32 = 4;
/// The size of a `FILEDESCRIPTORW`, whose name begins at byte 72.
const DESCRIPTOR: usize = 592;
/// More things than this are not taken at once.
const MOST: usize = 1000;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid(u32, u16, u16, [u8; 8]);

const IID_UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_DROP_TARGET: Guid = Guid(0x122, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

/// `FORMATETC`.
#[repr(C)]
struct Format {
    kind: u16,
    device: *const c_void,
    aspect: u32,
    index: i32,
    medium: u32,
}

/// `STGMEDIUM`.
#[repr(C)]
struct Medium {
    kind: u32,
    data: Handle,
    owner: Handle,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Place {
    x: i32,
    y: i32,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn RegisterDragDrop(hwnd: Handle, target: Handle) -> Hresult;
    fn RevokeDragDrop(hwnd: Handle) -> Hresult;
    fn ReleaseStgMedium(medium: *mut Medium);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ScreenToClient(hwnd: Handle, at: *mut Place) -> i32;
}

/// Gives an event of the drag to the content, at a place in pixels of the window. Answers whether
/// something there takes it.
type Deliver = dyn Fn(Handle, DragPhase, (i32, i32), Option<DropPayload>) -> bool;

/// The COM object. The table must stay its first field.
#[repr(C)]
struct Target {
    table: *const Table,
    count: Cell<u32>,
    hwnd: Handle,
    /// Whether the drag has something a window can use.
    usable: Cell<bool>,
    deliver: Rc<Deliver>,
}

#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(*mut Target, *const Guid, *mut *mut c_void) -> Hresult,
    add: unsafe extern "system" fn(*mut Target) -> u32,
    release: unsafe extern "system" fn(*mut Target) -> u32,
    enter: unsafe extern "system" fn(*mut Target, Handle, u32, Place, *mut u32) -> Hresult,
    over: unsafe extern "system" fn(*mut Target, u32, Place, *mut u32) -> Hresult,
    leave: unsafe extern "system" fn(*mut Target) -> Hresult,
    drop: unsafe extern "system" fn(*mut Target, Handle, u32, Place, *mut u32) -> Hresult,
}

static TABLE: Table = Table {
    query,
    add,
    release,
    enter,
    over,
    leave,
    drop: dropped,
};

/// Takes drags for `hwnd` until [`stop`]. The thread must have called `OleInitialize`. Returns
/// whether the system agreed.
pub(super) fn take(hwnd: Handle, deliver: Rc<Deliver>) -> bool {
    let target = Box::into_raw(Box::new(Target {
        table: &TABLE,
        count: Cell::new(1),
        hwnd,
        usable: Cell::new(false),
        deliver,
    }));
    // SAFETY: the system takes a reference of its own, ours is given back at once.
    unsafe {
        let taken = RegisterDragDrop(hwnd, target.cast()) == S_OK;
        release(target);
        taken
    }
}

/// Before the window goes.
pub(super) fn stop(hwnd: Handle) {
    // SAFETY: a window without a target is an error the system reports.
    unsafe { RevokeDragDrop(hwnd) };
}

unsafe extern "system" fn query(
    this: *mut Target,
    id: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    // SAFETY: COM gives a live object, a readable id and a writable place.
    unsafe {
        if matches!(*id, IID_UNKNOWN | IID_DROP_TARGET) {
            add(this);
            *out = this.cast();
            S_OK
        } else {
            *out = null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add(this: *mut Target) -> u32 {
    // SAFETY: COM only calls a live object, on its own thread.
    let count = unsafe { &(*this).count };
    count.set(count.get() + 1);
    count.get()
}

unsafe extern "system" fn release(this: *mut Target) -> u32 {
    // SAFETY: as above. The last reference frees what `take` made.
    unsafe {
        let left = (*this).count.get() - 1;
        (*this).count.set(left);
        if left == 0 {
            std::mem::drop(Box::from_raw(this));
        }
        left
    }
}

impl Target {
    /// Tells the content and answers what a drop here would do.
    fn tell(
        &self,
        phase: DragPhase,
        mut at: Place,
        payload: Option<DropPayload>,
        effect: *mut u32,
    ) {
        // SAFETY: the window is ours and the place is on the stack.
        unsafe { ScreenToClient(self.hwnd, &mut at) };
        let deliver = std::panic::AssertUnwindSafe(|| {
            (self.deliver)(self.hwnd, phase, (at.x, at.y), payload)
        });
        // A panic must not cross into the other program's call.
        let taken = std::panic::catch_unwind(deliver).unwrap_or(false);
        // SAFETY: COM gives a writable effect with what the other program allows.
        unsafe {
            if let Some(effect) = effect.as_mut() {
                // Links of a browser can only be linked, and are taken as text all the same.
                *effect = match *effect {
                    _ if !taken => DROPEFFECT_NONE,
                    allowed if allowed & DROPEFFECT_COPY != 0 => DROPEFFECT_COPY,
                    allowed => allowed & DROPEFFECT_LINK,
                };
            }
        }
    }
}

unsafe extern "system" fn enter(
    this: *mut Target,
    data: Handle,
    _keys: u32,
    at: Place,
    effect: *mut u32,
) -> Hresult {
    // SAFETY: COM only calls a live object, and the data outlives the call.
    let (target, data) = unsafe { (&*this, Data(data)) };
    target.usable.set(data.usable());
    if target.usable.get() {
        target.tell(DragPhase::Enter, at, None, null_mut());
    }
    // SAFETY: the same call again, with the same promises.
    unsafe { over(this, 0, at, effect) }
}

unsafe extern "system" fn over(
    this: *mut Target,
    _keys: u32,
    at: Place,
    effect: *mut u32,
) -> Hresult {
    // SAFETY: COM only calls a live object and gives a writable effect.
    unsafe {
        if (*this).usable.get() {
            (*this).tell(DragPhase::Hover, at, None, effect);
        } else if let Some(effect) = effect.as_mut() {
            *effect = DROPEFFECT_NONE;
        }
    }
    S_OK
}

unsafe extern "system" fn leave(this: *mut Target) -> Hresult {
    // SAFETY: COM only calls a live object.
    let target = unsafe { &*this };
    if target.usable.replace(false) {
        target.tell(DragPhase::Leave, Place { x: 0, y: 0 }, None, null_mut());
    }
    S_OK
}

unsafe extern "system" fn dropped(
    this: *mut Target,
    data: Handle,
    _keys: u32,
    at: Place,
    effect: *mut u32,
) -> Hresult {
    // SAFETY: COM only calls a live object, and the data outlives the call.
    let (target, data) = unsafe { (&*this, Data(data)) };
    target.usable.set(false);
    match data.payload() {
        Some(payload) => target.tell(DragPhase::Drop, at, Some(payload), effect),
        None => {
            target.tell(DragPhase::Leave, at, None, null_mut());
            // SAFETY: COM gives a writable effect.
            if let Some(effect) = unsafe { effect.as_mut() } {
                *effect = DROPEFFECT_NONE;
            }
        }
    }
    S_OK
}

/// An `IDataObject` that somebody else owns.
struct Data(Handle);

impl Data {
    /// The function at `place` in the object's table.
    ///
    /// # Safety
    /// `F` must be the type of that function.
    unsafe fn method<F: Copy>(object: Handle, place: usize) -> F {
        // SAFETY: every COM object begins with a pointer to its table of functions.
        unsafe {
            let table = *object.cast::<*const *const c_void>();
            std::mem::transmute_copy(&*table.add(place))
        }
    }

    fn format(kind: u32, index: i32, medium: u32) -> Format {
        Format {
            kind: kind as u16,
            device: std::ptr::null(),
            aspect: 1, // DVASPECT_CONTENT
            index,
            medium,
        }
    }

    fn has(&self, kind: u32) -> bool {
        type Query = unsafe extern "system" fn(Handle, *const Format) -> Hresult;
        let format = Self::format(kind, -1, TYMED_HGLOBAL | TYMED_ISTREAM);
        // SAFETY: QueryGetData is the sixth function of `IDataObject`.
        unsafe { Self::method::<Query>(self.0, 5)(self.0, &format) == S_OK }
    }

    /// Hands the medium of a format to `read` and gives it back afterwards.
    fn with<R>(
        &self,
        kind: u32,
        index: i32,
        medium: u32,
        read: impl FnOnce(&Medium) -> Option<R>,
    ) -> Option<R> {
        type Get = unsafe extern "system" fn(Handle, *const Format, *mut Medium) -> Hresult;
        let format = Self::format(kind, index, medium);
        let mut found = Medium {
            kind: 0,
            data: null_mut(),
            owner: null_mut(),
        };
        // SAFETY: GetData is the fourth function of `IDataObject` and fills the medium, which is
        // released once.
        unsafe {
            if Self::method::<Get>(self.0, 3)(self.0, &format, &mut found) != S_OK {
                return None;
            }
            let read = read(&found);
            ReleaseStgMedium(&mut found);
            read
        }
    }

    fn bytes(&self, kind: u32) -> Option<Vec<u8>> {
        self.with(kind, -1, TYMED_HGLOBAL, |medium| copy_block(medium.data))
    }

    fn usable(&self) -> bool {
        let named = |name| named_format(name).is_some_and(|kind| self.has(kind));
        self.has(CF_HDROP)
            || self.has(CF_UNICODETEXT)
            || self.has(CF_DIB)
            || named("PNG")
            || named("FileGroupDescriptorW")
    }

    /// The most useful form of what is dropped.
    fn payload(&self) -> Option<DropPayload> {
        let files = self.with(CF_HDROP, -1, TYMED_HGLOBAL, |medium| {
            Some(files_of(medium.data))
        });
        if let Some(files) = files.filter(|files| !files.is_empty()) {
            return Some(DropPayload::Files(files));
        }
        let text = || {
            let text = text_of(&self.bytes(CF_UNICODETEXT)?);
            (!text.is_empty()).then_some(DropPayload::Text(text))
        };
        let names = named_format("FileGroupDescriptorW")
            .and_then(|kind| self.bytes(kind))
            .map(|bytes| described(&bytes))
            .unwrap_or_default();
        // A link of a browser comes as a small file that opens it. Its address is of more use.
        if names.iter().all(|name| is_shortcut(name)) {
            if let Some(text) = text() {
                return Some(text);
            }
        }
        let made = self.files(&names);
        if !made.is_empty() {
            return Some(DropPayload::Files(made));
        }
        text().or_else(|| picture(|kind| self.bytes(kind)).map(DropPayload::Png))
    }

    /// Writes the described files and answers their paths.
    fn files(&self, names: &[String]) -> Vec<PathBuf> {
        let Some(kind) = named_format("FileContents") else {
            return Vec::new();
        };
        if names.is_empty() {
            return Vec::new();
        }
        let Some(folder) = new_folder() else {
            return Vec::new();
        };
        let files: Vec<_> = names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let path = free(&folder, name);
                let both = TYMED_HGLOBAL | TYMED_ISTREAM;
                let done = self.with(kind, index as i32, both, |medium| write(medium, &path));
                if done.is_none() {
                    let _ = std::fs::remove_file(&path);
                }
                done.map(|()| path)
            })
            .collect();
        if files.is_empty() {
            let _ = std::fs::remove_dir(&folder);
        }
        files
    }
}

fn is_shortcut(name: &str) -> bool {
    let end = name.len().saturating_sub(4);
    name.get(end..)
        .is_some_and(|end| end.eq_ignore_ascii_case(".url"))
}

/// The names in a `FILEGROUPDESCRIPTORW`, without folders and without anything that would lead out
/// of the folder they are written to.
fn described(bytes: &[u8]) -> Vec<String> {
    let count = bytes
        .get(..4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes) as usize;
    bytes
        .get(4..)
        .unwrap_or_default()
        .chunks_exact(DESCRIPTOR)
        .take(count.min(MOST))
        .map(|one| file_name(&text_of(&one[72..])))
        .collect()
}

fn file_name(name: &str) -> String {
    let last = name.rsplit(['\\', '/']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        "file".to_owned()
    } else {
        clean.to_owned()
    }
}

fn new_folder() -> Option<PathBuf> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let base = std::env::temp_dir();
    let process = std::process::id();
    (0..100).find_map(|_| {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder = base.join(format!("dropped-{process}-{n}"));
        std::fs::create_dir(&folder).is_ok().then_some(folder)
    })
}

/// A path for `name` that no file of the same drop has.
fn free(folder: &Path, name: &str) -> PathBuf {
    let (stem, end) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let path = folder.join(name);
    if !path.exists() {
        return path;
    }
    (2..=MOST)
        .map(|n| folder.join(format!("{stem} {n}{end}")))
        .find(|path| !path.exists())
        .unwrap_or(path)
}

/// Writes what a medium holds, piece by piece, because a dragged file can be large.
fn write(medium: &Medium, path: &Path) -> Option<()> {
    type Read = unsafe extern "system" fn(Handle, *mut u8, u32, *mut u32) -> Hresult;
    let mut file = std::fs::File::create(path).ok()?;
    if medium.kind == TYMED_HGLOBAL {
        return file.write_all(&copy_block(medium.data)?).ok();
    }
    if medium.data.is_null() {
        return None;
    }
    let mut piece = vec![0_u8; 256 << 10];
    loop {
        let mut read = 0;
        // SAFETY: Read is the fourth function of `IStream` and writes at most the piece.
        let answer = unsafe {
            Data::method::<Read>(medium.data, 3)(
                medium.data,
                piece.as_mut_ptr(),
                piece.len() as u32,
                &mut read,
            )
        };
        if answer < 0 {
            return None;
        }
        if read == 0 {
            return Some(());
        }
        file.write_all(piece.get(..read as usize)?).ok()?;
    }
}
